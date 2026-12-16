//! Local, staged MediaLibrary changes for same-ID audio replacement.
//!
//! This module never connects to a device. Its caller must work on private
//! copies, retain the original database and audio, and gate any device commit
//! behind explicit experimental-write confirmation.

use anyhow::{Context, Result, ensure};
use idevice::{
    IdeviceService,
    afc::{AfcClient, opcode::AfcFopenMode},
};
use music_protocol::{
    catalogue::sqlite::{self, Catalog, tables::Cell},
    media::mpeg::Source,
};
use rusqlite::{Connection, OpenFlags, params, types::ValueRef};
use serde::Serialize;
use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::Read,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};
use tokio::io::AsyncWriteExt;
use sha2::{Digest, Sha256};

const MAX_TABLES: usize = 128;
const MAX_ROWS: usize = 200_000;
const MAX_CELLS: usize = 2_000_000;
const MAX_AUDIO_BYTES: usize = 512 * 1024 * 1024;
pub(super) const MUSIC_DATABASE: &str = "/iTunes_Control/iTunes/MediaLibrary.sqlitedb";
pub(super) const MUSIC_DATABASE_WAL: &str = "/iTunes_Control/iTunes/MediaLibrary.sqlitedb-wal";
pub(super) const MUSIC_DATABASE_SHM: &str = "/iTunes_Control/iTunes/MediaLibrary.sqlitedb-shm";

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Plan {
    pub ok: bool,
    pub can_apply: bool,
    pub full_model_shape: bool,
    pub transaction_token: String,
    #[serde(skip_serializing)]
    new_audio_sha256: String,
    pub track_id: String,
    pub item_pid: i64,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub old_audio_path: String,
    pub old_audio_bytes: u64,
    pub old_codec: String,
    pub new_codec: String,
    pub old_sample_rate: u32,
    pub new_sample_rate: u32,
    pub old_channels: u8,
    pub new_channels: u8,
    pub new_audio_bytes: u64,
    pub new_duration_ms: u64,
    pub play_count_user: u32,
    pub play_count_recent: u32,
    pub skip_count_user: u32,
    pub skip_count_recent: u32,
    pub user_rating: u32,
    pub liked_state: u32,
    pub affected_playlists: Vec<String>,
    pub user_version: i64,
    pub note: String,
}

pub(super) struct DeviceLibrary {
    pub(super) afc: AfcClient,
    pub(super) scratch: super::CaptureDirectory,
    pub(super) database: PathBuf,
    pub(super) wal: Option<PathBuf>,
    pub(super) catalog: Catalog,
    pub(super) library_state: sqlite::LibraryState,
}

pub(crate) async fn plan(udid: &str, track_id: &str, source_path: &Path) -> Result<Plan> {
    let mut device = capture_library(udid).await?;
    create_plan(&mut device, track_id, source_path).await
}

