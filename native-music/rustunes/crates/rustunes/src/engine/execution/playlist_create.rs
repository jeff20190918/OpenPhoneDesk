//! Preview and safely create one ordinary synced playlist.
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
    time::SystemTime,
};

use crate::engine::{
    self,
    execution::{
        metadata_batch, removal_batch,
        run_journal::{Ask, RunJournal, Taken},
    },
    state::{journal::MetadataBatchState, layout},
};
use music_protocol::catalogue::{mutation, removal::Tables, sqlite::tables::Cell};
use music_protocol::protocol::trace::private_write;

pub struct Options {
    pub name: String,
    pub playlist_id: Option<u64>,
    pub track_ids: Vec<u64>,
    pub journal: Option<PathBuf>,
    pub state_dir: PathBuf,
    pub output: Option<PathBuf>,
    pub host_name: String,
    pub seconds: u64,
    pub dry_run: bool,
}

pub struct Confirmation<'a> {
    pub playlist_id: u64,
    pub name: &'a str,
    pub tracks: usize,
    pub selection: &'a Path,
}

#[derive(Debug, PartialEq, Eq, serde::Serialize)]
#[serde(tag = "outcome", rename_all = "snake_case")]
pub enum Outcome {
    Blocked,
    Preview,
    Cancelled,
    Created { playlist_id: u64, tracks: usize },
}

