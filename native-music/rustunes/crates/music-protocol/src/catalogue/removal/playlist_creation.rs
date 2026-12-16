//! Complete SQL readback model for one ordinary playlist insertion.
//!
//! The receiver inserts a playlist and its memberships as one metadata
//! session. Existing tracks and files must remain byte-for-byte/catalogue
//! exact; only the new container graph, its revisions, sync properties and
//! the receiver's observed recent-counter reset are accepted.
use super::{
    ANCHOR, GENERATION, HERO, LAST_SYNCED, Tables, decimal, property, property_changes,
    recent_counter_resets, table,
};
use crate::catalogue::sqlite::tables::{Cell, Row, values as typed};
use anyhow::{Context, Result, ensure};
use serde::Serialize;
use std::collections::BTreeSet;

#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct PlaylistCreationReceipt {
    schema: &'static str,
    playlist_pid: i64,
    name: String,
    member_count: usize,
    live_revision: i64,
    membership_revision: i64,
    property_changes: std::collections::BTreeMap<&'static str, (String, String)>,
    recent_counter_resets: Vec<i64>,
}
impl PlaylistCreationReceipt {
    pub fn member_count(&self) -> usize {
        self.member_count
    }
}

/// Verify the complete database delta for a newly inserted ordinary playlist.
/// `member_item_pids` are the receiver's internal item IDs in operation order,
/// resolved from the wire sync IDs in the same before snapshot.
pub fn verify_playlist_creation(
    before: &Tables,
    after: &Tables,
    playlist_pid: i64,
    name: &str,
    member_item_pids: &[i64],
    base_anchor: u32,
) -> Result<PlaylistCreationReceipt> {
    ensure!(playlist_pid != 0, "playlist identity is zero");
    ensure!(!name.trim().is_empty(), "playlist name is empty");
    ensure!(
        member_item_pids.iter().all(|id| *id > 0)
            && member_item_pids
                .iter()
                .copied()
                .collect::<BTreeSet<_>>()
                .len()
                == member_item_pids.len(),
        "playlist members must be distinct existing item IDs"
    );
    ensure!(
        before.keys().eq(after.keys())
            && before.iter().all(|(n, t)| {
                t.columns == after[n].columns && t.definitions == after[n].definitions
            }),
        "playlist creation table set or column definitions differ"
    );
    ensure!(
        decimal(property(before, ANCHOR)?, false)? == i64::from(base_anchor),
        "playlist creation before state is not at the prepared anchor"
    );

    let old_containers = table(before, "container")?;
    let containers = table(after, "container")?;
    ensure!(
        old_containers.one("container_pid", playlist_pid).is_err(),
        "playlist identity already exists"
    );
    let container = containers.one("container_pid", playlist_pid)?;
    ensure!(
        typed::int(containers, container, "sync_id")? == playlist_pid
            && containers.at(container, "name")?.text()? == name
            && typed::int(containers, container, "is_src_remote")? == 1
            && typed::int(containers, container, "contained_media_type")?
                == if member_item_pids.is_empty() { 0 } else { 8 }
            && typed::int(containers, container, "keep_local_status")? == 0,
        "new container does not match the observed ordinary-playlist shape"
    );
    ensure!(
        super::playlists::ordinary(after)?.contains(&playlist_pid),
        "new container is not an ordinary synced playlist"
    );
    if let (Ok(created), Ok(modified)) = (
        containers.at(container, "date_created"),
        containers.at(container, "date_modified"),
    ) {
        ensure!(created == modified, "playlist creation dates differ");
    }
    if let Ok(filepath) = containers.at(container, "filepath") {
        ensure!(
            filepath.text()?
                == format!(
                    "iTunes_Control/iTunes/OnTheGoPlaylist_{}.plist",
                    playlist_pid as u64
                ),
            "playlist filepath differs from the observed receiver shape"
        );
    }

    let seeds = table(after, "container_seed")?;
    let seed_pid = seeds.column("container_pid")?;
    let seeds_for_playlist: Vec<_> = seeds
        .rows
        .keys()
        .filter(|row| row[seed_pid] == Cell::Integer(playlist_pid))
        .collect();
    ensure!(
        seeds_for_playlist.len() == 1
            && typed::int(seeds, seeds_for_playlist[0], "item_pid")? == 0
            && typed::int(seeds, seeds_for_playlist[0], "seed_order")? == 0,
        "playlist seed sentinel differs from the observed receiver shape"
    );

    let old_members = table(before, "container_item")?;
    let members = table(after, "container_item")?;
    let owner = members.column("container_pid")?;
    let mut actual = Vec::new();
    for row in members.rows.keys() {
        if row[owner] == Cell::Integer(playlist_pid) {
            actual.push((typed::int(members, row, "position")?, row));
        }
    }
    actual.sort_by_key(|(position, _)| *position);
    ensure!(
        actual.len() == member_item_pids.len(),
        "playlist member count differs"
    );
    let old_member_ids: BTreeSet<_> = old_members
        .rows
        .keys()
        .map(|row| typed::int(old_members, row, "container_item_pid"))
        .collect::<Result<_>>()?;
    for (position, (row_position, row)) in actual.iter().enumerate() {
        let item = member_item_pids[position];
        let member_id = typed::int(members, row, "container_item_pid")?;
        ensure!(
            *row_position == position as i64
                && typed::int(members, row, "item_pid")? == item
                && member_id > 0
                && !old_member_ids.contains(&member_id)
                && members.at(row, "uuid")?.text()?.is_empty()
                && members.at(row, "position_uuid")?.text()?.is_empty()
                && members.at(row, "occurrence_id")?.text()? == format!("{item}_0"),
            "playlist membership differs from the observed ordered shape"
        );
    }

    let counts = table(after, "container_item_media_type")?;
    let count_owner = counts.column("container_pid")?;
    let count_rows: Vec<_> = counts
        .rows
        .keys()
        .filter(|row| row[count_owner] == Cell::Integer(playlist_pid))
        .collect();
    if member_item_pids.is_empty() {
        ensure!(
            count_rows.is_empty(),
            "empty playlist has a media count row"
        );
    } else {
        ensure!(
            count_rows.len() == 1
                && typed::int(counts, count_rows[0], "media_type")? == 8
                && typed::int(counts, count_rows[0], "count")? == member_item_pids.len() as i64,
            "playlist media count differs from its members"
        );
    }

    let old_revisions = table(before, "entity_revision")?;
    let revisions = table(after, "entity_revision")?;
    let entity = revisions.column("entity_pid")?;
    let mut added_revisions = Vec::new();
    for row in revisions.rows.keys() {
        if row[entity] == Cell::Integer(playlist_pid) && !old_revisions.rows.contains_key(row) {
            added_revisions.push(row);
        }
    }
    ensure!(
        added_revisions.len() == 2,
        "playlist must have two new revisions"
    );
    let mut live = None;
    let mut membership = None;
    for row in added_revisions {
        ensure!(
            typed::int(revisions, row, "deleted")? == 0
                && typed::int(revisions, row, "class")? == 1,
            "playlist revision is not a live container revision"
        );
        match typed::int(revisions, row, "revision_type")? {
            0 => live = Some(typed::int(revisions, row, "revision")?),
            1 => membership = Some(typed::int(revisions, row, "revision")?),
            _ => anyhow::bail!("playlist has an unsupported revision type"),
        }
    }
    let live = live.context("playlist live revision missing")?;
    let membership = membership.context("playlist membership revision missing")?;
    ensure!(
        membership > live,
        "playlist membership revision is not newer"
    );

    let anchor = base_anchor
        .checked_add(1)
        .context("playlist anchor exhausted")?;
    let highest = live.max(membership);
    ensure!(
        decimal(property(after, ANCHOR)?, false)? == i64::from(anchor)
            && decimal(property(after, LAST_SYNCED)?, false)? == highest,
        "playlist creation anchor or last-synced revision differs"
    );
    let old_hero = decimal(property(before, HERO)?, false)?;
    let hero = decimal(property(after, HERO)?, false)?;
    ensure!(
        hero == highest || hero == old_hero,
        "playlist hero revision progress differs"
    );
    ensure!(
        decimal(property(after, GENERATION)?, true)?
            != decimal(property(before, GENERATION)?, true)?,
        "playlist generation ID did not change"
    );

    let mut expected = before.clone();
    for (name, row) in [
        ("container", container.clone()),
        ("container_seed", seeds_for_playlist[0].clone()),
    ] {
        expected
            .get_mut(name)
            .context("expected table missing")?
            .rows
            .insert(row.clone(), 1);
    }
    for (_, row) in &actual {
        expected
            .get_mut("container_item")
            .context("container_item missing")?
            .rows
            .insert((*row).clone(), 1);
    }
    for row in count_rows {
        expected
            .get_mut("container_item_media_type")
            .context("media count table missing")?
            .rows
            .insert(row.clone(), 1);
    }
    for row in added_revisions_for(after, playlist_pid, before)? {
        expected
            .get_mut("entity_revision")
            .context("entity_revision missing")?
            .rows
            .insert(row.clone(), 1);
    }
    let resets = recent_counter_resets(before, after, &mut expected, &BTreeSet::new())?;
    let properties = property_changes(before, after, &mut expected)?;
    let mismatches: Vec<_> = expected
        .iter()
        .filter(|(n, t)| t.rows != after[*n].rows)
        .map(|(n, _)| n.as_str())
        .collect();
    ensure!(
        mismatches.is_empty(),
        "unmodelled playlist creation rows in tables: {}",
        mismatches.join(", ")
    );
    Ok(PlaylistCreationReceipt {
        schema: "music-protocol.playlist-creation-sql",
        playlist_pid,
        name: name.to_owned(),
        member_count: member_item_pids.len(),
        live_revision: live,
        membership_revision: membership,
        property_changes: properties,
        recent_counter_resets: resets,
    })
}

fn added_revisions_for<'a>(after: &'a Tables, pid: i64, before: &Tables) -> Result<Vec<&'a Row>> {
    let revisions = table(after, "entity_revision")?;
    let old = table(before, "entity_revision")?;
    let entity = revisions.column("entity_pid")?;
    Ok(revisions
        .rows
        .keys()
        .filter(|row| row[entity] == Cell::Integer(pid) && !old.rows.contains_key(*row))
        .collect())
}
