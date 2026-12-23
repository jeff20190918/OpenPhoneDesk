use anyhow::{Context, Result};
mod audio_replacement;
mod playlist_edit;
mod wifi_provider;
use idevice::{
    IdeviceService,
    afc::{AfcClient, opcode::AfcFopenMode},
    lockdown::LockdownClient,
    pairing_file::PairingFile,
    provider::{IdeviceProvider, UsbmuxdProvider},
    usbmuxd::{Connection, UsbmuxdAddr, UsbmuxdDevice},
};
use music_protocol as _;
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{
    env,
    fs::{self, File},
    io::{BufWriter, Read, Write},
    path::{Path, PathBuf},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

#[derive(Serialize)]
struct DeviceRecord {
    udid: String,
    transport: &'static str,
}

#[derive(Serialize)]
struct DeviceInfo {
    model: String,
    ios_version: String,
    build_version: String,
}

#[derive(Serialize)]
struct DeviceResponse {
    ok: bool,
    devices: Vec<DeviceRecord>,
    #[serde(skip_serializing_if = "Option::is_none")]
    device_info: Option<DeviceInfo>,
    error: Option<String>,
}

#[derive(Serialize)]
struct PreviewResponse {
    ok: bool,
    preview: Option<LocalTrackPreview>,
    error: Option<String>,
}

#[derive(Serialize)]
struct MusicCatalogResponse {
    ok: bool,
    user_version: i64,
    user_version_tested: bool,
    full_model_shape: bool,
    track_count: usize,
    tracks: Vec<CatalogTrack>,
    playlists: Vec<CatalogPlaylist>,
    error: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct MusicCatalogBackup<'a> {
    schema: &'static str,
    exported_at_unix_seconds: u64,
    catalogue: MusicCatalogBackupInfo,
    tracks: &'a [CatalogTrack],
    playlists: &'a [CatalogPlaylist],
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct MusicCatalogBackupInfo {
    user_version: i64,
    user_version_tested: bool,
    full_model_shape: bool,
}

#[derive(Serialize)]
struct MusicAudioExportResponse {
    #[serde(rename = "type")]
    message_type: &'static str,
    ok: bool,
    output_directory: String,
    total_tracks: usize,
    exported_tracks: usize,
    skipped_tracks: usize,
    bytes_written: u64,
    error: Option<String>,
}

#[derive(Serialize)]
struct MusicAudioExportProgress {
    #[serde(rename = "type")]
    message_type: &'static str,
    title: String,
    completed: usize,
    total: usize,
}

#[derive(Serialize)]
struct CatalogTrack {
    internal_id: i64,
    sync_id: u64,
    title: String,
    artist: String,
    album: String,
    genre: Option<String>,
    composer: Option<String>,
    album_artist: String,
    year: u32,
    track_number: u32,
    track_count: u32,
    disc_number: u32,
    disc_count: u32,
    is_compilation: bool,
    file_size: u64,
    is_local: bool,
    play_count_user: u32,
    play_count_recent: u32,
    skip_count_user: u32,
    skip_count_recent: u32,
    has_been_played: bool,
    user_rating: u32,
    user_rating_is_derived: bool,
    liked_state: u32,
}

#[derive(Serialize)]
struct CatalogPlaylist {
    id: String,
    sync_id: String,
    name: String,
    is_primary: bool,
    is_hidden: bool,
    is_smart: bool,
    distinguished_kind: i64,
    members: Option<Vec<CatalogPlaylistMember>>,
}

#[derive(Serialize)]
struct CatalogPlaylistMember {
    item_pid: i64,
    track_id: Option<String>,
    title: Option<String>,
    artist: Option<String>,
    album: Option<String>,
    play_count_user: u32,
    play_count_recent: u32,
    skip_count_user: u32,
    skip_count_recent: u32,
    has_been_played: bool,
    user_rating: u32,
    user_rating_is_derived: bool,
    liked_state: u32,
}

#[derive(Serialize)]
struct LocalTrackPreview {
    codec: &'static str,
    title: Option<String>,
    artist: Option<String>,
    album: Option<String>,
    file_bytes: u64,
    sample_rate: u32,
    channels: u8,
}

#[tokio::main]
async fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    if let [flag, path] = args.as_slice() {
        if flag == "--preview" {
            let response = match music_protocol::media::mpeg::read(Path::new(path)) {
                Ok(source) => {
                    let (sample_rate, channels) = source.stream.as_ref().map_or_else(
                        || {
                            (
                                source.fingerprint.audio.sample_rate,
                                source.fingerprint.audio.channels,
                            )
                        },
                        |stream| (stream.encoded.sample_rate, stream.encoded.channels),
                    );
                    PreviewResponse {
                        ok: true,
                        preview: Some(LocalTrackPreview {
                            codec: source.codec,
                            title: source.metadata.title.first().cloned(),
                            artist: source.metadata.artist.first().cloned(),
                            album: source.metadata.album.first().cloned(),
                            file_bytes: source.fingerprint.file_bytes,
                            sample_rate,
                            channels,
                        }),
                        error: None,
                    }
                }
                Err(error) => PreviewResponse {
                    ok: false,
                    preview: None,
                    error: Some(format!("{error:#}")),
                },
            };
            let failed = !response.ok;
            println!("{}", serde_json::to_string(&response).expect("JSON serialization"));
            if failed {
                std::process::exit(2);
            }
            return;
        }
    }

    if let [flag, udid, track_id, source_path] = args.as_slice() {
        if flag == "--plan-audio-replacement" && !udid.is_empty() {
            let result = tokio::time::timeout(
                Duration::from_secs(180),
                audio_replacement::plan(udid, track_id, Path::new(source_path)),
            )
            .await;
            match result {
                Ok(Ok(plan)) => println!("{}", serde_json::to_string(&plan).expect("JSON serialization")),
                Ok(Err(error)) => {
                    println!("{}", serde_json::json!({"ok": false, "error": format!("{error:#}")}));
                    std::process::exit(2);
                }
                Err(_) => {
                    println!("{}", serde_json::json!({"ok": false, "error": "音檔替換預覽逾時；iPhone 未變更"}));
                    std::process::exit(2);
                }
            }
            return;
        }
    }

    if let [flag, udid, track_id, source_path, backup_directory, token, experiment_flag] = args.as_slice() {
        if flag == "--apply-audio-replacement" && experiment_flag == "--experimental-ios-27-3-beta" {
            let result = tokio::time::timeout(
                Duration::from_secs(30 * 60),
                audio_replacement::apply(
                    udid,
                    track_id,
                    Path::new(source_path),
                    Path::new(backup_directory),
                    token,
                    true,
                ),
            )
            .await;
            match result {
                Ok(Ok(result)) => println!("{}", serde_json::to_string(&result).expect("JSON serialization")),
                Ok(Err(error)) => {
                    println!("{}", serde_json::json!({"ok": false, "error": format!("{error:#}")}));
                    std::process::exit(2);
                }
                Err(_) => {
                    println!("{}", serde_json::json!({"ok": false, "error": "音檔替換交易逾時；請檢查本機 transaction.jsonl 與 iPhone 保留的 .previous 曲庫檔，再決定是否重新操作。"}));
                    std::process::exit(2);
                }
            }
            return;
        }
    }

    if let [flag, udid, playlist_id, request_json] = args.as_slice() {
        if flag == "--plan-playlist-edit" && !udid.is_empty() {
            let result = match serde_json::from_str::<playlist_edit::Request>(request_json) {
                Ok(request) => tokio::time::timeout(Duration::from_secs(180), playlist_edit::plan(udid, playlist_id, request)).await,
                Err(error) => {
                    println!("{}", serde_json::json!({"ok": false, "error": format!("清單編輯要求格式錯誤：{error}")}));
                    std::process::exit(2);
                }
            };
            match result {
                Ok(Ok(plan)) => println!("{}", serde_json::to_string(&plan).expect("JSON serialization")),
                Ok(Err(error)) => {
                    println!("{}", serde_json::json!({"ok": false, "error": format!("{error:#}")}));
                    std::process::exit(2);
                }
                Err(_) => {
                    println!("{}", serde_json::json!({"ok": false, "error": "播放清單編輯預覽逾時；iPhone 未變更"}));
                    std::process::exit(2);
                }
            }
            return;
        }
    }

    if let [flag, udid, playlist_id, request_json, backup_directory, token, experiment_flag] = args.as_slice() {
        if flag == "--apply-playlist-edit" && experiment_flag == "--experimental-ios-27-3-beta" {
            let request = match serde_json::from_str::<playlist_edit::Request>(request_json) {
                Ok(request) => request,
                Err(error) => {
                    println!("{}", serde_json::json!({"ok": false, "error": format!("清單編輯要求格式錯誤：{error}")}));
                    std::process::exit(2);
                }
            };
            let result = tokio::time::timeout(
                Duration::from_secs(30 * 60),
                playlist_edit::apply(udid, playlist_id, request, Path::new(backup_directory), token, true),
            ).await;
            match result {
                Ok(Ok(result)) => println!("{}", serde_json::to_string(&result).expect("JSON serialization")),
                Ok(Err(error)) => {
                    println!("{}", serde_json::json!({"ok": false, "error": format!("{error:#}")}));
                    std::process::exit(2);
                }
                Err(_) => {
                    println!("{}", serde_json::json!({"ok": false, "error": "播放清單編輯交易逾時；請先檢查復原資料夾與 iPhone 保留的 .previous 資料庫，再決定是否操作"}));
                    std::process::exit(2);
                }
            }
            return;
        }
    }

    if let [flag, udid, output_directory] = args.as_slice() {
        if flag == "--export-music-audio" && !udid.is_empty() && !output_directory.is_empty() {
            let output_directory = Path::new(output_directory);
            let result = tokio::time::timeout(
                Duration::from_secs(12 * 60 * 60),
                read_music_catalog(udid, Some(output_directory), None),
            )
            .await;
            let response = match result {
                Ok(Ok((catalog, Some(summary)))) => MusicAudioExportResponse {
                    message_type: "result",
                    ok: true,
                    output_directory: output_directory.display().to_string(),
                    total_tracks: catalog.track_count,
                    exported_tracks: summary.exported_tracks,
                    skipped_tracks: summary.skipped_tracks,
                    bytes_written: summary.bytes_written,
                    error: None,
                },
                Ok(Ok(_)) => MusicAudioExportResponse {
                    message_type: "result",
                    ok: false,
                    output_directory: output_directory.display().to_string(),
                    total_tracks: 0,
                    exported_tracks: 0,
                    skipped_tracks: 0,
                    bytes_written: 0,
                    error: Some("音訊備份未產生結果".to_owned()),
                },
                Ok(Err(error)) => MusicAudioExportResponse {
                    message_type: "result",
                    ok: false,
                    output_directory: output_directory.display().to_string(),
                    total_tracks: 0,
                    exported_tracks: 0,
                    skipped_tracks: 0,
                    bytes_written: 0,
                    error: Some(format!("{error:#}")),
                },
                Err(_) => MusicAudioExportResponse {
                    message_type: "result",
                    ok: false,
                    output_directory: output_directory.display().to_string(),
                    total_tracks: 0,
                    exported_tracks: 0,
                    skipped_tracks: 0,
                    bytes_written: 0,
                    error: Some("完整音訊備份逾時（12 小時）".to_owned()),
                },
            };
            let failed = !response.ok;
            println!("{}", serde_json::to_string(&response).expect("JSON serialization"));
            if failed {
                std::process::exit(2);
            }
            return;
        }
    }

    if let [flag, udid, track_id, output_directory] = args.as_slice() {
        if flag == "--export-music-track" && !udid.is_empty() && !output_directory.is_empty() {
            let track_id = u64::from_str_radix(track_id, 16).unwrap_or(0);
            if track_id == 0 {
                println!("{}", serde_json::json!({"type":"result","ok":false,"error":"歌曲識別碼格式錯誤"}));
                std::process::exit(2);
            }
            let output_directory = Path::new(output_directory);
            let result = tokio::time::timeout(
                Duration::from_secs(30 * 60),
                read_music_catalog(udid, Some(output_directory), Some(track_id)),
            )
            .await;
            let response = match result {
                Ok(Ok((_catalog, Some(summary)))) => MusicAudioExportResponse {
                    message_type: "result",
                    ok: summary.exported_tracks == 1,
                    output_directory: output_directory.display().to_string(),
                    total_tracks: 1,
                    exported_tracks: summary.exported_tracks,
                    skipped_tracks: summary.skipped_tracks,
                    bytes_written: summary.bytes_written,
                    error: (summary.exported_tracks != 1).then(|| "找不到可播放的本機音訊".to_owned()),
                },
                Ok(Ok(_)) => MusicAudioExportResponse {
                    message_type: "result", ok: false,
                    output_directory: output_directory.display().to_string(),
                    total_tracks: 0, exported_tracks: 0, skipped_tracks: 0, bytes_written: 0,
                    error: Some("音訊預覽未產生結果".to_owned()),
                },
                Ok(Err(error)) => MusicAudioExportResponse {
                    message_type: "result", ok: false,
                    output_directory: output_directory.display().to_string(),
                    total_tracks: 0, exported_tracks: 0, skipped_tracks: 0, bytes_written: 0,
                    error: Some(format!("{error:#}")),
                },
                Err(_) => MusicAudioExportResponse {
                    message_type: "result", ok: false,
                    output_directory: output_directory.display().to_string(),
                    total_tracks: 0, exported_tracks: 0, skipped_tracks: 0, bytes_written: 0,
                    error: Some("歌曲預覽逾時（30 分鐘）".to_owned()),
                },
            };
            let failed = !response.ok;
            println!("{}", serde_json::to_string(&response).expect("JSON serialization"));
            if failed { std::process::exit(2); }
            return;
        }
    }

    if let [flag, directory] = args.as_slice() {
        if flag == "--music-catalog-snapshot" {
            let dir = PathBuf::from(directory);
            let database = dir.join("MediaLibrary.sqlitedb");
            let wal = dir.join("MediaLibrary.sqlitedb-wal");
            let result = read_captured_catalog(&database, wal.is_file().then_some(wal.as_path()), &dir, None, None, None).await;
            match result {
                Ok((response, _)) => println!("{}", serde_json::to_string(&response).expect("JSON serialization")),
                Err(error) => {
                    println!("{}", serde_json::json!({"ok": false, "error": format!("{error:#}")}));
                    std::process::exit(2);
                }
            }
            return;
        }
    }

    if let [flag, udid] = args.as_slice() {
        if flag == "--music-catalog" && !udid.is_empty() {
            let result = tokio::time::timeout(Duration::from_secs(90), read_music_catalog(udid, None, None)).await;
            let response = match result {
                Ok(Ok((response, _))) => response,
                Ok(Err(error)) => MusicCatalogResponse {
                    ok: false,
                    user_version: 0,
                    user_version_tested: false,
                    full_model_shape: false,
                    track_count: 0,
                    tracks: Vec::new(),
                    playlists: Vec::new(),
                    error: Some(format!("{error:#}")),
                },
                Err(_) => MusicCatalogResponse {
                    ok: false,
                    user_version: 0,
                    user_version_tested: false,
                    full_model_shape: false,
                    track_count: 0,
                    tracks: Vec::new(),
                    playlists: Vec::new(),
                    error: Some("音樂資料庫讀取逾時（90 秒）".to_owned()),
                },
            };
            let failed = !response.ok;
            println!("{}", serde_json::to_string(&response).expect("JSON serialization"));
            if failed {
                std::process::exit(2);
            }
            return;
        }
    }

    let inspect_udid = match args.as_slice() {
        [] => None,
        [flag, udid] if flag == "--device-info" && !udid.is_empty() => Some(udid.as_str()),
        _ => {
            print_response(DeviceResponse {
                ok: false,
                devices: Vec::new(),
                device_info: None,
                error: Some(
                    "用法：opendesk-music.exe [--device-info UDID | --music-catalog UDID | --export-music-audio UDID 新資料夾 | --export-music-track UDID 歌曲ID 新資料夾 | --plan-audio-replacement UDID 歌曲ID 音樂檔案 | --apply-audio-replacement UDID 歌曲ID 音樂檔案 復原資料夾 預覽權杖 --experimental-ios-27-3-beta | --plan-playlist-edit UDID 清單ID JSON | --apply-playlist-edit UDID 清單ID JSON 復原資料夾 預覽權杖 --experimental-ios-27-3-beta | --preview 音樂檔案]"
                        .to_owned(),
                ),
            });
            std::process::exit(2);
        }
    };

    let result = tokio::time::timeout(Duration::from_secs(8), run(inspect_udid)).await;
    let response = match result {
        Ok(Ok(response)) => response,
        Ok(Err(error)) => DeviceResponse {
            ok: false,
            devices: Vec::new(),
            device_info: None,
            error: Some(format!("{error:#}")),
        },
        Err(_) => DeviceResponse {
            ok: false,
            devices: Vec::new(),
            device_info: None,
            error: Some("裝置查詢逾時（8 秒）".to_owned()),
        },
    };
    let failed = !response.ok;
    print_response(response);
    if failed {
        std::process::exit(2);
    }
}

async fn read_music_catalog(
    udid: &str,
    audio_backup_directory: Option<&Path>,
    selected_track: Option<u64>,
) -> Result<(MusicCatalogResponse, Option<AudioExportSummary>)> {
    let provider = music_provider(udid, "OpenPhoneDesk read-only Music catalogue").await?;
    let mut afc = AfcClient::connect(provider.as_ref()).await.context("無法啟動唯讀 AFC 服務")?;
    let scratch = CaptureDirectory::create()?;
    let second_capture = CaptureDirectory::create()?;
    let database = scratch.0.join("MediaLibrary.sqlitedb");
    let wal_path = scratch.0.join("MediaLibrary.sqlitedb-wal");
    let database_remote = "/iTunes_Control/iTunes/MediaLibrary.sqlitedb";
    let wal_remote = "/iTunes_Control/iTunes/MediaLibrary.sqlitedb-wal";
    let listing = afc.list_dir("/iTunes_Control/iTunes").await.context("列出 Wi-Fi 音樂目錄")?;
    anyhow::ensure!(listing.iter().any(|name| name == "MediaLibrary.sqlitedb"), "AFC 音樂目錄缺少資料庫");
    let has_wal = listing.iter().any(|name| name == "MediaLibrary.sqlitedb-wal");
    capture_afc_file(&mut afc, database_remote, &database, 64 * 1024 * 1024).await.context("讀取音樂資料庫")?;
    if has_wal {
        capture_afc_file(&mut afc, wal_remote, &wal_path, 256 * 1024 * 1024).await?;
    }
    let second_database = second_capture.0.join("MediaLibrary.sqlitedb");
    capture_afc_file(&mut afc, database_remote, &second_database, 64 * 1024 * 1024).await?;
    anyhow::ensure!(files_equal(&database, &second_database)?, "iPhone 音樂資料庫在擷取期間變動；請稍候再讀取");
    let wal = if has_wal {
        let second_wal = second_capture.0.join("MediaLibrary.sqlitedb-wal");
        capture_afc_file(&mut afc, wal_remote, &second_wal, 256 * 1024 * 1024).await?;
        anyhow::ensure!(files_equal(&wal_path, &second_wal)?, "iPhone 音樂資料庫 WAL 在擷取期間變動；請稍候再讀取");
        Some(wal_path.as_path())
    } else {
        anyhow::ensure!(!afc.list_dir("/iTunes_Control/iTunes").await?.iter().any(|name| name == "MediaLibrary.sqlitedb-wal"), "iPhone 音樂資料庫 WAL 在擷取期間出現；請稍候再讀取");
        None
    };
    read_captured_catalog(&database, wal, &scratch.0, Some(&mut afc), audio_backup_directory, selected_track).await
}

async fn read_captured_catalog(
    database: &Path,
    wal: Option<&Path>,
    scratch: &Path,
    mut afc: Option<&mut AfcClient>,
    audio_backup_directory: Option<&Path>,
    selected_track: Option<u64>,
) -> Result<(MusicCatalogResponse, Option<AudioExportSummary>)> {
    use music_protocol::catalogue::sqlite::{read_library_state, read_snapshot};
    let catalog = read_snapshot(database, wal, scratch).context("解析本機音樂資料庫快照")?;
    let library_state = read_library_state(database, wal, scratch)
        .context("讀取本機歌單唯讀索引")?;
    anyhow::ensure!(
        library_state.user_version == catalog.user_version(),
        "歌單索引與曲庫快照的資料庫版本不同"
    );
    let audio_summary = if let Some(output_directory) = audio_backup_directory {
        anyhow::ensure!(!output_directory.exists(), "備份目的資料夾已存在，為避免覆寫已停止：{}", output_directory.display());
        fs::create_dir(output_directory).context("建立新的音樂備份資料夾")?;
        Some(export_music_audio_files(afc.as_deref_mut().context("缺少音樂服務")?, &catalog, output_directory, selected_track).await?)
    } else {
        None
    };
    let tracks = catalog
        .tracks()
        .iter()
        .map(|track| CatalogTrack {
            internal_id: track.internal_id,
            sync_id: track.sync_id,
            title: track.metadata.title.clone(),
            artist: track.metadata.artist.clone(),
            album: track.metadata.album.clone(),
            genre: track.metadata.genre.clone(),
            composer: track.metadata.composer.clone(),
            album_artist: track.metadata.album_artist.clone(),
            year: track.metadata.year,
            track_number: track.metadata.track_number,
            track_count: track.metadata.track_count,
            disc_number: track.metadata.disc_number,
            disc_count: track.metadata.disc_count,
            is_compilation: track.metadata.is_compilation,
            file_size: track.metadata.file_size,
            is_local: track.afc_path.is_some(),
            play_count_user: track.playback.play_count_user,
            play_count_recent: track.playback.play_count_recent,
            skip_count_user: track.playback.skip_count_user,
            skip_count_recent: track.playback.skip_count_recent,
            has_been_played: track.playback.has_been_played,
            user_rating: track.playback.user_rating,
            user_rating_is_derived: track.playback.user_rating_is_derived,
            liked_state: track.playback.liked_state,
        })
        .collect::<Vec<_>>();
    let tracks_by_internal_id = catalog
        .tracks()
        .iter()
        .map(|track| (track.internal_id, track))
        .collect::<std::collections::BTreeMap<_, _>>();
    let playlists = library_state
        .containers
        .into_iter()
        .map(|container| CatalogPlaylist {
            id: format!("{:016x}", container.container_pid as u64),
            sync_id: format!("{:016x}", container.sync_id as u64),
            name: container.name,
            is_primary: library_state
                .db_info
                .is_some_and(|(_, primary)| primary == container.container_pid),
            is_hidden: container.is_hidden,
            is_smart: container.smart,
            distinguished_kind: container.distinguished_kind,
            members: container.member_item_ids.map(|member_ids| {
                member_ids
                    .into_iter()
                    .map(|item_pid| {
                        let track = tracks_by_internal_id.get(&item_pid);
                        CatalogPlaylistMember {
                            item_pid,
                            track_id: track.map(|track| format!("{:016x}", track.sync_id)),
                            title: track.map(|track| track.metadata.title.clone()),
                            artist: track.map(|track| track.metadata.artist.clone()),
                            album: track.map(|track| track.metadata.album.clone()),
                            play_count_user: track.map_or(0, |track| track.playback.play_count_user),
                            play_count_recent: track.map_or(0, |track| track.playback.play_count_recent),
                            skip_count_user: track.map_or(0, |track| track.playback.skip_count_user),
                            skip_count_recent: track.map_or(0, |track| track.playback.skip_count_recent),
                            has_been_played: track.is_some_and(|track| track.playback.has_been_played),
                            user_rating: track.map_or(0, |track| track.playback.user_rating),
                            user_rating_is_derived: track.is_some_and(|track| track.playback.user_rating_is_derived),
                            liked_state: track.map_or(0, |track| track.playback.liked_state),
                        }
                    })
                    .collect()
            }),
        })
        .collect::<Vec<_>>();
    let response = MusicCatalogResponse {
        ok: true,
        user_version: catalog.user_version(),
        user_version_tested: catalog.user_version_tested(),
        full_model_shape: catalog.full_model_shape(),
        track_count: tracks.len(),
        tracks,
        playlists,
        error: None,
    };
    if audio_summary.is_some() && selected_track.is_none() {
        let backup_path = audio_backup_directory.expect("audio directory accompanies summary").join("Music-Catalog.json");
        let mut backup = std::fs::OpenOptions::new().write(true).create_new(true).open(&backup_path)?;
        let backup_data = MusicCatalogBackup {
            schema: "opendesk.music-catalog-backup.v2",
            exported_at_unix_seconds: SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs(),
            catalogue: MusicCatalogBackupInfo {
                user_version: response.user_version,
                user_version_tested: response.user_version_tested,
                full_model_shape: response.full_model_shape,
            },
            tracks: &response.tracks,
            playlists: &response.playlists,
        };
        backup.write_all(&serde_json::to_vec_pretty(&backup_data)?)?;
        backup.sync_all()?;
    }
    Ok((response, audio_summary))
}

async fn capture_afc_file(
    afc: &mut AfcClient,
    remote_path: &str,
    local_path: &Path,
    limit: usize,
) -> Result<()> {
    let info = afc.get_file_info(remote_path).await?;
    anyhow::ensure!(info.st_ifmt == "S_IFREG", "AFC 路徑不是一般檔案");
    anyhow::ensure!(info.size > 0 && info.size <= limit, "音樂資料檔大小超出安全範圍");
    let mut remote = afc.open(remote_path, AfcFopenMode::RdOnly).await?;
    let mut local = File::create(local_path)?;
    let mut remaining = info.size;
    while remaining > 0 {
        let bytes = remote.read_n(remaining.min(64 * 1024)).await?;
        anyhow::ensure!(!bytes.is_empty(), "AFC 檔案在讀取期間縮短");
        anyhow::ensure!(bytes.len() <= remaining, "AFC 回傳超出預期的資料量");
        local.write_all(&bytes)?;
        remaining -= bytes.len();
    }
    remote.close().await?;
    let after = afc.get_file_info(remote_path).await?;
    anyhow::ensure!(after.size == info.size && after.modified == info.modified, "AFC 檔案在讀取期間變更");
    local.sync_all()?;
    Ok(())
}

struct AudioExportSummary {
    exported_tracks: usize,
    skipped_tracks: usize,
    bytes_written: u64,
}

async fn export_music_audio_files(
    afc: &mut AfcClient,
    catalog: &music_protocol::catalogue::sqlite::Catalog,
    output_directory: &Path,
    selected_track: Option<u64>,
) -> Result<AudioExportSummary> {
    let audio_directory = output_directory.join("Audio");
    fs::create_dir(&audio_directory).context("建立音訊備份資料夾")?;
    let manifest_path = output_directory.join("Audio-Manifest.jsonl");
    let manifest_file = std::fs::OpenOptions::new().write(true).create_new(true).open(&manifest_path)?;
    let mut manifest = BufWriter::new(manifest_file);
    let selected = catalog.tracks().iter().filter(|track| selected_track.is_none_or(|id| track.sync_id as u64 == id)).collect::<Vec<_>>();
    anyhow::ensure!(selected_track.is_none() || selected.len() == 1, "找不到要預覽的歌曲");
    let local_total = selected.iter().filter(|track| track.afc_path.is_some()).count();
    writeln!(manifest, "{}", serde_json::json!({
        "type": "manifest",
        "schema": "opendesk.music-audio-manifest.v1",
        "totalTracks": local_total
    }))?;
    manifest.flush()?;
    let mut summary = AudioExportSummary {
        exported_tracks: 0,
        skipped_tracks: 0,
        bytes_written: 0,
    };

    for track in selected {
        let Some(remote_path) = track.afc_path.as_deref() else {
            summary.skipped_tracks += 1;
            continue;
        };
        anyhow::ensure!(
            remote_path.starts_with("/iTunes_Control/Music/")
                && !remote_path.contains('\\')
                && remote_path.split('/').skip(1).all(|part| !part.is_empty() && part != ".." && part != "."),
            "拒絕非預期的音樂檔案路徑"
        );
        let extension = Path::new(remote_path)
            .extension()
            .and_then(|value| value.to_str())
            .filter(|value| !value.is_empty() && value.len() <= 10 && value.bytes().all(|byte| byte.is_ascii_alphanumeric()))
            .map(|value| format!(".{}", value.to_ascii_lowercase()))
            .unwrap_or_default();
        let file_name = format!("{:016x}{extension}", track.sync_id as u64);
        let destination = audio_directory.join(file_name);
        anyhow::ensure!(!destination.exists(), "曲目識別碼重複，為避免覆寫音訊備份已停止");
        let temporary = destination.with_extension("partial");
        let relative_path = format!("Audio/{}", destination.file_name().and_then(|name| name.to_str()).unwrap_or_default());
        let expected_size = usize::try_from(track.metadata.file_size).context("歌曲檔案大小超出此系統可處理範圍")?;
        let info = afc.get_file_info(remote_path).await.context("無法讀取歌曲音訊資訊")?;
        anyhow::ensure!(info.st_ifmt == "S_IFREG", "歌曲音訊不是一般檔案");
        anyhow::ensure!(info.size > 0 && info.size == expected_size, "歌曲音訊大小與曲庫索引不符，為避免產生不完整備份已停止");
        writeln!(manifest, "{}", serde_json::json!({
            "type": "planned",
            "id": format!("{:016x}", track.sync_id as u64),
            "title": &track.metadata.title,
            "artist": &track.metadata.artist,
            "album": &track.metadata.album,
            "path": &relative_path,
            "bytes": info.size
        }))?;
        manifest.flush()?;
        let file_hash = match copy_afc_audio_file(afc, remote_path, &temporary, info.size).await {
            Ok(hash) => hash,
            Err(error) => {
                let _ = fs::remove_file(&temporary);
                return Err(error).with_context(|| format!("匯出歌曲 {} 失敗", track.metadata.title));
            }
        };
        let after = afc.get_file_info(remote_path).await?;
        if after.size != info.size || after.modified != info.modified {
            let _ = fs::remove_file(&temporary);
            anyhow::bail!("iPhone 音訊在備份期間變動，請重新備份");
        }
        fs::rename(&temporary, &destination).context("完成本機音訊檔案")?;
        summary.exported_tracks += 1;
        summary.bytes_written = summary.bytes_written.saturating_add(info.size as u64);
        writeln!(manifest, "{}", serde_json::json!({
            "type": "complete",
            "id": format!("{:016x}", track.sync_id as u64),
            "path": &relative_path,
            "bytes": info.size,
            "sha256": file_hash
        }))?;
        manifest.flush()?;
        println!("{}", serde_json::to_string(&MusicAudioExportProgress {
            message_type: "progress",
            title: track.metadata.title.clone(),
            completed: summary.exported_tracks,
            total: local_total,
        })?);
        std::io::stdout().flush()?;
    }
    writeln!(manifest, "{}", serde_json::json!({
        "type": "finished",
        "exportedTracks": summary.exported_tracks,
        "skippedTracks": summary.skipped_tracks,
        "bytesWritten": summary.bytes_written
    }))?;
    manifest.flush()?;
    manifest.get_ref().sync_all()?;
    Ok(summary)
}

async fn copy_afc_audio_file(
    afc: &mut AfcClient,
    remote_path: &str,
    local_path: &Path,
    file_size: usize,
) -> Result<String> {
    let mut remote = afc.open(remote_path, AfcFopenMode::RdOnly).await?;
    let mut local = std::fs::OpenOptions::new().write(true).create_new(true).open(local_path)?;
    let mut remote_hash = Sha256::new();
    let mut remaining = file_size;
    while remaining > 0 {
        let bytes = remote.read_n(remaining.min(1024 * 1024)).await?;
        anyhow::ensure!(!bytes.is_empty(), "歌曲音訊在讀取期間縮短");
        anyhow::ensure!(bytes.len() <= remaining, "AFC 回傳超出歌曲音訊大小");
        remote_hash.update(&bytes);
        local.write_all(&bytes)?;
        remaining -= bytes.len();
    }
    remote.close().await?;
    local.sync_all()?;
    let remote_digest = digest_hex(&remote_hash.finalize());
    anyhow::ensure!(hash_local_file(local_path)? == remote_digest, "本機音訊副本 SHA-256 核對失敗");
    Ok(remote_digest)
}

fn hash_local_file(path: &Path) -> Result<String> {
    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buffer = [0u8; 1024 * 1024];
    loop {
        let count = file.read(&mut buffer)?;
        if count == 0 {
            break;
        }
        hasher.update(&buffer[..count]);
    }
    Ok(digest_hex(&hasher.finalize()))
}

fn digest_hex(digest: &[u8]) -> String {
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn files_equal(left: &Path, right: &Path) -> Result<bool> {
    let mut left = File::open(left)?;
    let mut right = File::open(right)?;
    let mut left_buffer = [0u8; 64 * 1024];
    let mut right_buffer = [0u8; 64 * 1024];
    loop {
        let left_count = left.read(&mut left_buffer)?;
        let right_count = right.read(&mut right_buffer)?;
        if left_count != right_count || left_buffer[..left_count] != right_buffer[..right_count] {
            return Ok(false);
        }
        if left_count == 0 {
            return Ok(true);
        }
    }
}

struct CaptureDirectory(PathBuf);

impl CaptureDirectory {
    fn create() -> Result<Self> {
        let nonce = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
        let path = env::temp_dir().join(format!("opendesk-music-catalog-{}-{nonce}", std::process::id()));
        fs::create_dir(&path).context("建立本機音樂目錄快照暫存區")?;
        Ok(Self(path))
    }
}

impl Drop for CaptureDirectory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

async fn run(inspect_udid: Option<&str>) -> Result<DeviceResponse> {
    let devices = list_usb_devices().await?;
    let device_info = match inspect_udid {
        Some(udid) => {
            let device = devices
                .iter()
                .find(|device| device.udid == udid)
                .with_context(|| format!("指定裝置未以 USB 連線：{udid}"))?;
            Some(read_device_info(device).await?)
        }
        None => None,
    };

    Ok(DeviceResponse {
        ok: true,
        devices: devices
            .iter()
            .map(|device| DeviceRecord {
                udid: device.udid.clone(),
                transport: "USB",
            })
            .collect(),
        device_info,
        error: None,
    })
}

async fn list_usb_devices() -> Result<Vec<UsbmuxdDevice>> {
    // On Windows, idevice defaults to Apple's usbmuxd TCP endpoint on localhost:27015.
    let mut mux = UsbmuxdAddr::default()
        .connect(0)
        .await
        .context("無法連接 Apple Mobile Device/usbmuxd 服務")?;
    Ok(mux
        .get_devices()
        .await
        .context("無法取得 USB 裝置清單")?
        .into_iter()
        .filter(|device| device.connection_type == Connection::Usb)
        .collect())
}

pub(crate) async fn music_provider(udid: &str, label: &str) -> Result<Box<dyn IdeviceProvider>> {
    if let Some(address) = env::var_os("OPENPHONEDESK_WIFI_ADDRESS") {
        let address = address
            .to_string_lossy()
            .parse::<std::net::IpAddr>()
            .context("主程式提供的 Wi-Fi 位址格式錯誤")?;
        let mut mux = UsbmuxdAddr::default()
            .connect(0)
            .await
            .context("無法連接 Apple Mobile Device/usbmuxd 服務以讀取配對記錄")?;
        let pairing_file: PairingFile = mux
            .get_pair_record(udid)
            .await
            .context("找不到此 iPhone 的配對記錄；請先以 USB 配對並信任這台電腦")?;
        anyhow::ensure!(
            pairing_file.udid.as_deref().is_none_or(|paired| paired == udid),
            "配對記錄的裝置識別碼不符"
        );
        return Ok(Box::new(wifi_provider::WifiProvider::new(address, pairing_file, label)));
    }

    let device = list_usb_devices()
        .await?
        .into_iter()
        .find(|device| device.udid == udid)
        .with_context(|| format!("指定裝置未以 USB 連線：{udid}"))?;
    Ok(Box::new(UsbmuxdProvider {
        addr: UsbmuxdAddr::default(),
        tag: 0,
        udid: device.udid,
        device_id: device.device_id,
        label: label.to_owned(),
    }))
}

async fn read_device_info(device: &UsbmuxdDevice) -> Result<DeviceInfo> {
    let provider = UsbmuxdProvider {
        addr: UsbmuxdAddr::default(),
        tag: 0,
        udid: device.udid.clone(),
        device_id: device.device_id,
        label: "OpenPhoneDesk read-only device info".to_owned(),
    };
    let pairing = provider
        .get_pairing_file()
        .await
        .context("找不到現有配對記錄；請先在 iPhone 解鎖並信任這部電腦")?;
    let mut lockdown = LockdownClient::connect(&provider).await?;
    lockdown.start_session(&pairing).await?;

    Ok(DeviceInfo {
        model: read_lockdown_string(&mut lockdown, "ProductType").await?,
        ios_version: read_lockdown_string(&mut lockdown, "ProductVersion").await?,
        build_version: read_lockdown_string(&mut lockdown, "BuildVersion").await?,
    })
}

async fn read_lockdown_string(lockdown: &mut LockdownClient, key: &str) -> Result<String> {
    lockdown
        .get_value(Some(key), None)
        .await?
        .as_string()
        .map(str::to_owned)
        .with_context(|| format!("iPhone 未提供唯讀欄位 {key}"))
}

fn print_response(response: DeviceResponse) {
    println!("{}", serde_json::to_string(&response).expect("JSON serialization"));
}