async fn create_plan(device: &mut DeviceLibrary, track_id: &str, source_path: &Path) -> Result<Plan> {
    let sync_id = parse_track_id(track_id)?;
    let track = device
        .catalog
        .tracks()
        .iter()
        .find(|track| track.sync_id == sync_id)
        .context("曲庫中找不到指定歌曲 ID")?;
    let old_audio_path = track.afc_path.as_deref().context("目標歌曲沒有本機音訊，不能替換")?;
    validate_music_audio_path(old_audio_path)?;

    let old_audio = device.scratch.0.join("original-audio");
    capture_audio(&mut device.afc, old_audio_path, &old_audio).await?;
    let old_source = music_protocol::media::mpeg::read(&old_audio).context("解析 iPhone 原音訊格式")?;
    let new_source = music_protocol::media::mpeg::read(source_path).context("解析準備替換的本機音訊")?;
    ensure_stream_compatible(&old_source, &new_source)?;
    ensure_database_playback_matches(&device.database, track.internal_id, &old_source)?;

    let new_audio_bytes = fs::metadata(source_path)?.len();
    let new_duration_ms = source_duration_ms(&new_source)?;
    ensure!(old_source.fingerprint.full_file_sha256 != new_source.fingerprint.full_file_sha256, "替換音訊與原音訊完全相同；不需要寫入");
    let token = transaction_token(
        &device.database,
        device.wal.as_deref(),
        &old_source,
        &new_source,
        sync_id,
        old_audio_path,
    )?;
    let affected_playlists = device
        .library_state
        .containers
        .iter()
        .filter(|playlist| {
            playlist
                .member_item_ids
                .as_ref()
                .is_some_and(|items| items.contains(&track.internal_id))
        })
        .map(|playlist| playlist.name.clone())
        .collect();

    Ok(Plan {
        ok: true,
        can_apply: device.catalog.user_version() == 2_420_000 && device.catalog.full_model_shape(),
        full_model_shape: device.catalog.full_model_shape(),
        transaction_token: token,
        new_audio_sha256: new_source.fingerprint.full_file_sha256.clone(),
        track_id: format!("{sync_id:016x}"),
        item_pid: track.internal_id,
        title: track.metadata.title.clone(),
        artist: track.metadata.artist.clone(),
        album: track.metadata.album.clone(),
        old_audio_path: old_audio_path.to_owned(),
        old_audio_bytes: track.metadata.file_size,
        old_codec: old_source.codec.to_owned(),
        new_codec: new_source.codec.to_owned(),
        old_sample_rate: old_source.fingerprint.audio.sample_rate,
        new_sample_rate: new_source.fingerprint.audio.sample_rate,
        old_channels: old_source.fingerprint.audio.channels,
        new_channels: new_source.fingerprint.audio.channels,
        new_audio_bytes,
        new_duration_ms,
        play_count_user: track.playback.play_count_user,
        play_count_recent: track.playback.play_count_recent,
        skip_count_user: track.playback.skip_count_user,
        skip_count_recent: track.playback.skip_count_recent,
        user_rating: track.playback.user_rating,
        liked_state: track.playback.liked_state,
        affected_playlists,
        user_version: device.catalog.user_version(),
        note: "僅同格式、同取樣率與同聲道數可替換；交易會保留原 ID、統計、評分與清單關聯，舊音訊及曲庫備份不會自動刪除。真機接收端仍須實測。".into(),
    })
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ApplyResult {
    pub ok: bool,
    pub track_id: String,
    pub new_audio_path: String,
    pub local_backup_directory: String,
    pub retained_original_audio_path: String,
    pub retained_remote_database_backup: String,
    pub note: String,
}

pub(crate) async fn apply(
    udid: &str,
    track_id: &str,
    source_path: &Path,
    backup_directory: &Path,
    expected_token: &str,
    enable_ios_27_3_experiment: bool,
) -> Result<ApplyResult> {
    ensure!(enable_ios_27_3_experiment, "同 ID 音檔替換僅能使用明確啟用的 iOS 27.3 Beta 實驗模式");
    let mut device = capture_library(udid).await?;
    let plan = create_plan(&mut device, track_id, source_path).await?;
    ensure!(plan.can_apply, "目前曲庫版本或完整資料表版型不符合 iOS 27.3 Beta 實驗替換資格");
    ensure!(
        expected_token == plan.transaction_token,
        "曲庫或來源音訊自預覽後已有變化；請重新預覽，iPhone 未寫入"
    );
    let transaction_id = create_transaction_id(&plan.transaction_token)?;

    ensure!(!backup_directory.exists(), "本機備份資料夾已存在；為避免覆寫已停止");
    ensure!(backup_directory.parent().is_some_and(Path::exists), "本機備份資料夾的父資料夾不存在");
    fs::create_dir(backup_directory).context("建立新的替換復原資料夾")?;
    let original_audio = device.scratch.0.join("original-audio");
    let local_backup_database = backup_directory.join("MediaLibrary.sqlitedb");
    let local_backup_audio = backup_directory.join("Original-Audio");
    let local_replacement_audio = backup_directory.join("Replacement-Audio");
    fs::copy(&device.database, &local_backup_database).context("保存原曲庫備份")?;
    if let Some(wal) = &device.wal {
        fs::copy(wal, backup_directory.join("MediaLibrary.sqlitedb-wal")).context("保存原曲庫 WAL 備份")?;
    }
    fs::copy(&original_audio, &local_backup_audio).context("保存原歌曲音訊備份")?;
    fs::copy(source_path, &local_replacement_audio).context("保存替換音訊復原副本")?;
    let original_audio_hash = hash_file(&original_audio)?;
    ensure!(hash_file(&local_backup_audio)? == original_audio_hash, "本機原音訊備份 SHA-256 不符；iPhone 尚未寫入");
    append_event(backup_directory, "prepared", &plan, &transaction_id)?;

    let sync_id = parse_track_id(track_id)?;
    let track = device.catalog.tracks().iter().find(|track| track.sync_id == sync_id).context("預覽歌曲已不在目前曲庫")?;
    let old_audio_path = track.afc_path.as_deref().context("目標歌曲沒有本機音訊")?;
    let relative_location = old_audio_path.strip_prefix("/iTunes_Control/Music/").context("目標音訊不在 Music 資料夾")?;
    let relative_directory = Path::new(relative_location).parent().context("原音訊目錄不存在")?;
    let new_source = music_protocol::media::mpeg::read(source_path)?;
    ensure!(new_source.fingerprint.full_file_sha256 == plan.new_audio_sha256, "來源音訊在替換準備期間變動；請重新預覽");
    ensure!(hash_file(&local_replacement_audio)? == plan.new_audio_sha256, "本機替換音訊備份 SHA-256 不符；iPhone 尚未寫入");
    ensure!(source_duration_ms(&new_source)? == plan.new_duration_ms, "來源音訊長度在替換準備期間變動；請重新預覽");
    let extension = new_source.format().extension();
    let new_filename = format!("FOD-{}{}", &transaction_id[..24], extension);
    let new_location = relative_directory.join(new_filename).to_string_lossy().replace('\\', "/");
    let new_audio_path = format!("/iTunes_Control/Music/{new_location}");
    validate_music_audio_path(&new_audio_path)?;

    let staged_directory = device.scratch.0.join("staged-transaction");
    let staged_database = build_staged_database(
        &device.database,
        device.wal.as_deref(),
        &staged_directory,
        track.internal_id,
        &new_location,
        plan.new_audio_bytes,
        plan.new_duration_ms,
        unix_seconds()?,
    )?;
    append_event(backup_directory, "staged-and-invariants-verified", &plan, &transaction_id)?;

    ensure_remote_paths_absent(&mut device.afc, &transaction_id).await?;
    ensure_remote_file_absent(&mut device.afc, &new_audio_path).await?;
    let recheck = device.scratch.0.join("before-commit.sqlitedb");
    super::capture_afc_file(&mut device.afc, MUSIC_DATABASE, &recheck, 64 * 1024 * 1024).await?;
    ensure!(super::files_equal(&device.database, &recheck)?, "iPhone 曲庫自預覽後已變動；未開始寫入");
    if let Some(wal) = &device.wal {
        let current_wal = device.scratch.0.join("before-commit.sqlitedb-wal");
        super::capture_afc_file(&mut device.afc, MUSIC_DATABASE_WAL, &current_wal, 256 * 1024 * 1024).await?;
        ensure!(super::files_equal(wal, &current_wal)?, "iPhone 曲庫 WAL 自預覽後已變動；未開始寫入");
    }

    let suffix = &transaction_id[..24];
    let remote_database_backup = format!("{MUSIC_DATABASE}.opendesk-{suffix}.backup");
    let remote_wal_backup = format!("{MUSIC_DATABASE_WAL}.opendesk-{suffix}.backup");
    let remote_shm_backup = format!("{MUSIC_DATABASE_SHM}.opendesk-{suffix}.backup");
    let pending_database = format!("{MUSIC_DATABASE}.opendesk-{suffix}.pending");
    let previous_database = format!("{MUSIC_DATABASE}.opendesk-{suffix}.previous");
    let failed_database = format!("{MUSIC_DATABASE}.opendesk-{suffix}.failed");
    let failed_wal = format!("{MUSIC_DATABASE_WAL}.opendesk-{suffix}.failed");
    let failed_shm = format!("{MUSIC_DATABASE_SHM}.opendesk-{suffix}.failed");

    upload_afc_file(&mut device.afc, source_path, &new_audio_path, plan.new_audio_bytes).await?;
    verify_remote_file_hash(&mut device.afc, &new_audio_path, plan.new_audio_bytes, &new_source.fingerprint.full_file_sha256, &device.scratch.0.join("replacement-readback" )).await?;
    append_event(backup_directory, "replacement-audio-uploaded-verified", &plan, &transaction_id)?;

    let database_hash = hash_file(&device.database)?;
    upload_afc_file(&mut device.afc, &device.database, &remote_database_backup, fs::metadata(&device.database)?.len()).await?;
    verify_remote_file_hash(&mut device.afc, &remote_database_backup, fs::metadata(&device.database)?.len(), &database_hash, &device.scratch.0.join("database-backup-readback")).await?;
    if let Some(wal) = &device.wal {
        let wal_hash = hash_file(wal)?;
        upload_afc_file(&mut device.afc, wal, &remote_wal_backup, fs::metadata(wal)?.len()).await?;
        verify_remote_file_hash(&mut device.afc, &remote_wal_backup, fs::metadata(wal)?.len(), &wal_hash, &device.scratch.0.join("wal-backup-readback")).await?;
    }
    upload_afc_file(&mut device.afc, &staged_database, &pending_database, fs::metadata(&staged_database)?.len()).await?;
    let staged_hash = hash_file(&staged_database)?;
    verify_remote_file_hash(&mut device.afc, &pending_database, fs::metadata(&staged_database)?.len(), &staged_hash, &device.scratch.0.join("pending-db-readback")).await?;

    let before_swap = device.scratch.0.join("immediate-before-swap.sqlitedb");
    super::capture_afc_file(&mut device.afc, MUSIC_DATABASE, &before_swap, 64 * 1024 * 1024).await?;
    ensure!(super::files_equal(&device.database, &before_swap)?, "iPhone 曲庫在準備替換期間變動；已停止切換");
    let current_listing = device.afc.list_dir("/iTunes_Control/iTunes").await?;
    let current_has_wal = current_listing.iter().any(|name| name == "MediaLibrary.sqlitedb-wal");
    ensure!(current_has_wal == device.wal.is_some(), "iPhone 曲庫 WAL 在準備替換期間改變；已停止切換");
    if let Some(wal) = &device.wal {
        let current_wal = device.scratch.0.join("immediate-before-swap.sqlitedb-wal");
        super::capture_afc_file(&mut device.afc, MUSIC_DATABASE_WAL, &current_wal, 256 * 1024 * 1024).await?;
        ensure!(super::files_equal(wal, &current_wal)?, "iPhone 曲庫 WAL 在準備替換期間變動；已停止切換");
    }

    let initial_listing = device.afc.list_dir("/iTunes_Control/iTunes").await?;
    let has_wal = initial_listing.iter().any(|name| name == "MediaLibrary.sqlitedb-wal");
    let has_shm = initial_listing.iter().any(|name| name == "MediaLibrary.sqlitedb-shm");
    let mut moved_database = false;
    let mut moved_wal = false;
    let mut moved_shm = false;
    let swap_result = async {
        device.afc.rename(MUSIC_DATABASE, &previous_database).await?;
        moved_database = true;
        if has_wal {
            device.afc.rename(MUSIC_DATABASE_WAL, &remote_wal_backup).await?;
            moved_wal = true;
        }
        if has_shm {
            device.afc.rename(MUSIC_DATABASE_SHM, &remote_shm_backup).await?;
            moved_shm = true;
        }
        device.afc.rename(&pending_database, MUSIC_DATABASE).await?;
        Ok::<(), idevice::IdeviceError>(())
    }.await;
    if let Err(error) = swap_result {
        let restore = restore_previous_database(
            &mut device.afc,
            &previous_database,
            &failed_database,
            has_wal,
            &remote_wal_backup,
            has_shm,
            &remote_shm_backup,
            &failed_wal,
            &failed_shm,
            moved_database,
            moved_wal,
            moved_shm,
        ).await;
        append_event(backup_directory, "database-swap-failed", &plan, &transaction_id)?;
        return Err(anyhow::anyhow!("曲庫切換失敗：{error}; 復原結果：{restore:?}; 本機備份：{}", backup_directory.display()));
    }
    append_event(backup_directory, "database-swapped-readback-pending", &plan, &transaction_id)?;

    let verification = verify_remote_replacement(
        &mut device,
        &plan,
        &new_location,
        &new_audio_path,
        &new_source.fingerprint.full_file_sha256,
        plan.new_audio_bytes,
        &original_audio_hash,
        fs::metadata(&original_audio)?.len(),
        &staged_database,
    ).await;
    if let Err(error) = verification {
        let restore = restore_previous_database(
            &mut device.afc,
            &previous_database,
            &failed_database,
            has_wal,
            &remote_wal_backup,
            has_shm,
            &remote_shm_backup,
            &failed_wal,
            &failed_shm,
            true,
            moved_wal,
            moved_shm,
        ).await;
        append_event(backup_directory, "readback-failed-rollback-attempted", &plan, &transaction_id)?;
        return Err(anyhow::anyhow!("替換後曲庫讀回驗證失敗：{error:#}; 復原結果：{restore:?}; 本機備份：{}", backup_directory.display()));
    }

    append_event(backup_directory, "verified", &plan, &transaction_id)?;
    Ok(ApplyResult {
        ok: true,
        track_id: plan.track_id,
        new_audio_path,
        local_backup_directory: backup_directory.display().to_string(),
        retained_original_audio_path: plan.old_audio_path,
        retained_remote_database_backup: previous_database,
        note: "歌曲 ID、播放資料與清單關聯已讀回一致。原音訊及舊曲庫備份均保留；請重新開啟 iPhone「音樂」App 測試播放。".into(),
    })
}

fn unix_seconds() -> Result<i64> {
    Ok(i64::try_from(SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs())?)
}

pub(super) fn hash_file(path: &Path) -> Result<String> {
    let mut file = File::open(path)?;
    let mut digest = Sha256::new();
    let mut buffer = [0u8; 1024 * 1024];
    loop {
        let count = file.read(&mut buffer)?;
        if count == 0 { break; }
        digest.update(&buffer[..count]);
    }
    Ok(digest_hex(&digest.finalize()))
}

fn digest_hex(digest: &[u8]) -> String {
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

pub(super) fn create_transaction_id(token: &str) -> Result<String> {
    let mut digest = Sha256::new();
    digest.update(token.as_bytes());
    digest.update(SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos().to_be_bytes());
    digest.update(std::process::id().to_be_bytes());
    Ok(digest_hex(&digest.finalize()))
}

fn append_event(directory: &Path, event: &str, plan: &Plan, transaction_id: &str) -> Result<()> {
    let path = directory.join("transaction.jsonl");
    let mut file = fs::OpenOptions::new().create(true).append(true).open(path)?;
    serde_json::to_writer(&mut file, &serde_json::json!({
        "atUnixSeconds": unix_seconds()?,
        "event": event,
        "trackId": plan.track_id,
        "transactionToken": plan.transaction_token,
        "transactionId": transaction_id,
        "itemPid": plan.item_pid,
    }))?;
    use std::io::Write;
    file.write_all(b"\n")?;
    file.sync_all()?;
    Ok(())
}

pub(super) async fn path_exists(afc: &mut AfcClient, path: &str) -> Result<bool> {
    let (directory, filename) = path.rsplit_once('/').context("AFC 路徑無效")?;
    Ok(afc.list_dir(directory).await?.iter().any(|entry| entry == filename))
}

pub(super) async fn ensure_remote_file_absent(afc: &mut AfcClient, path: &str) -> Result<()> {
    ensure!(!path_exists(afc, path).await?, "iPhone 已有同名替換交易檔；為避免覆寫已停止：{path}");
    Ok(())
}

pub(super) async fn ensure_remote_paths_absent(afc: &mut AfcClient, transaction_id: &str) -> Result<()> {
    ensure!(transaction_id.len() == 64 && transaction_id.bytes().all(|byte| byte.is_ascii_hexdigit()), "交易識別碼格式錯誤");
    let suffix = &transaction_id[..24];
    for path in [
        format!("{MUSIC_DATABASE}.opendesk-{suffix}.backup"),
        format!("{MUSIC_DATABASE_WAL}.opendesk-{suffix}.backup"),
        format!("{MUSIC_DATABASE_SHM}.opendesk-{suffix}.backup"),
        format!("{MUSIC_DATABASE}.opendesk-{suffix}.pending"),
        format!("{MUSIC_DATABASE}.opendesk-{suffix}.previous"),
        format!("{MUSIC_DATABASE}.opendesk-{suffix}.failed"),
        format!("{MUSIC_DATABASE_WAL}.opendesk-{suffix}.failed"),
        format!("{MUSIC_DATABASE_SHM}.opendesk-{suffix}.failed"),
    ] {
        ensure_remote_file_absent(afc, &path).await?;
    }
    Ok(())
}

pub(super) async fn upload_afc_file(afc: &mut AfcClient, local_path: &Path, remote_path: &str, expected_size: u64) -> Result<()> {
    ensure_remote_file_absent(afc, remote_path).await?;
    let info = fs::metadata(local_path)?;
    ensure!(info.is_file() && info.len() == expected_size && expected_size > 0, "本機上傳檔案大小或型態不符");
    let mut local = File::open(local_path)?;
    let mut remote = afc.open(remote_path, AfcFopenMode::WrOnly).await?;
    let mut remaining = expected_size;
    let mut buffer = vec![0u8; 1024 * 1024];
    while remaining > 0 {
        let wanted = usize::try_from(remaining.min(buffer.len() as u64))?;
        local.read_exact(&mut buffer[..wanted])?;
        remote.write_all(&buffer[..wanted]).await?;
        remaining -= wanted as u64;
    }
    let mut extra = [0u8; 1];
    ensure!(local.read(&mut extra)? == 0, "本機上傳檔案在傳輸期間變長");
    remote.flush().await?;
    remote.close().await?;
    Ok(())
}

pub(super) async fn verify_remote_file_hash(
    afc: &mut AfcClient,
    remote_path: &str,
    expected_size: u64,
    expected_hash: &str,
    local_path: &Path,
) -> Result<()> {
    let info = afc.get_file_info(remote_path).await?;
    ensure!(info.st_ifmt == "S_IFREG" && info.size as u64 == expected_size && expected_size > 0, "iPhone 檔案大小或型態與預期不符");
    let mut remote = afc.open(remote_path, AfcFopenMode::RdOnly).await?;
    let mut local = fs::OpenOptions::new().write(true).create_new(true).open(local_path)?;
    let mut digest = Sha256::new();
    let mut remaining = usize::try_from(expected_size)?;
    while remaining > 0 {
        let bytes = remote.read_n(remaining.min(1024 * 1024)).await?;
        ensure!(!bytes.is_empty() && bytes.len() <= remaining, "iPhone 檔案讀回期間長度改變");
        digest.update(&bytes);
        std::io::Write::write_all(&mut local, &bytes)?;
        remaining -= bytes.len();
    }
    remote.close().await?;
    local.sync_all()?;
    ensure!(digest_hex(&digest.finalize()) == expected_hash, "iPhone 檔案 SHA-256 與本機不符");
    Ok(())
}

pub(super) async fn restore_previous_database(
    afc: &mut AfcClient,
    previous_database: &str,
    failed_database: &str,
    has_wal: bool,
    wal_backup: &str,
    has_shm: bool,
    shm_backup: &str,
    failed_wal: &str,
    failed_shm: &str,
    _moved_database: bool,
    moved_wal: bool,
    moved_shm: bool,
) -> Result<()> {
    ensure!(path_exists(afc, previous_database).await?, "找不到保留的原始曲庫，無法自動復原");
    if path_exists(afc, MUSIC_DATABASE).await? {
        ensure_remote_file_absent(afc, failed_database).await?;
        afc.rename(MUSIC_DATABASE, failed_database).await?;
    }
    afc.rename(previous_database, MUSIC_DATABASE).await?;

    for (exists, moved, live, backup, failed) in [
        (has_wal, moved_wal, MUSIC_DATABASE_WAL, wal_backup, failed_wal),
        (has_shm, moved_shm, MUSIC_DATABASE_SHM, shm_backup, failed_shm),
    ] {
        if moved {
            if path_exists(afc, live).await? {
                ensure_remote_file_absent(afc, failed).await?;
                afc.rename(live, failed).await?;
            }
            if exists {
                ensure!(path_exists(afc, backup).await?, "找不到原始 WAL／SHM 備份，無法完整復原");
                afc.rename(backup, live).await?;
            }
        } else if !exists && path_exists(afc, live).await? {
            ensure_remote_file_absent(afc, failed).await?;
            afc.rename(live, failed).await?;
        }
    }
    Ok(())
}

pub(super) async fn verify_remote_replacement(
    device: &mut DeviceLibrary,
    plan: &Plan,
    new_location: &str,
    new_audio_path: &str,
    new_audio_hash: &str,
    new_audio_size: u64,
    original_audio_hash: &str,
    original_audio_size: u64,
    staged_database: &Path,
) -> Result<()> {
    let actual_database = device.scratch.0.join("replacement-db-readback");
    super::capture_afc_file(&mut device.afc, MUSIC_DATABASE, &actual_database, 64 * 1024 * 1024).await?;
    ensure!(hash_file(&actual_database)? == hash_file(staged_database)?, "iPhone 曲庫與已驗證暫存曲庫不一致");
    let actual = read_database_snapshot(&actual_database)?;
    let staged = read_database_snapshot(staged_database)?;
    ensure!(actual.version == staged.version && actual.schema == staged.schema && actual.tables == staged.tables, "iPhone 曲庫讀回的歌曲、統計或清單資料與預期不一致");
    verify_remote_file_hash(
        &mut device.afc,
        new_audio_path,
        new_audio_size,
        new_audio_hash,
        &device.scratch.0.join("replacement-audio-readback"),
    ).await?;
    verify_remote_file_hash(
        &mut device.afc,
        &plan.old_audio_path,
        original_audio_size,
        original_audio_hash,
        &device.scratch.0.join("original-audio-after-readback"),
    ).await.context("確認原音訊仍完整保留")?;
    let item_extra = actual.tables.get("item_extra").context("讀回曲庫缺少歌曲索引表")?;
    let item_pid_column = item_extra.columns.iter().position(|column| column == "item_pid").context("歌曲索引缺少 item_pid")?;
    let location_column = item_extra.columns.iter().position(|column| column == "location").context("歌曲索引缺少 location")?;
    ensure!(item_extra.rows.keys().any(|row| {
        row.get(item_pid_column) == Some(&Cell::Integer(plan.item_pid))
            && row.get(location_column) == Some(&Cell::Text(new_location.to_owned()))
    }), "讀回曲庫未指向新的音訊檔");
    Ok(())
}

pub(super) async fn capture_library(udid: &str) -> Result<DeviceLibrary> {
    use music_protocol::catalogue::sqlite::{read_library_state, read_snapshot};

    let provider = crate::music_provider(udid, "OpenPhoneDesk audio replacement preflight").await?;
    let mut afc = AfcClient::connect(provider.as_ref()).await.context("無法啟動 AFC 曲庫連線")?;
    let scratch = super::CaptureDirectory::create()?;
    let second = super::CaptureDirectory::create()?;
    let database = scratch.0.join("MediaLibrary.sqlitedb");
    let wal_path = scratch.0.join("MediaLibrary.sqlitedb-wal");
    let listing = afc.list_dir("/iTunes_Control/iTunes").await?;
    ensure!(listing.iter().any(|name| name == "MediaLibrary.sqlitedb"), "AFC 曲庫目錄缺少資料庫");
    let has_wal = listing.iter().any(|name| name == "MediaLibrary.sqlitedb-wal");
    super::capture_afc_file(&mut afc, MUSIC_DATABASE, &database, 64 * 1024 * 1024).await?;
    if has_wal {
        super::capture_afc_file(&mut afc, MUSIC_DATABASE_WAL, &wal_path, 256 * 1024 * 1024).await?;
    }
    let second_database = second.0.join("MediaLibrary.sqlitedb");
    super::capture_afc_file(&mut afc, MUSIC_DATABASE, &second_database, 64 * 1024 * 1024).await?;
    ensure!(super::files_equal(&database, &second_database)?, "iPhone 曲庫讀取期間變動；已停止替換預覽");
    let wal = if has_wal {
        let second_wal = second.0.join("MediaLibrary.sqlitedb-wal");
        super::capture_afc_file(&mut afc, MUSIC_DATABASE_WAL, &second_wal, 256 * 1024 * 1024).await?;
        ensure!(super::files_equal(&wal_path, &second_wal)?, "iPhone 曲庫 WAL 讀取期間變動；已停止替換預覽");
        Some(wal_path)
    } else {
        ensure!(!afc.list_dir("/iTunes_Control/iTunes").await?.iter().any(|name| name == "MediaLibrary.sqlitedb-wal"), "iPhone 曲庫 WAL 讀取期間出現；已停止替換預覽");
        None
    };
    let catalog = read_snapshot(&database, wal.as_deref(), &scratch.0)?;
    let library_state = read_library_state(&database, wal.as_deref(), &scratch.0)?;
    ensure!(catalog.user_version() == library_state.user_version, "曲庫快照版本不一致");
    Ok(DeviceLibrary { afc, scratch, database, wal, catalog, library_state })
}

async fn capture_audio(afc: &mut AfcClient, remote_path: &str, local_path: &Path) -> Result<()> {
    let info = afc.get_file_info(remote_path).await?;
    ensure!(info.st_ifmt == "S_IFREG" && info.size > 0 && info.size <= MAX_AUDIO_BYTES, "iPhone 音訊檔案大小或型態不受支援");
    let mut remote = afc.open(remote_path, AfcFopenMode::RdOnly).await?;
    let mut local = File::create(local_path)?;
    let mut remaining = info.size;
    while remaining > 0 {
        let bytes = remote.read_n(remaining.min(1024 * 1024)).await?;
        ensure!(!bytes.is_empty() && bytes.len() <= remaining, "iPhone 音訊讀取期間長度改變");
        std::io::Write::write_all(&mut local, &bytes)?;
        remaining -= bytes.len();
    }
    remote.close().await?;
    local.sync_all()?;
    let after = afc.get_file_info(remote_path).await?;
    ensure!(after.size == info.size && after.modified == info.modified, "iPhone 音訊讀取期間被修改");
    Ok(())
}

fn parse_track_id(value: &str) -> Result<u64> {
    ensure!(value.len() == 16 && value.bytes().all(|byte| byte.is_ascii_hexdigit()), "歌曲 ID 格式無效");
    Ok(u64::from_str_radix(value, 16)?)
}

fn validate_music_audio_path(path: &str) -> Result<()> {
    ensure!(
        path.starts_with("/iTunes_Control/Music/")
            && !path.contains('\\')
            && path.split('/').skip(1).all(|part| !part.is_empty() && part != "." && part != ".."),
        "目標音訊路徑不在本機 Music 資料夾；已停止"
    );
    Ok(())
}

fn ensure_stream_compatible(old: &Source, new: &Source) -> Result<()> {
    ensure!(old.format() == new.format(), "替換音訊編碼必須與原歌曲相同");
    ensure!(old.fingerprint.audio.sample_rate == new.fingerprint.audio.sample_rate, "替換音訊取樣率必須與原歌曲相同");
    ensure!(old.fingerprint.audio.channels == new.fingerprint.audio.channels, "替換音訊聲道數必須與原歌曲相同");
    Ok(())
}

fn ensure_database_playback_matches(database: &Path, item_pid: i64, source: &Source) -> Result<()> {
    let connection = Connection::open_with_flags(database, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let (audio_format, sample_rate): (i64, f64) = connection.query_row(
        "SELECT audio_format, sample_rate FROM item_playback WHERE item_pid=?1",
        [item_pid],
        |row| Ok((row.get(0)?, row.get(1)?)),
    ).context("曲庫缺少目標歌曲的播放格式記錄")?;
    ensure!(audio_format == i64::from(source.format().audio_format()), "曲庫播放格式與原音訊不一致");
    ensure!((sample_rate - f64::from(source.fingerprint.audio.sample_rate)).abs() < 0.5, "曲庫取樣率與原音訊不一致");
    Ok(())
}

fn source_duration_ms(source: &Source) -> Result<u64> {
    if let Some(timing) = &source.apple_timing {
        return Ok(timing.total_time_ms);
    }
    if let Some(stream) = &source.stream {
        return stream
            .valid_samples
            .checked_mul(1000)
            .and_then(|value| value.checked_div(u64::from(source.fingerprint.audio.sample_rate)))
            .context("替換音訊長度計算失敗");
    }
    let timing = source.timing.as_ref().context("替換音訊缺少可驗證長度")?;
    timing
        .physical
        .coded_duration
        .samples
        .checked_mul(1000)
        .and_then(|value| value.checked_div(u64::from(timing.physical.coded_duration.sample_rate)))
        .context("替換音訊長度計算失敗")
}

fn transaction_token(
    database: &Path,
    wal: Option<&Path>,
    old: &Source,
    new: &Source,
    sync_id: u64,
    old_audio_path: &str,
) -> Result<String> {
    let mut hash = Sha256::new();
    hash.update(fs::read(database)?);
    if let Some(wal) = wal { hash.update(fs::read(wal)?); }
    hash.update(old.fingerprint.full_file_sha256.as_bytes());
    hash.update(new.fingerprint.full_file_sha256.as_bytes());
    hash.update(sync_id.to_be_bytes());
    hash.update(old_audio_path.as_bytes());
    Ok(hash.finalize().iter().map(|byte| format!("{byte:02x}")).collect())
}

#[derive(Clone, PartialEq, Eq)]
pub(super) struct TableSnapshot {
    pub(super) columns: Vec<String>,
    pub(super) rows: BTreeMap<Vec<Cell>, u32>,
}

#[derive(Clone, PartialEq, Eq)]
pub(super) struct DatabaseSnapshot {
    pub(super) version: i64,
    pub(super) schema: Vec<(String, String, String, String)>,
    pub(super) tables: BTreeMap<String, TableSnapshot>,
}

/// Change only the staged row that points at the replacement audio file.
/// Callers must first confirm identical codec, sample rate, and channel count.
/// Playback metadata is intentionally retained.
fn update_staged_audio_reference(
    database: &Path,
    item_pid: i64,
    location: &str,
    file_size: u64,
    total_time_ms: u64,
    date_modified: i64,
) -> Result<()> {
    ensure!(item_pid > 0, "歌曲資料庫 ID 無效");
    ensure!(
        location.starts_with('F')
            && location.len() <= 128
            && location.split('/').all(|part| {
                !part.is_empty()
                    && part != "."
                    && part != ".."
                    && part.bytes().all(|byte| byte.is_ascii_alphanumeric() || b"._-".contains(&byte))
            }),
        "替換音訊路徑不符合 Music 檔名格式"
    );
    let file_size = i64::try_from(file_size).context("替換音訊超出資料庫可記錄的大小")?;
    let total_time_ms = i64::try_from(total_time_ms).context("替換音訊長度超出資料庫可記錄範圍")?;
    ensure!(file_size > 0 && total_time_ms > 0, "替換音訊大小或長度無效");

    let mut connection = Connection::open(database).context("開啟私有曲庫副本")?;
    connection.pragma_update(None, "journal_mode", "DELETE")?;
    let transaction = connection.transaction()?;
    let updated = transaction.execute(
        "UPDATE item_extra SET location = ?1, file_size = ?2, total_time_ms = ?3, date_modified = ?4 WHERE item_pid = ?5",
        params![location, file_size, total_time_ms, date_modified, item_pid],
    )?;
    ensure!(updated == 1, "曲庫中找不到唯一的歌曲記錄；已停止更新");
    transaction.commit()?;
    ensure!(
        connection.query_row("PRAGMA integrity_check", [], |row| row.get::<_, String>(0))? == "ok",
        "替換後的曲庫副本未通過 SQLite 完整性檢查"
    );
    connection.close().map_err(|(_, error)| error)?;
    Ok(())
}

/// Refuse a staged database unless only the target audio reference and its
/// mirrored item_state location changed. Stats, playlist membership/order,
/// item IDs, playback rows, and all unrelated rows must remain exactly equal.
fn validate_staged_catalogue(
    before: &DatabaseSnapshot,
    after: &DatabaseSnapshot,
    item_pid: i64,
    new_location: &str,
    new_file_size: u64,
    new_total_time_ms: u64,
    new_date_modified: i64,
) -> Result<()> {
    ensure!(before.version == after.version, "曲庫版本在暫存更新時改變");
    ensure!(before.schema == after.schema, "暫存更新改變了曲庫結構");
    ensure!(before.tables.len() == after.tables.len(), "暫存更新改變了資料表數量");
    for required in ["item", "item_extra", "item_playback", "item_stats", "container_item", "item_state"] {
        ensure!(before.tables.contains_key(required), "曲庫缺少必要資料表 {required}");
    }

    for (name, old_table) in &before.tables {
        let new_table = after.tables.get(name).with_context(|| format!("暫存後缺少資料表 {name}"))?;
        ensure!(old_table.columns == new_table.columns, "暫存更新改變了 {name} 欄位");
        match name.as_str() {
            "item_extra" => validate_target_row(
                old_table,
                new_table,
                item_pid,
                &[
                    ("location", Cell::Text(new_location.to_owned())),
                    ("file_size", Cell::Integer(i64::try_from(new_file_size)?)),
                    (
                        "total_time_ms",
                        number_cell(new_table, "total_time_ms", item_pid, new_total_time_ms)?,
                    ),
                    ("date_modified", Cell::Integer(new_date_modified)),
                ],
                &["location", "file_size", "total_time_ms", "date_modified"],
            )?,
            "item_state" => validate_target_row(
                old_table,
                new_table,
                item_pid,
                &[("location", Cell::Text(new_location.to_owned()))],
                &["location"],
            )?,
            _ => ensure!(old_table.rows == new_table.rows, "暫存更新意外改變 {name} 資料表"),
        }
    }
    Ok(())
}

fn build_staged_database(
    database: &Path,
    wal: Option<&Path>,
    work_directory: &Path,
    item_pid: i64,
    new_location: &str,
    new_file_size: u64,
    new_total_time_ms: u64,
    date_modified: i64,
) -> Result<PathBuf> {
    fs::create_dir(work_directory).context("建立獨立的音樂資料庫交易目錄")?;
    let baseline_dir = work_directory.join("baseline");
    let staged_dir = work_directory.join("staged");
    fs::create_dir(&baseline_dir)?;
    fs::create_dir(&staged_dir)?;
    let baseline_database = copy_database_pair(database, wal, &baseline_dir)?;
    let staged_database = copy_database_pair(database, wal, &staged_dir)?;
    checkpoint_local_copy(&baseline_database)?;
    checkpoint_local_copy(&staged_database)?;
    let before = read_database_snapshot(&baseline_database)?;

    update_staged_audio_reference(
        &staged_database,
        item_pid,
        new_location,
        new_file_size,
        new_total_time_ms,
        date_modified,
    )?;
    let after = read_database_snapshot(&staged_database)?;
    validate_staged_catalogue(
        &before,
        &after,
        item_pid,
        new_location,
        new_file_size,
        new_total_time_ms,
        date_modified,
    )
    .context("確認歌曲統計、歌單關聯與其他資料列完全保留")?;
    Ok(staged_database)
}

pub(super) fn copy_database_pair(database: &Path, wal: Option<&Path>, directory: &Path) -> Result<PathBuf> {
    let output = directory.join("MediaLibrary.sqlitedb");
    fs::copy(database, &output).context("複製曲庫至私有交易目錄")?;
    if let Some(wal) = wal {
        fs::copy(wal, directory.join("MediaLibrary.sqlitedb-wal"))
            .context("複製曲庫 WAL 至私有交易目錄")?;
    }
    Ok(output)
}

pub(super) fn checkpoint_local_copy(database: &Path) -> Result<()> {
    let connection = Connection::open(database)?;
    let journal_mode: String = connection.pragma_query_value(None, "journal_mode", |row| row.get(0))?;
    if journal_mode.eq_ignore_ascii_case("wal") {
        connection.pragma_update(None, "wal_checkpoint", "FULL")?;
    }
    let mode: String = connection.pragma_query_value(None, "journal_mode", |row| row.get(0))?;
    ensure!(mode.eq_ignore_ascii_case("delete"), "私有曲庫無法切換至安全的單檔模式");
    ensure!(
        connection.query_row("PRAGMA integrity_check", [], |row| row.get::<_, String>(0))? == "ok",
        "私有曲庫副本未通過 SQLite 完整性檢查"
    );
    connection.close().map_err(|(_, error)| error)?;
    Ok(())
}

pub(super) fn read_database_snapshot(database: &Path) -> Result<DatabaseSnapshot> {
    let connection = Connection::open_with_flags(database, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    ensure!(
        connection.query_row("PRAGMA integrity_check", [], |row| row.get::<_, String>(0))? == "ok",
        "SQLite 完整性檢查失敗"
    );
    let version = connection.pragma_query_value(None, "user_version", |row| row.get(0))?;
    let mut schema_statement = connection.prepare(
        "SELECT type, name, tbl_name, COALESCE(sql, '') FROM sqlite_schema ORDER BY type, name",
    )?;
    let schema: Vec<(String, String, String, String)> = schema_statement
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let table_names = schema
        .iter()
        .filter(|entry| entry.0 == "table" && !entry.1.starts_with("sqlite_"))
        .map(|entry| entry.1.clone())
        .collect::<Vec<_>>();
    ensure!(!table_names.is_empty() && table_names.len() <= MAX_TABLES, "曲庫資料表數量超出上限");

    let mut tables = BTreeMap::new();
    let mut total_rows = 0usize;
    let mut total_cells = 0usize;
    for name in table_names {
        ensure!(name.len() <= 256 && !name.chars().any(char::is_control), "SQLite 資料表名稱不受支援");
        let quoted = format!("\"{}\"", name.replace('"', "\"\""));
        let mut columns_statement = connection.prepare(&format!("PRAGMA table_xinfo({quoted})"))?;
        let columns = columns_statement
            .query_map([], |row| row.get::<_, String>(1))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        ensure!(!columns.is_empty() && columns.len() <= 256, "曲庫欄位數量超出上限");

        let mut statement = connection.prepare(&format!("SELECT * FROM {quoted}"))?;
        ensure!(statement.column_count() == columns.len(), "曲庫含不支援的隱藏或產生欄位");
        let mut cursor = statement.query([])?;
        let mut rows = BTreeMap::<Vec<Cell>, u32>::new();
        while let Some(row) = cursor.next()? {
            total_rows += 1;
            total_cells = total_cells.saturating_add(columns.len());
            ensure!(total_rows <= MAX_ROWS && total_cells <= MAX_CELLS, "曲庫資料量超出安全上限");
            let values = (0..columns.len())
                .map(|index| cell(row.get_ref(index)?))
                .collect::<Result<Vec<_>>>()?;
            *rows.entry(values).or_default() += 1;
        }
        tables.insert(name, TableSnapshot { columns, rows });
    }
    Ok(DatabaseSnapshot { version, schema, tables })
}

fn cell(value: ValueRef<'_>) -> Result<Cell> {
    Ok(match value {
        ValueRef::Null => Cell::Null,
        ValueRef::Integer(value) => Cell::Integer(value),
        ValueRef::Real(value) => Cell::Real(value.to_bits()),
        ValueRef::Text(value) => Cell::Text(std::str::from_utf8(value)?.to_owned()),
        ValueRef::Blob(value) => Cell::Blob(value.to_vec()),
    })
}

fn number_cell(table: &TableSnapshot, column: &str, item_pid: i64, value: u64) -> Result<Cell> {
    let index = table.columns.iter().position(|name| name == column).context("曲庫必要欄位缺失")?;
    let row = one(table, "item_pid", item_pid)?;
    Ok(match row.get(index).context("曲庫資料列欄位不足")? {
        Cell::Real(_) => Cell::Real((value as f64).to_bits()),
        Cell::Integer(_) => Cell::Integer(i64::try_from(value)?),
        _ => anyhow::bail!("曲庫的 {column} 欄位型別不受支援"),
    })
}

fn one<'a>(table: &'a TableSnapshot, key: &str, id: i64) -> Result<&'a Vec<Cell>> {
    let column = table.columns.iter().position(|name| name == key).context("曲庫必要識別欄位缺失")?;
    let mut rows = table.rows.iter().filter(|(row, _)| row.get(column) == Some(&Cell::Integer(id)));
    let (row, count) = rows.next().context("曲庫快照找不到目標歌曲資料列")?;
    ensure!(*count == 1 && rows.next().is_none(), "曲庫快照中的目標歌曲資料列不唯一");
    Ok(row)
}

fn validate_target_row(
    before: &TableSnapshot,
    after: &TableSnapshot,
    item_pid: i64,
    expected: &[(&str, Cell)],
    allowed_changes: &[&str],
) -> Result<()> {
    let key = before.columns.iter().position(|name| name == "item_pid").context("曲庫必要歌曲 ID 欄位缺失")?;
    let old = one(before, "item_pid", item_pid)?;
    let new = one(after, "item_pid", item_pid)?;
    let mut old_rest = before.rows.clone();
    let mut new_rest = after.rows.clone();
    decrement_row(&mut old_rest, old)?;
    decrement_row(&mut new_rest, new)?;
    ensure!(old_rest == new_rest, "暫存更新在目標歌曲以外改變資料列");

    for (column, wanted) in expected {
        let index = before.columns.iter().position(|name| name == column).context("曲庫必要欄位缺失")?;
        ensure!(new.get(index) == Some(wanted), "替換後 {column} 與預期不符");
    }
    for (index, (old_value, new_value)) in old.iter().zip(new).enumerate() {
        if old_value != new_value {
            ensure!(allowed_changes.contains(&before.columns[index].as_str()), "替換更新意外改變欄位 {}", before.columns[index]);
        }
    }
    ensure!(old.get(key) == Some(&Cell::Integer(item_pid)), "原歌曲 ID 不符");
    Ok(())
}

fn decrement_row(rows: &mut BTreeMap<Vec<Cell>, u32>, row: &[Cell]) -> Result<()> {
    let count = rows.get_mut(row).context("曲庫快照缺少目標資料列")?;
    ensure!(*count == 1, "曲庫快照中的目標資料列不唯一");
    rows.remove(row);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    struct Scratch(PathBuf);

    impl Scratch {
        fn new() -> Self {
            let nonce = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
            let path = std::env::temp_dir().join(format!("opendesk-audio-replacement-{}-{nonce}", std::process::id()));
            fs::create_dir(&path).unwrap();
            Self(path)
        }

        fn path(&self, name: &str) -> PathBuf { self.0.join(name) }
    }

    impl Drop for Scratch {
        fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); }
    }

    #[test]
    fn staged_audio_reference_preserves_track_stats_and_playlist_rows() {
        let scratch = Scratch::new();
        let source = scratch.path("MediaLibrary.sqlitedb");
        let setup = Connection::open(&source).unwrap();
        setup.execute_batch(
            "PRAGMA user_version=2410000;
             CREATE TABLE item(item_pid INTEGER PRIMARY KEY, sync_id INTEGER NOT NULL);
             CREATE TABLE item_extra(item_pid INTEGER PRIMARY KEY, location TEXT NOT NULL, file_size INTEGER NOT NULL, total_time_ms REAL NOT NULL, date_modified INTEGER NOT NULL);
             CREATE TABLE item_state(item_pid INTEGER PRIMARY KEY, location TEXT NOT NULL);
             CREATE TABLE item_playback(item_pid INTEGER PRIMARY KEY, audio_format INTEGER NOT NULL, sample_rate REAL NOT NULL);
             CREATE TABLE item_stats(item_pid INTEGER PRIMARY KEY, play_count_user INTEGER NOT NULL, user_rating INTEGER NOT NULL);
             CREATE TABLE container_item(container_item_pid INTEGER PRIMARY KEY, container_pid INTEGER NOT NULL, item_pid INTEGER NOT NULL, position INTEGER NOT NULL);
             CREATE TRIGGER item_state_extra_update_sync AFTER UPDATE ON item_extra BEGIN UPDATE item_state SET location=NEW.location WHERE item_pid=NEW.item_pid; END;
             INSERT INTO item VALUES (10, 10010), (11, 10011);
             INSERT INTO item_extra VALUES (10, 'FOLD.m4a', 1234, 1000, 1), (11, 'FKEEP.m4a', 555, 2000, 1);
             INSERT INTO item_state VALUES (10, 'FOLD.m4a'), (11, 'FKEEP.m4a');
             INSERT INTO item_playback VALUES (10, 601, 44100), (11, 301, 48000);
             INSERT INTO item_stats VALUES (10, 7, 80), (11, 2, 60);
             INSERT INTO container_item VALUES (1, 50, 10, 0), (2, 51, 10, 3), (3, 50, 11, 1);",
        ).unwrap();
        drop(setup);

        let staged = build_staged_database(
            &source, None, &scratch.path("transaction"), 10, "FNEW.m4a", 4321, 2300, 99,
        ).unwrap();
        let result = Connection::open(staged).unwrap();
        let track: (i64, String, i64, f64, i64) = result.query_row(
            "SELECT item_pid, location, file_size, total_time_ms, date_modified FROM item_extra WHERE item_pid=10",
            [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?)),
        ).unwrap();
        assert_eq!(track, (10, "FNEW.m4a".into(), 4321, 2300.0, 99));
        let stats: (i64, i64) = result.query_row(
            "SELECT play_count_user, user_rating FROM item_stats WHERE item_pid=10",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        ).unwrap();
        assert_eq!(stats, (7, 80));
        let playlist_rows: Vec<(i64, i64, i64)> = result.prepare(
            "SELECT container_pid, position, container_item_pid FROM container_item WHERE item_pid=10 ORDER BY container_pid",
        ).unwrap().query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
            .unwrap().collect::<rusqlite::Result<_>>().unwrap();
        assert_eq!(playlist_rows, [(50, 0, 1), (51, 3, 2)]);
        let playback: (i64, f64) = result.query_row(
            "SELECT audio_format, sample_rate FROM item_playback WHERE item_pid=10",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        ).unwrap();
        assert_eq!(playback, (601, 44100.0));
    }
}