/// Fresh-read and validate the proposed playlist; only after `confirm` does
/// the engine journal and send the exact reviewed operation bytes.
pub async fn run(
    o: Options,
    engine: &engine::Engine,
    show: impl FnOnce(&Value, &Path) -> Result<()>,
    confirm: impl FnOnce(Confirmation<'_>) -> Result<bool>,
) -> Result<Outcome> {
    engine.check()?;
    ensure!(!o.name.trim().is_empty(), "播放清單名稱不可空白");
    ensure!(
        o.name.len() <= 255 && !o.name.chars().any(char::is_control),
        "播放清單名稱格式不支援"
    );
    ensure!(
        o.track_ids.iter().all(|id| *id != 0)
            && o.track_ids.iter().copied().collect::<BTreeSet<_>>().len() == o.track_ids.len(),
        "歌曲 ID 必須非零且不可重複"
    );
    ensure!(
        (1..=1800).contains(&o.seconds),
        "播放清單驗證秒數須介於 1 到 1800"
    );
    if let Some(path) = &o.output {
        ensure!(!path.try_exists()?, "預覽輸出檔已存在");
    }

    let run = layout::new_run(&o.state_dir)?;
    let control = engine.control(o.seconds);
    let (identity, before) = removal_batch::capture_fresh(&run.join("before"), &control).await?;
    let resolved = RunJournal::resolve(
        Ask {
            state: &o.state_dir,
            run: &run,
            explicit: o.journal.as_deref(),
            dry_run: o.dry_run,
            library: None,
            recursive: false,
        },
        &before.snapshot,
        Taken::ByThisRun,
        &control,
    )
    .await?;

    let mut blockers = Vec::new();
    if !before.current.catalog.write_version_allowed() || !before.current.catalog.full_model_shape()
    {
        blockers.push(format!(
            "MediaLibrary {} / 目前資料表版型尚未取得歌單新增資格",
            before.current.catalog.user_version()
        ));
    }
    if engine
        .selected_device()
        .is_some_and(|selected| selected != before.current.device)
    {
        blockers.push("目前連線的裝置與指定 UDID 不符".to_owned());
    }
    let mut selected = Vec::with_capacity(o.track_ids.len());
    for id in &o.track_ids {
        match before
            .current
            .catalog
            .tracks()
            .iter()
            .find(|track| track.sync_id == *id)
        {
            Some(track) if track.afc_path.is_some() => selected.push(track),
            Some(_) => blockers.push(format!("歌曲 {id:016x} 沒有可驗證的本機音訊檔")),
            None => blockers.push(format!("歌曲 {id:016x} 不在目前曲庫")),
        }
    }
    let playlist_id = match o.playlist_id {
        Some(id) => id,
        None => allocate_id(&before.sql.tables, &o.name, &before.current.receipt_sha256)?,
    };
    if !id_available(&before.sql.tables, playlist_id)? {
        blockers.push(format!("播放清單 ID {playlist_id:016x} 已使用或保留"));
    }
    let operation = if blockers.is_empty() {
        match mutation::insert_playlist(
            &before.current.catalog,
            playlist_id,
            &o.name,
            &o.track_ids,
            SystemTime::now(),
        ) {
            Ok(operation) => Some(operation),
            Err(error) => {
                blockers.push(format!("{error:#}"));
                None
            }
        }
    } else {
        None
    };
    let descriptor = json!({
        "schema":"rustunes.playlist-creation-selection",
        "event":"plan",
        "playlist":{"id":format!("{playlist_id:016x}"),"name":o.name},
        "tracks":selected.iter().map(|track|json!({
            "id":format!("{:016x}",track.sync_id),"title":track.metadata.title,
            "artist":track.metadata.artist,"album":track.metadata.album,
        })).collect::<Vec<_>>(),
        "blockers":blockers,
        "scope":"新增一個普通播放清單及指定歌曲關聯；不刪歌曲或音訊檔",
        "verification":"完整資料庫差異、修訂及同步錨點讀回",
    });
    let selection_file = run.join("selection.json");
    let bytes = serde_json::to_vec_pretty(&descriptor)?;
    private_write(&selection_file, &bytes)?;
    if let Some(path) = &o.output {
        private_write(path, &bytes)?;
    }
    show(&descriptor, &selection_file)?;
    if !descriptor["blockers"].as_array().is_some_and(Vec::is_empty) {
        return Ok(Outcome::Blocked);
    }
    if o.dry_run {
        return Ok(Outcome::Preview);
    }
    if !confirm(Confirmation {
        playlist_id,
        name: &o.name,
        tracks: o.track_ids.len(),
        selection: &selection_file,
    })? {
        return Ok(Outcome::Cancelled);
    }
    let mut journal = resolved.writable(&identity)?;
    ensure!(
        journal.outstanding_removal_batch()?.is_none(),
        "有未完成的刪除操作，請先 resume"
    );
    ensure!(
        journal.outstanding_metadata_batch()?.is_none(),
        "有未完成的 metadata 操作，請先 resume"
    );
    let settled = metadata_batch::run_playlist(
        &mut journal,
        &identity,
        &before,
        playlist_id,
        &o.name,
        &o.track_ids,
        operation.as_deref().context("播放清單操作預覽不存在")?,
        None,
        &o.host_name,
        &control,
    )
    .await?;
    ensure!(
        settled.state == MetadataBatchState::Verified,
        "播放清單未達到讀回驗證狀態；證據：{}",
        settled.evidence.display()
    );
    Ok(Outcome::Created {
        playlist_id,
        tracks: settled.updated,
    })
}

fn allocate_id(tables: &Tables, name: &str, digest: &[u8; 32]) -> Result<u64> {
    for counter in 0u32..128 {
        let mut hash = Sha256::new();
        hash.update(digest);
        hash.update(name.as_bytes());
        hash.update(
            SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)?
                .as_nanos()
                .to_le_bytes(),
        );
        hash.update(counter.to_le_bytes());
        let bytes = hash.finalize();
        let id = u64::from_be_bytes(bytes[..8].try_into()?);
        if !id_available(tables, id)? {
            continue;
        }
        return Ok(id);
    }
    anyhow::bail!("無法配置未使用的播放清單 ID")
}

fn id_available(tables: &Tables, id: u64) -> Result<bool> {
    if id == 0 {
        return Ok(false);
    }
    let signed = id as i64;
    for (name, key) in [
        ("container", "container_pid"),
        ("container_item", "container_pid"),
        ("container_seed", "container_pid"),
        ("container_item_media_type", "container_pid"),
    ] {
        let table = tables
            .get(name)
            .context("playlist identity table missing")?;
        let column = table.column(key)?;
        if table
            .rows
            .keys()
            .any(|row| row[column] == Cell::Integer(signed))
        {
            return Ok(false);
        }
    }
    let revisions = tables
        .get("entity_revision")
        .context("entity_revision table missing")?;
    let entity = revisions.column("entity_pid")?;
    Ok(!revisions
        .rows
        .keys()
        .any(|row| row[entity] == Cell::Integer(signed)))
}
