//! Transactional, explicitly experimental edits to an ordinary Music playlist.

use anyhow::{Context, Result, ensure};
use music_protocol::catalogue::sqlite::tables::Cell;
use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{collections::{BTreeMap, BTreeSet}, fs, io::Write, path::Path, time::{SystemTime, UNIX_EPOCH}};

use crate::audio_replacement as shared;

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Request {
    pub name: String,
    pub track_ids: Vec<String>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Plan {
    pub ok: bool,
    pub can_apply: bool,
    pub has_changes: bool,
    pub user_version: i64,
    pub full_model_shape: bool,
    pub transaction_token: String,
    pub playlist_id: String,
    pub old_name: String,
    pub new_name: String,
    pub current_track_ids: Vec<String>,
    pub desired_track_ids: Vec<String>,
    pub added_track_ids: Vec<String>,
    pub removed_track_ids: Vec<String>,
    pub reordered: bool,
    pub note: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ApplyResult {
    pub ok: bool,
    pub playlist_id: String,
    pub name: String,
    pub member_count: usize,
    pub local_backup_directory: String,
    pub retained_remote_database_backup: String,
    pub note: String,
}

pub(crate) async fn plan(udid: &str, playlist_id: &str, request: Request) -> Result<Plan> {
    let device = shared::capture_library(udid).await?;
    build_plan(&device, playlist_id, request)
}

pub(crate) async fn apply(
    udid: &str,
    playlist_id: &str,
    request: Request,
    backup_directory: &Path,
    expected_token: &str,
    experimental: bool,
) -> Result<ApplyResult> {
    ensure!(experimental, "既有播放清單編輯只允許明確啟用 iOS 27.3 Beta 實驗模式");
    let mut device = shared::capture_library(udid).await?;
    let plan = build_plan(&device, playlist_id, request.clone())?;
    ensure!(plan.can_apply && plan.has_changes, "目前曲庫版本／資料表型態不符，或清單內容沒有變更");
    ensure!(expected_token == plan.transaction_token, "曲庫或清單內容自預覽後已變動；請重新預覽，iPhone 未寫入");
    ensure!(!backup_directory.exists(), "本機復原資料夾已存在；為避免覆寫已停止");
    ensure!(backup_directory.parent().is_some_and(Path::exists), "本機復原資料夾的上層位置不存在");

    let transaction_id = shared::create_transaction_id(&plan.transaction_token)?;
    fs::create_dir(backup_directory).context("建立新的清單編輯復原資料夾")?;
    fs::copy(&device.database, backup_directory.join("MediaLibrary.sqlitedb"))?;
    if let Some(wal) = &device.wal {
        fs::copy(wal, backup_directory.join("MediaLibrary.sqlitedb-wal"))?;
    }
    append_event(backup_directory, "prepared", &plan, &transaction_id)?;

    let staging_root = device.scratch.0.join("playlist-edit-staging");
    let baseline_root = staging_root.join("baseline");
    let staged_root = staging_root.join("staged");
    fs::create_dir(&staging_root)?;
    fs::create_dir(&baseline_root)?;
    fs::create_dir(&staged_root)?;
    let baseline = shared::copy_database_pair(&device.database, device.wal.as_deref(), &baseline_root)?;
    let staged = shared::copy_database_pair(&device.database, device.wal.as_deref(), &staged_root)?;
    shared::checkpoint_local_copy(&baseline)?;
    shared::checkpoint_local_copy(&staged)?;
    let before = shared::read_database_snapshot(&baseline)?;
    let old_order = track_ids_to_item_pids(&device, &plan.current_track_ids)?;
    let desired_order = track_ids_to_item_pids(&device, &plan.desired_track_ids)?;
    update_staged_playlist(&staged, &plan, &old_order, &desired_order, unix_seconds()?)?;
    let after = shared::read_database_snapshot(&staged)?;
    validate_playlist_edit(&before, &after, &plan, &old_order, &desired_order)?;
    append_event(backup_directory, "staged-and-diff-verified", &plan, &transaction_id)?;

    let suffix = &transaction_id[..24];
    let remote_database_backup = format!("{}.opendesk-playlist-{suffix}.backup", shared::MUSIC_DATABASE);
    let remote_wal_backup = format!("{}.opendesk-playlist-{suffix}.backup", shared::MUSIC_DATABASE_WAL);
    let remote_shm_backup = format!("{}.opendesk-playlist-{suffix}.backup", shared::MUSIC_DATABASE_SHM);
    let pending_database = format!("{}.opendesk-playlist-{suffix}.pending", shared::MUSIC_DATABASE);
    let previous_database = format!("{}.opendesk-playlist-{suffix}.previous", shared::MUSIC_DATABASE);
    let failed_database = format!("{}.opendesk-playlist-{suffix}.failed", shared::MUSIC_DATABASE);
    let failed_wal = format!("{}.opendesk-playlist-{suffix}.failed", shared::MUSIC_DATABASE_WAL);
    let failed_shm = format!("{}.opendesk-playlist-{suffix}.failed", shared::MUSIC_DATABASE_SHM);
    for path in [&remote_database_backup, &remote_wal_backup, &remote_shm_backup, &pending_database, &previous_database, &failed_database, &failed_wal, &failed_shm] {
        shared::ensure_remote_file_absent(&mut device.afc, path).await?;
    }

    let database_size = fs::metadata(&device.database)?.len();
    let database_hash = shared::hash_file(&device.database)?;
    shared::upload_afc_file(&mut device.afc, &device.database, &remote_database_backup, database_size).await?;
    shared::verify_remote_file_hash(&mut device.afc, &remote_database_backup, database_size, &database_hash, &device.scratch.0.join("playlist-db-backup-readback")).await?;
    if let Some(wal) = &device.wal {
        let wal_size = fs::metadata(wal)?.len();
        let wal_hash = shared::hash_file(wal)?;
        shared::upload_afc_file(&mut device.afc, wal, &remote_wal_backup, wal_size).await?;
        shared::verify_remote_file_hash(&mut device.afc, &remote_wal_backup, wal_size, &wal_hash, &device.scratch.0.join("playlist-wal-backup-readback")).await?;
    }
    let staged_size = fs::metadata(&staged)?.len();
    let staged_hash = shared::hash_file(&staged)?;
    shared::upload_afc_file(&mut device.afc, &staged, &pending_database, staged_size).await?;
    shared::verify_remote_file_hash(&mut device.afc, &pending_database, staged_size, &staged_hash, &device.scratch.0.join("playlist-pending-readback")).await?;

    let immediate = device.scratch.0.join("playlist-immediate-before-swap.db");
    crate::capture_afc_file(&mut device.afc, shared::MUSIC_DATABASE, &immediate, 64 * 1024 * 1024).await?;
    ensure!(crate::files_equal(&device.database, &immediate)?, "iPhone 曲庫在清單編輯期間變動；已停止切換");
    let listing = device.afc.list_dir("/iTunes_Control/iTunes").await?;
    ensure!(listing.iter().any(|name| name == "MediaLibrary.sqlitedb-wal") == device.wal.is_some(), "iPhone 曲庫 WAL 在清單編輯期間改變；已停止切換");
    if let Some(wal) = &device.wal {
        let immediate_wal = device.scratch.0.join("playlist-immediate-before-swap-wal");
        crate::capture_afc_file(&mut device.afc, shared::MUSIC_DATABASE_WAL, &immediate_wal, 256 * 1024 * 1024).await?;
        ensure!(crate::files_equal(wal, &immediate_wal)?, "iPhone 曲庫 WAL 在清單編輯期間變動；已停止切換");
    }
    let has_wal = device.wal.is_some();
    let has_shm = listing.iter().any(|name| name == "MediaLibrary.sqlitedb-shm");
    let mut moved_wal = false;
    let mut moved_shm = false;
    let swap = async {
        device.afc.rename(shared::MUSIC_DATABASE, &previous_database).await?;
        if has_wal {
            device.afc.rename(shared::MUSIC_DATABASE_WAL, &remote_wal_backup).await?;
            moved_wal = true;
        }
        if has_shm {
            device.afc.rename(shared::MUSIC_DATABASE_SHM, &remote_shm_backup).await?;
            moved_shm = true;
        }
        device.afc.rename(&pending_database, shared::MUSIC_DATABASE).await?;
        Ok::<(), idevice::IdeviceError>(())
    }.await;
    if let Err(error) = swap {
        let rollback = shared::restore_previous_database(
            &mut device.afc, &previous_database, &failed_database, has_wal, &remote_wal_backup,
            has_shm, &remote_shm_backup, &failed_wal, &failed_shm, true, moved_wal, moved_shm,
        ).await;
        append_event(backup_directory, "database-swap-failed", &plan, &transaction_id)?;
        anyhow::bail!("清單曲庫切換失敗：{error}; 回復結果：{rollback:?}; 本機備份：{}", backup_directory.display());
    }
    append_event(backup_directory, "database-swapped-readback-pending", &plan, &transaction_id)?;

    let readback = device.scratch.0.join("playlist-db-after-swap.db");
    let verification = async {
        crate::capture_afc_file(&mut device.afc, shared::MUSIC_DATABASE, &readback, 64 * 1024 * 1024).await?;
        ensure!(shared::hash_file(&readback)? == staged_hash, "iPhone 曲庫與預覽驗證過的編輯副本不一致");
        let actual = shared::read_database_snapshot(&readback)?;
        ensure!(actual.version == after.version && actual.schema == after.schema && actual.tables == after.tables, "iPhone 曲庫讀回的清單、成員順序或其他資料不一致");
        Ok::<(), anyhow::Error>(())
    }.await;
    if let Err(error) = verification {
        let rollback = shared::restore_previous_database(
            &mut device.afc, &previous_database, &failed_database, has_wal, &remote_wal_backup,
            has_shm, &remote_shm_backup, &failed_wal, &failed_shm, true, moved_wal, moved_shm,
        ).await;
        append_event(backup_directory, "readback-failed-rollback-attempted", &plan, &transaction_id)?;
        anyhow::bail!("清單編輯讀回驗證失敗：{error:#}; 回復結果：{rollback:?}; 本機備份：{}", backup_directory.display());
    }
    append_event(backup_directory, "verified", &plan, &transaction_id)?;
    Ok(ApplyResult {
        ok: true,
        playlist_id: plan.playlist_id,
        name: plan.new_name,
        member_count: desired_order.len(),
        local_backup_directory: backup_directory.display().to_string(),
        retained_remote_database_backup: previous_database,
        note: "清單名稱、歌曲 ID 及順序已讀回核對；其他資料表與播放統計保持不變。iOS 接收端仍須真機確認。".into(),
    })
}

fn build_plan(device: &shared::DeviceLibrary, playlist_id: &str, request: Request) -> Result<Plan> {
    let pid = parse_id(playlist_id)? as i64;
    validate_name(&request.name)?;
    ensure!(request.track_ids.len() <= 50_000, "清單曲目數超出上限");
    let mut seen = BTreeSet::new();
    for id in &request.track_ids {
        ensure!(parse_id(id)? != 0 && seen.insert(id.to_ascii_lowercase()), "歌曲識別碼無效或重複");
    }
    let playlist = device.library_state.containers.iter().find(|row| row.container_pid == pid).context("找不到指定播放清單")?;
    ensure!(playlist.sync_id == pid && !playlist.is_hidden && !playlist.smart && playlist.distinguished_kind == 0, "只允許編輯一般同步播放清單");
    ensure!(device.library_state.db_info.is_some_and(|(_, primary)| primary != pid), "不能編輯音樂資料庫主清單");
    let full = device.catalog.full_model_shape();
    let current_item_pids = playlist.member_item_ids.as_ref().context("目前曲庫版型不支援安全讀取清單成員")?;
    let sync_by_item: BTreeMap<i64, u64> = device.catalog.tracks().iter().map(|track| (track.internal_id, track.sync_id)).collect();
    let current_track_ids = current_item_pids.iter().map(|item| {
        sync_by_item.get(item).map(|id| format!("{id:016x}")).context("清單包含本機曲庫無法對應的歌曲；已停止編輯")
    }).collect::<Result<Vec<_>>>()?;
    let mut desired_item_pids = Vec::with_capacity(request.track_ids.len());
    for id in &request.track_ids {
        let sync_id = parse_id(id)?;
        let track = device.catalog.tracks().iter().find(|track| track.sync_id == sync_id).context("選取歌曲已不在曲庫")?;
        ensure!(track.afc_path.is_some(), "清單編輯只允許選取本機歌曲：{id}");
        desired_item_pids.push(track.internal_id);
    }
    let desired_track_ids: Vec<String> = request.track_ids.iter().map(|id| id.to_ascii_lowercase()).collect();
    let current_set: BTreeSet<_> = current_track_ids.iter().cloned().collect();
    let desired_set: BTreeSet<_> = desired_track_ids.iter().cloned().collect();
    let added_track_ids = desired_track_ids.iter().filter(|id| !current_set.contains(*id)).cloned().collect();
    let removed_track_ids = current_track_ids.iter().filter(|id| !desired_set.contains(*id)).cloned().collect();
    let reordered = current_track_ids.iter().filter(|id| desired_set.contains(*id)).collect::<Vec<_>>()
        != desired_track_ids.iter().filter(|id| current_set.contains(*id)).collect::<Vec<_>>();
    let has_changes = request.name != playlist.name || current_track_ids != desired_track_ids;
    let token = edit_token(&device.database, device.wal.as_deref(), pid, &request.name, &desired_track_ids)?;
    Ok(Plan {
        ok: true,
        can_apply: device.catalog.user_version() == 2_420_000 && full && has_changes,
        has_changes,
        user_version: device.catalog.user_version(),
        full_model_shape: full,
        transaction_token: token,
        playlist_id: format!("{:016x}", pid as u64),
        old_name: playlist.name.clone(),
        new_name: request.name,
        current_track_ids,
        desired_track_ids,
        added_track_ids,
        removed_track_ids,
        reordered,
        note: "僅一般清單；預覽後以 SQLite 暫存副本比對清單成員、順序及所有其他資料表。操作會保留歌曲播放統計，但 update_playlist 接收端尚未真機測試。".into(),
    })
}

fn track_ids_to_item_pids(device: &shared::DeviceLibrary, ids: &[String]) -> Result<Vec<i64>> {
    ids.iter().map(|id| {
        let sync_id = parse_id(id)?;
        device.catalog.tracks().iter().find(|track| track.sync_id == sync_id)
            .map(|track| track.internal_id).context("預覽歌曲不在目前曲庫")
    }).collect()
}

fn update_staged_playlist(database: &Path, plan: &Plan, old_order: &[i64], desired: &[i64], modified: i64) -> Result<()> {
    let mut connection = Connection::open(database)?;
    connection.pragma_update(None, "journal_mode", "DELETE")?;
    let transaction = connection.transaction()?;
    let playlist_pid = i64::from_str_radix(&plan.playlist_id, 16)?;
    let container_columns = columns(&transaction, "container")?;
    for column in ["container_pid", "name", "date_modified", "contained_media_type"] {
        ensure!(container_columns.iter().any(|candidate| candidate == column), "清單資料表缺少必要欄位 {column}");
    }
    let updated = transaction.execute(
        "UPDATE container SET name=?1, date_modified=?2, contained_media_type=?3 WHERE container_pid=?4",
        params![plan.new_name, modified, if desired.is_empty() { 0 } else { 8 }, playlist_pid],
    )?;
    ensure!(updated == 1, "目標清單資料列不唯一");

    let member_columns = columns(&transaction, "container_item")?;
    ensure!(member_columns == ["container_item_pid", "container_pid", "item_pid", "position", "uuid", "position_uuid", "occurrence_id"], "清單成員資料表版型未建模；已停止編輯");
    let old_rows = read_members(&transaction, playlist_pid)?;
    ensure!(old_rows.iter().map(|row| row.item_pid).collect::<Vec<_>>() == old_order, "清單成員在預覽與暫存期間不同");
    let old_by_item: BTreeMap<i64, MemberRow> = old_rows.into_iter().map(|row| (row.item_pid, row)).collect();
    let desired_set: BTreeSet<_> = desired.iter().copied().collect();
    for row in old_by_item.values().filter(|row| !desired_set.contains(&row.item_pid)) {
        transaction.execute("DELETE FROM container_item WHERE container_item_pid=?1 AND container_pid=?2", params![row.member_pid, playlist_pid])?;
    }
    let mut next_member_pid: i64 = transaction.query_row("SELECT COALESCE(MAX(container_item_pid),0)+1 FROM container_item", [], |row| row.get(0))?;
    for (position, item_pid) in desired.iter().copied().enumerate() {
        let position = i64::try_from(position)?;
        if let Some(existing) = old_by_item.get(&item_pid) {
            transaction.execute("UPDATE container_item SET position=?1 WHERE container_item_pid=?2 AND container_pid=?3", params![position, existing.member_pid, playlist_pid])?;
        } else {
            ensure!(next_member_pid > 0, "無法配置新清單成員 ID");
            transaction.execute(
                "INSERT INTO container_item(container_item_pid,container_pid,item_pid,position,uuid,position_uuid,occurrence_id) VALUES (?1,?2,?3,?4,'','','' || ?3 || '_0')",
                params![next_member_pid, playlist_pid, item_pid, position],
            )?;
            next_member_pid = next_member_pid.checked_add(1).context("清單成員 ID 空間用盡")?;
        }
    }
    let count_rows: i64 = transaction.query_row("SELECT COUNT(*) FROM container_item_media_type WHERE container_pid=?1", [playlist_pid], |row| row.get(0))?;
    ensure!(count_rows <= 1, "清單媒體計數資料列不唯一");
    if desired.is_empty() {
        transaction.execute("DELETE FROM container_item_media_type WHERE container_pid=?1", [playlist_pid])?;
    } else if count_rows == 0 {
        transaction.execute("INSERT INTO container_item_media_type(container_pid,media_type,count) VALUES (?1,8,?2)", params![playlist_pid, i64::try_from(desired.len())?])?;
    } else {
        let media_type: i64 = transaction.query_row("SELECT media_type FROM container_item_media_type WHERE container_pid=?1", [playlist_pid], |row| row.get(0))?;
        ensure!(media_type == 8, "清單媒體計數含未建模類型");
        transaction.execute("UPDATE container_item_media_type SET count=?1 WHERE container_pid=?2 AND media_type=8", params![i64::try_from(desired.len())?, playlist_pid])?;
    }
    transaction.commit()?;
    ensure!(connection.query_row("PRAGMA integrity_check", [], |row| row.get::<_, String>(0))? == "ok", "清單編輯副本未通過 SQLite 完整性檢查");
    connection.close().map_err(|(_, error)| error)?;
    Ok(())
}

#[derive(Clone)]
struct MemberRow { member_pid: i64, item_pid: i64, position: i64 }

fn columns(connection: &Connection, table: &str) -> Result<Vec<String>> {
    let mut statement = connection.prepare(&format!("PRAGMA table_xinfo(\"{}\")", table.replace('"', "\"\"")))?;
    Ok(statement.query_map([], |row| row.get(1))?.collect::<rusqlite::Result<Vec<_>>>()?)
}

fn read_members(connection: &Connection, playlist_pid: i64) -> Result<Vec<MemberRow>> {
    let mut statement = connection.prepare("SELECT container_item_pid,item_pid,position,uuid,position_uuid,occurrence_id FROM container_item WHERE container_pid=?1 ORDER BY position,container_item_pid")?;
    let rows = statement.query_map([playlist_pid], |row| Ok((
        MemberRow { member_pid: row.get(0)?, item_pid: row.get(1)?, position: row.get(2)? },
        row.get::<_, String>(3)?, row.get::<_, String>(4)?, row.get::<_, String>(5)?,
    )))?.collect::<rusqlite::Result<Vec<_>>>()?;
    let mut seen = BTreeSet::new();
    for (index, (member, uuid, position_uuid, occurrence)) in rows.iter().enumerate() {
        ensure!(member.member_pid > 0 && member.item_pid > 0 && member.position == index as i64, "清單成員 ID 或位置不連續");
        ensure!(seen.insert(member.item_pid), "清單包含重複歌曲");
        ensure!(uuid.is_empty() && position_uuid.is_empty() && occurrence == &format!("{}_0", member.item_pid), "清單成員資料含未建模識別欄位");
    }
    Ok(rows.into_iter().map(|row| row.0).collect())
}

fn validate_playlist_edit(
    before: &shared::DatabaseSnapshot,
    after: &shared::DatabaseSnapshot,
    plan: &Plan,
    old_order: &[i64],
    desired: &[i64],
) -> Result<()> {
    ensure!(before.version == after.version && before.schema == after.schema && before.tables.keys().eq(after.tables.keys()), "清單編輯改變資料庫版本或結構");
    let pid = i64::from_str_radix(&plan.playlist_id, 16)?;
    for (name, old_table) in &before.tables {
        let new_table = after.tables.get(name).context("清單編輯後缺少資料表")?;
        ensure!(old_table.columns == new_table.columns, "清單編輯改變資料表欄位");
        match name.as_str() {
            "container" => validate_container_table(old_table, new_table, pid, &plan.new_name)?,
            "container_item" => validate_member_table(old_table, new_table, pid, old_order, desired)?,
            "container_item_media_type" => validate_count_table(old_table, new_table, pid, desired.len())?,
            _ => ensure!(old_table.rows == new_table.rows, "清單編輯意外改變 {name} 資料表"),
        }
    }
    Ok(())
}

fn col(table: &shared::TableSnapshot, name: &str) -> Result<usize> {
    table.columns.iter().position(|column| column == name).with_context(|| format!("資料表缺少必要欄位 {name}"))
}

fn validate_container_table(old: &shared::TableSnapshot, new: &shared::TableSnapshot, pid: i64, name: &str) -> Result<()> {
    let key = col(old, "container_pid")?;
    let name_col = col(old, "name")?;
    let modified_col = col(old, "date_modified")?;
    let media_col = col(old, "contained_media_type")?;
    let mut expected = old.rows.clone();
    let matches: Vec<_> = old.rows.keys().filter(|row| row.get(key) == Some(&Cell::Integer(pid))).cloned().collect();
    ensure!(matches.len() == 1, "目標清單資料列不唯一");
    let old_row = matches[0].clone();
    let count = *expected.get(&old_row).context("清單快照缺少目標資料列")?;
    ensure!(count == 1, "目標清單資料列重複");
    expected.remove(&old_row);
    let mut row = old_row.clone();
    row[name_col] = Cell::Text(name.to_owned());
    row[modified_col] = new.rows.keys().find(|candidate| candidate.get(key) == Some(&Cell::Integer(pid)))
        .and_then(|candidate| candidate.get(modified_col)).cloned().context("新清單資料列缺少修改時間")?;
    row[media_col] = new.rows.keys().find(|candidate| candidate.get(key) == Some(&Cell::Integer(pid)))
        .and_then(|candidate| candidate.get(media_col)).cloned().context("新清單資料列缺少媒體類型")?;
    ensure!(row.get(name_col) == Some(&Cell::Text(name.to_owned())), "目標清單名稱與預期不同");
    ensure!(matches!(row.get(media_col), Some(Cell::Integer(0 | 8))), "目標清單媒體類型不受支援");
    expected.insert(row, 1);
    ensure!(expected == new.rows, "清單編輯意外改變其他清單或容器欄位");
    Ok(())
}

fn validate_member_table(old: &shared::TableSnapshot, new: &shared::TableSnapshot, pid: i64, old_order: &[i64], desired: &[i64]) -> Result<()> {
    let owner = col(old, "container_pid")?;
    let item = col(old, "item_pid")?;
    let member = col(old, "container_item_pid")?;
    let position = col(old, "position")?;
    let uuid = col(old, "uuid")?;
    let position_uuid = col(old, "position_uuid")?;
    let occurrence = col(old, "occurrence_id")?;
    let mut expected = old.rows.clone();
    let old_rows: BTreeMap<i64, Vec<Cell>> = old.rows.keys().filter(|row| row.get(owner) == Some(&Cell::Integer(pid)))
        .map(|row| {
            let item_pid = match row.get(item) { Some(Cell::Integer(value)) => *value, _ => 0 };
            (item_pid, row.clone())
        }).collect();
    ensure!(old_rows.len() == old_order.len() && old_order.iter().all(|id| old_rows.contains_key(id)), "目標清單原始成員與預覽不同");
    for row in old_rows.values() { ensure!(expected.remove(row) == Some(1), "原始成員資料列不唯一"); }
    let new_rows: Vec<_> = new.rows.keys().filter(|row| row.get(owner) == Some(&Cell::Integer(pid))).collect();
    ensure!(new_rows.len() == desired.len(), "清單編輯後成員數量不符");
    for (index, item_pid) in desired.iter().enumerate() {
        let row = new_rows.iter().find(|row| row.get(item) == Some(&Cell::Integer(*item_pid))).context("清單編輯後缺少預期歌曲")?;
        ensure!(row.get(position) == Some(&Cell::Integer(index as i64)), "清單編輯後歌曲順序不符");
        if let Some(original) = old_rows.get(item_pid) {
            let mut moved = original.clone();
            moved[position] = Cell::Integer(index as i64);
            ensure!(*row == &moved, "既有成員的非位置資料意外改變");
        } else {
            ensure!(row.get(member).is_some_and(|value| matches!(value, Cell::Integer(id) if *id > 0)), "新增成員 ID 無效");
            ensure!(row.get(uuid) == Some(&Cell::Text(String::new())) && row.get(position_uuid) == Some(&Cell::Text(String::new()))
                && row.get(occurrence) == Some(&Cell::Text(format!("{item_pid}_0"))), "新增成員識別欄位不符合已建模形狀");
        }
        expected.insert((*row).clone(), 1);
    }
    ensure!(expected == new.rows, "清單編輯意外改變其他清單成員");
    Ok(())
}

fn validate_count_table(old: &shared::TableSnapshot, new: &shared::TableSnapshot, pid: i64, desired_count: usize) -> Result<()> {
    let owner = col(old, "container_pid")?;
    let media = col(old, "media_type")?;
    let count = col(old, "count")?;
    ensure!(old.columns.len() == 3, "清單計數資料表含未建模欄位");
    let mut expected = old.rows.clone();
    let rows: Vec<_> = old.rows.keys().filter(|row| row.get(owner) == Some(&Cell::Integer(pid))).cloned().collect();
    ensure!(rows.len() <= 1, "目標清單計數資料列不唯一");
    if let Some(old_row) = rows.first() {
        ensure!(old_row.get(media) == Some(&Cell::Integer(8)), "目標清單含未建模媒體計數");
        ensure!(expected.remove(old_row) == Some(1), "目標清單計數資料列重複");
    }
    if desired_count > 0 {
        let new_row = new.rows.keys().find(|row| row.get(owner) == Some(&Cell::Integer(pid))).context("清單有歌曲但缺少媒體計數")?;
        ensure!(new_row.get(media) == Some(&Cell::Integer(8)) && new_row.get(count) == Some(&Cell::Integer(i64::try_from(desired_count)?)), "清單媒體計數與成員數不符");
        expected.insert(new_row.clone(), 1);
    }
    ensure!(expected == new.rows, "清單編輯意外改變其他清單媒體計數");
    Ok(())
}

fn edit_token(database: &Path, wal: Option<&Path>, pid: i64, name: &str, ids: &[String]) -> Result<String> {
    let mut digest = Sha256::new();
    digest.update(shared::hash_file(database)?.as_bytes());
    if let Some(wal) = wal { digest.update(shared::hash_file(wal)?.as_bytes()); }
    digest.update(pid.to_be_bytes());
    digest.update(name.as_bytes());
    for id in ids { digest.update(id.as_bytes()); }
    Ok(digest.finalize().iter().map(|byte| format!("{byte:02x}")).collect())
}

fn parse_id(id: &str) -> Result<u64> {
    ensure!(id.len() == 16 && id.bytes().all(|byte| byte.is_ascii_hexdigit()), "識別碼格式無效");
    Ok(u64::from_str_radix(id, 16)?)
}

fn validate_name(name: &str) -> Result<()> {
    ensure!(!name.trim().is_empty() && name.len() <= 255 && !name.chars().any(char::is_control), "播放清單名稱不可空白、超過 255 bytes 或含控制字元");
    Ok(())
}

fn unix_seconds() -> Result<i64> { Ok(i64::try_from(SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs())?) }

fn append_event(directory: &Path, event: &str, plan: &Plan, transaction_id: &str) -> Result<()> {
    let mut file = fs::OpenOptions::new().create(true).append(true).open(directory.join("transaction.jsonl"))?;
    serde_json::to_writer(&mut file, &serde_json::json!({
        "atUnixSeconds": unix_seconds()?, "event": event, "playlistId": plan.playlist_id,
        "transactionToken": plan.transaction_token, "transactionId": transaction_id,
    }))?;
    file.write_all(b"\n")?;
    file.sync_all()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusqlite::Connection;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn staged_edit_keeps_other_playlists_and_updates_only_requested_members() {
        let root = std::env::temp_dir().join(format!("opendesk-playlist-edit-{}-{}", std::process::id(), SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos()));
        fs::create_dir(&root).unwrap();
        let database = root.join("library.db");
        let setup = Connection::open(&database).unwrap();
        setup.execute_batch(
            "PRAGMA user_version=2420000;
             CREATE TABLE container(container_pid INTEGER PRIMARY KEY,sync_id INTEGER,name TEXT,date_modified INTEGER,contained_media_type INTEGER);
             CREATE TABLE container_item(container_item_pid INTEGER PRIMARY KEY,container_pid INTEGER,item_pid INTEGER,position INTEGER,uuid TEXT,position_uuid TEXT,occurrence_id TEXT);
             CREATE TABLE container_item_media_type(container_pid INTEGER,media_type INTEGER,count INTEGER);
             CREATE TABLE item_stats(item_pid INTEGER,play_count_user INTEGER,user_rating INTEGER);
             INSERT INTO container VALUES(50,50,'Old name',1,8),(60,60,'Keep',1,8);
             INSERT INTO container_item VALUES(1,50,10,0,'','','10_0'),(2,50,11,1,'','','11_0'),(3,60,12,0,'','','12_0');
             INSERT INTO container_item_media_type VALUES(50,8,2),(60,8,1);
             INSERT INTO item_stats VALUES(10,4,80),(11,9,100),(12,2,60);",
        ).unwrap();
        drop(setup);
        let after_root = root.join("edited");
        fs::create_dir(&after_root).unwrap();
        let after_path = after_root.join("library.db");
        fs::copy(&database, &after_path).unwrap();
        let plan = Plan { ok: true, can_apply: true, has_changes: true, user_version: 2420000, full_model_shape: true, transaction_token: "t".into(), playlist_id: format!("{:016x}", 50u64), old_name: "Old name".into(), new_name: "New name".into(), current_track_ids: vec![], desired_track_ids: vec![], added_track_ids: vec![], removed_track_ids: vec![], reordered: true, note: String::new() };
        update_staged_playlist(&after_path, &plan, &[10,11], &[11,12], 99).unwrap();
        let before = shared::read_database_snapshot(&database).unwrap();
        let after = shared::read_database_snapshot(&after_path).unwrap();
        validate_playlist_edit(&before, &after, &plan, &[10,11], &[11,12]).unwrap();
        let result = Connection::open(&after_path).unwrap();
        let members: Vec<(i64,i64)> = result.prepare("SELECT item_pid,position FROM container_item WHERE container_pid=50 ORDER BY position").unwrap()
            .query_map([], |row| Ok((row.get(0)?,row.get(1)?))).unwrap().collect::<rusqlite::Result<_>>().unwrap();
        assert_eq!(members, [(11,0),(12,1)]);
        let stats: i64 = result.query_row("SELECT play_count_user FROM item_stats WHERE item_pid=11", [], |row| row.get(0)).unwrap();
        assert_eq!(stats, 9);
        drop(result);
        let _ = fs::remove_dir_all(root);
    }
}
