//! Playback History validation shared with the portable regression test.
use super::*;

pub(super) fn keyed(t: &Table, key: &str) -> Result<BTreeMap<i64, Row>> {
    let mut result = BTreeMap::new();
    for (row, count) in &t.rows {
        ensure!(
            *count == 1 && result.insert(num(t, row, key)?, row.clone()).is_none(),
            "ambiguous playback {key}"
        );
    }
    Ok(result)
}
pub(super) fn num(t: &Table, r: &Row, key: &str) -> Result<i64> {
    t.at(r, key)?.integer()
}
pub(super) fn number(cell: &Cell) -> Result<f64> {
    let n = match cell {
        Cell::Integer(v) => *v as f64,
        Cell::Real(bits) => f64::from_bits(*bits),
        _ => anyhow::bail!("playback date is not numeric"),
    };
    ensure!(
        n.is_finite() && n >= 0.0,
        "playback date is negative or nonfinite"
    );
    Ok(n)
}
pub(super) fn exact_except(t: &Table, a: &Row, b: &Row, allowed: &[&str]) -> Result<()> {
    ensure!(
        a.len() == t.columns.len() && b.len() == a.len(),
        "malformed playback row"
    );
    for (i, column) in t.columns.iter().enumerate() {
        ensure!(
            a[i] == b[i] || allowed.contains(&column.as_str()),
            "unrecognized playback change: {column}"
        );
    }
    Ok(())
}
pub(super) struct History {
    pub(super) changed_container: Option<i64>,
    pub(super) report: Value,
}
pub(super) fn check_history(
    a: &Table,
    b: &Table,
    ai: &Table,
    bi: &Table,
    items: &BTreeMap<i64, Row>,
    budget: &Budget,
) -> Result<History> {
    let old = keyed(a, "container_pid")?;
    let new = keyed(b, "container_pid")?;
    ensure!(
        old.keys().eq(new.keys()),
        "container membership changed after artwork"
    );
    let candidates = old
        .iter()
        .filter(|(_, r)| num(a, r, "distinguished_kind").ok() == Some(10000))
        .collect::<Vec<_>>();
    ensure!(
        candidates.len() <= 1,
        "ambiguous Playback History container"
    );
    let Some((&pid, row)) = candidates.first().copied() else {
        ensure!(
            a.rows == b.rows && ai.rows == bi.rows,
            "unknown playlist changed"
        );
        return Ok(History {
            changed_container: None,
            report: json!(null),
        });
    };
    ensure!(
        !a.at(row, "name")?.text()?.is_empty()
            && num(a, row, "is_hidden")? == 1
            && num(a, row, "is_editable")? == 0
            && num(a, row, "is_owner")? == 1
            && num(a, row, "contained_media_type")? == 8
            && num(a, row, "is_src_remote")? == 0
            && num(a, row, "sync_id")? == 0,
        "unsupported Playback History container shape"
    );
    for (id, before) in &old {
        budget.check()?;
        if *id != pid {
            ensure!(before == &new[id], "unrelated container changed");
        } else {
            exact_except(a, before, &new[id], &["date_modified"])?;
        }
    }
    let all_old = keyed(ai, "container_item_pid")?;
    let all_new = keyed(bi, "container_item_pid")?;
    let partition =
        |t: &Table, rows: &BTreeMap<i64, Row>| -> Result<(BTreeMap<i64, Row>, Vec<Row>)> {
            let mut other = BTreeMap::new();
            let mut history = BTreeMap::new();
            for (id, r) in rows {
                budget.check()?;
                if num(t, r, "container_pid")? == pid {
                    let position = usize::try_from(num(t, r, "position")?)?;
                    ensure!(
                        position < 50_000 && history.insert(position, r.clone()).is_none(),
                        "history positions are ambiguous or out of bounds"
                    );
                } else {
                    other.insert(*id, r.clone());
                }
            }
            ensure!(
                history.keys().copied().eq(0..history.len()),
                "history positions are not contiguous"
            );
            Ok((other, history.into_values().collect()))
        };
    let (other_old, history_old) = partition(ai, &all_old)?;
    let (other_new, history_new) = partition(bi, &all_new)?;
    ensure!(
        other_old == other_new,
        "unrelated playlist membership changed"
    );
    let container_changed = row != &new[&pid];
    let queue_changed = history_old != history_new;
    if !container_changed && !queue_changed {
        return Ok(History {
            changed_container: None,
            report: json!(null),
        });
    }
    ensure!(
        container_changed,
        "history changed without advancing container date"
    );
    ensure!(
        number(b.at(&new[&pid], "date_modified")?)? > number(a.at(row, "date_modified")?)?,
        "history date did not advance"
    );
    ensure!(
        history_new.len() >= history_old.len(),
        "history queue shrank"
    );
    let first_new = history_new
        .first()
        .map(|r| num(bi, r, "container_item_pid"))
        .transpose()?;
    let dropped = match first_new {
        Some(id) => history_old
            .iter()
            .position(|r| num(ai, r, "container_item_pid").ok() == Some(id))
            .unwrap_or(history_old.len()),
        None => 0,
    };
    let retained = history_old.len() - dropped;
    ensure!(
        history_new.len() >= retained,
        "history lost retained suffix"
    );
    for (before, after) in history_old[dropped..].iter().zip(&history_new[..retained]) {
        budget.check()?;
        exact_except(ai, before, after, &["position"])?;
    }
    let mut appended = Vec::new();
    let mut appended_per_item = BTreeMap::<i64, u64>::new();
    for row in &history_new[retained..] {
        budget.check()?;
        let id = num(bi, row, "container_item_pid")?;
        let item = num(bi, row, "item_pid")?;
        ensure!(
            !all_old.contains_key(&id) && id > 0,
            "new history entry reuses an existing row identity"
        );
        // Only a track in the library can be played. Older entries may name
        // tracks removed since: a removal keeps their history rows (removal
        // batches), and the retained suffix is compared exactly above.
        ensure!(
            items.contains_key(&item),
            "new history entry references a foreign item"
        );
        // Playback History records starts/selections independently of completed
        // play counters. Do not borrow a counter increment or claim a one-to-one
        // mapping: ordinary_stats/check_revisions validate that channel separately.
        let count = appended_per_item.entry(item).or_default();
        *count = count
            .checked_add(1)
            .context("history event count overflow")?;
        for name in ["uuid", "position_uuid", "occurrence_id"] {
            ensure!(
                bi.at(row, name)?.text()?.is_empty(),
                "unknown new history relationship shape"
            );
        }
        appended.push(
            json!({"container_item_pid":id,"item_pid":item,"position":num(bi,row,"position")?}),
        );
    }
    Ok(History {
        changed_container: Some(pid),
        report: json!({"container_pid":pid,
        "before_date_modified":a.at(row,"date_modified")?,"after_date_modified":b.at(&new[&pid],"date_modified")?,
        "before_rows":history_old.len(),"after_rows":history_new.len(),"dropped_oldest":dropped,
            "retained_ordered_suffix":retained,"appended":appended,"appended_per_item":appended_per_item,
            "completed_play_attribution_claimed":false}),
    })
}

