//! Encoding consumes the actual parser's public catalogue value.
use music_protocol::catalogue::removal::Tables;
use music_protocol::catalogue::sqlite::tables::{self, Budget, Capture, Cell, Table};
use music_protocol::catalogue::{self, mutation, removal};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, fs};
#[path = "../src/test_support/catalogue.rs"]
pub mod catalogue_fixture;

#[test]
fn parsed_catalogue_mutation_keeps_its_saved_anchor() {
    let catalog = catalogue_fixture::collection_catalog(13);
    let target = catalog.tracks()[0].sync_id;
    let encoded = mutation::delete(&catalog, target, std::time::UNIX_EPOCH).unwrap();
    let value = plist::Value::from_reader(std::io::Cursor::new(&encoded)).unwrap();
    assert_eq!(
        value.as_dictionary().unwrap()["revision"].as_unsigned_integer(),
        Some(14)
    );
    assert_eq!(catalog.persisted_media_anchor(), 13);
    assert_eq!(
        encoded,
        mutation::delete(&catalog, target, std::time::UNIX_EPOCH).unwrap()
    );
    assert!(mutation::delete(&catalog, 0, std::time::UNIX_EPOCH).is_err());
}

#[test]
fn parsed_catalogue_deletion_accepts_observed_iany_music_folder() {
    let catalog = catalogue_fixture::modified_collection_catalog(
        13,
        "UPDATE base_location SET path='iTunes_Control/Music/Iany'",
    );
    let target = catalog.tracks()[0].sync_id;

    let encoded = mutation::delete(&catalog, target, std::time::UNIX_EPOCH).unwrap();
    let value = plist::Value::from_reader(std::io::Cursor::new(&encoded)).unwrap();
    let operations = value.as_dictionary().unwrap()["operations"]
        .as_array()
        .unwrap();
    assert_eq!(
        operations[1].as_dictionary().unwrap()["operation"].as_string(),
        Some("delete_track")
    );

    let updated = music_protocol::catalogue::metadata_edit::encode(
        &music_protocol::catalogue::metadata_edit::Envelope {
            database_pid: 1,
            primary_container_pid: 1,
            revision: 2,
            timestamp: std::time::UNIX_EPOCH,
        },
        &[music_protocol::catalogue::metadata_edit::TrackUpdate {
            sync_id: target,
            item: BTreeMap::from([("title".into(), "Updated Track".into())]),
        }],
    )
    .unwrap();
    let value = plist::Value::from_reader(std::io::Cursor::new(updated)).unwrap();
    let operations = value.as_dictionary().unwrap()["operations"]
        .as_array()
        .unwrap();
    assert_eq!(
        operations[1].as_dictionary().unwrap()["operation"].as_string(),
        Some("update_track")
    );

    let playlist = mutation::insert_playlist(
        &catalog,
        888,
        "Synthetic Playlist",
        &[target],
        std::time::UNIX_EPOCH,
    )
    .unwrap();
    let value = plist::Value::from_reader(std::io::Cursor::new(playlist)).unwrap();
    let operations = value.as_dictionary().unwrap()["operations"]
        .as_array()
        .unwrap();
    assert_eq!(
        operations[1].as_dictionary().unwrap()["operation"].as_string(),
        Some("insert_playlist")
    );
}

#[test]
fn library_state_reports_playlist_members_in_position_order() {
    let mut fixture = catalogue_fixture::Fixture::new(false);
    fixture
        .connection
        .execute_batch(
            "ALTER TABLE container ADD COLUMN name TEXT NOT NULL DEFAULT '';
             ALTER TABLE container ADD COLUMN is_hidden INTEGER NOT NULL DEFAULT 0;
             ALTER TABLE container ADD COLUMN distinguished_kind INTEGER NOT NULL DEFAULT 0;
             ALTER TABLE container ADD COLUMN smart_criteria BLOB;
             CREATE TABLE container_item(container_item_pid INTEGER PRIMARY KEY,container_pid INTEGER,item_pid INTEGER,position INTEGER);
             INSERT INTO container(container_pid,sync_id,name) VALUES(82,-12,'Ordered playlist');
             INSERT INTO container_item VALUES(502,82,1,1);
             INSERT INTO container_item VALUES(501,82,2,0);",
        )
        .unwrap();
    let connection = std::mem::replace(
        &mut fixture.connection,
        rusqlite::Connection::open_in_memory().unwrap(),
    );
    connection.close().unwrap();

    let state = music_protocol::catalogue::sqlite::read_library_state(
        &fixture.database,
        None,
        &fixture.directory.0,
    )
    .unwrap();
    let playlist = state
        .containers
        .iter()
        .find(|container| container.container_pid == 82)
        .unwrap();
    assert_eq!(playlist.member_item_ids.as_deref(), Some([2, 1].as_slice()));
}

#[test]
fn parsed_catalogue_playlist_insert_references_only_selected_tracks_in_order() {
    let catalog = catalogue_fixture::collection_catalog(13);
    let track_ids: Vec<_> = catalog
        .tracks()
        .iter()
        .take(2)
        .map(|track| track.sync_id)
        .collect();
    let playlist_id = 0xF123_4567_89AB_CDEF;
    let encoded = mutation::insert_playlist(
        &catalog,
        playlist_id,
        "旅行",
        &track_ids,
        std::time::UNIX_EPOCH,
    )
    .unwrap();
    let value = plist::Value::from_reader(std::io::Cursor::new(&encoded)).unwrap();
    let root = value.as_dictionary().unwrap();
    assert_eq!(root["revision"].as_unsigned_integer(), Some(14));
    let operations = root["operations"].as_array().unwrap();
    let playlist = operations[1].as_dictionary().unwrap();
    assert_eq!(playlist["operation"].as_string(), Some("insert_playlist"));
    assert_eq!(
        playlist["pid"].as_signed_integer(),
        Some(playlist_id as i64)
    );
    assert_eq!(
        playlist["item_to_container"]
            .as_array()
            .unwrap()
            .iter()
            .map(plist::Value::as_signed_integer)
            .collect::<Vec<_>>(),
        track_ids
            .iter()
            .map(|id| Some(*id as i64))
            .collect::<Vec<_>>()
    );
    assert_eq!(
        playlist["container"].as_dictionary().unwrap()["name"].as_string(),
        Some("旅行")
    );
    assert_eq!(catalog.persisted_media_anchor(), 13);
    assert!(
        mutation::insert_playlist(
            &catalog,
            playlist_id,
            "旅行",
            &[track_ids[0], track_ids[0]],
            std::time::UNIX_EPOCH,
        )
        .is_err()
    );
}

#[test]
fn unknown_media_library_version_is_not_write_qualified() {
    let fixture = catalogue_fixture::Fixture::new(false);
    fixture
        .connection
        .execute_batch("PRAGMA user_version=2420000")
        .unwrap();
    let catalog = fixture.read(false).unwrap();

    assert_eq!(catalog.user_version(), 2_420_000);
    assert!(catalog.full_model_shape());
    assert!(!catalog.user_version_tested());
}

#[test]
fn saved_ios_27_3_layout_reads_but_does_not_qualify_writes() {
    let mut fixture = catalogue_fixture::Fixture::new(false);
    let connection = std::mem::replace(
        &mut fixture.connection,
        rusqlite::Connection::open_in_memory().unwrap(),
    );
    connection.close().unwrap();
    fs::remove_file(&fixture.database).unwrap();

    let layout: Vec<(String, Vec<Vec<Value>>)> =
        serde_json::from_str(include_str!("fixtures/ios-27.3-beta-2420000-layout.json")).unwrap();
    let digest = tables::hex(&Sha256::digest(serde_json::to_vec(&layout).unwrap()));
    assert_eq!(digest, tables::IOS_27_3_BETA_2420000_LAYOUT_SHA256);
    let connection = rusqlite::Connection::open(&fixture.database).unwrap();
    connection
        .execute_batch(
            "PRAGMA user_version=2420000;
             CREATE TABLE sequence_seed(id INTEGER PRIMARY KEY AUTOINCREMENT);
             DROP TABLE sequence_seed;
             CREATE TABLE analyze_seed(value INTEGER);
             CREATE INDEX analyze_seed_index ON analyze_seed(value);
             ANALYZE;
             DROP INDEX analyze_seed_index;
             DROP TABLE analyze_seed;",
        )
        .unwrap();
    for (table, columns) in layout {
        if matches!(table.as_str(), "sqlite_sequence" | "sqlite_stat1") {
            continue;
        }

        let mut definitions = Vec::with_capacity(columns.len() + 1);
        let mut primary_key = BTreeMap::new();
        for column in columns {
            let name = column[1].as_str().unwrap();
            let kind = column[2].as_str().unwrap();
            let not_null = column[3].as_i64().unwrap() != 0;
            let default = column[4].as_str();
            let primary_order = column[5].as_i64().unwrap();
            let hidden = column[6].as_i64().unwrap();
            assert_eq!(hidden, 0, "unexpected hidden column {table}.{name}");

            let quote = |identifier: &str| format!("\"{}\"", identifier.replace('"', "\"\""));
            let mut definition = quote(name);
            if !kind.is_empty() {
                definition.push(' ');
                definition.push_str(kind);
            }
            if not_null {
                definition.push_str(" NOT NULL");
            }
            if let Some(default) = default {
                definition.push_str(" DEFAULT ");
                definition.push_str(default);
            }
            definitions.push(definition);
            if primary_order != 0 {
                primary_key.insert(primary_order, name.to_owned());
            }
        }

        if !primary_key.is_empty() {
            let quote = |identifier: &str| format!("\"{}\"", identifier.replace('"', "\"\""));
            definitions.push(format!(
                "PRIMARY KEY ({})",
                primary_key
                    .values()
                    .map(|name| quote(name))
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
        }
        let quote = |identifier: &str| format!("\"{}\"", identifier.replace('"', "\"\""));
        connection
            .execute_batch(&format!(
                "CREATE TABLE {} ({})",
                quote(&table),
                definitions.join(", ")
            ))
            .unwrap_or_else(|error| panic!("create target schema table {table}: {error}"));
    }
    connection
        .execute_batch(
            "INSERT INTO container(container_pid,name) VALUES (1,'Library');
             INSERT INTO db_info(db_pid,primary_container_pid) VALUES (1,1);
             INSERT INTO _MLDatabaseProperties(key,value)
                 VALUES ('MLSyncClientSyncAnchor','1');
             INSERT INTO base_location(base_location_id,path)
                 VALUES (51,'iTunes_Control/Music/Iany');
             INSERT INTO album_artist(album_artist_pid,album_artist,sync_id)
                 VALUES (21,'Synthetic Artist',101);
             INSERT INTO album(album_pid,album,album_artist_pid,sync_id)
                 VALUES (31,'Synthetic Album',21,201);
             INSERT INTO item_artist(item_artist_pid,item_artist,sync_id)
                 VALUES (41,'Synthetic Artist',301);
             INSERT INTO item(item_pid,media_type,item_artist_pid,album_pid,
                 album_artist_pid,composer_pid,genre_id,base_location_id,
                 disc_number,track_number,is_compilation)
                 VALUES (71,8,41,31,21,0,0,51,1,1,0);
             INSERT INTO item_extra(item_pid,title,sort_title,location,total_time_ms,
                 file_size,track_count,disc_count,year)
                 VALUES (71,'Synthetic Track','Synthetic Track','TEST.m4a',1000,100,1,1,2026);
             INSERT INTO item_store(item_pid,sync_id) VALUES (71,777);
             INSERT INTO item_state(item_pid,persistent_id,is_placeholder,
                 is_library_added,has_non_purgeable_asset,is_supported_type,
                 media_type,title,location)
                 VALUES (71,71,0,1,1,1,8,'Synthetic Track','TEST.m4a');
             INSERT INTO item_stats(item_pid) VALUES (71);",
        )
        .unwrap();
    drop(connection);

    let database_sha256 = Sha256::digest(fs::read(&fixture.database).unwrap()).into();
    let audit_directory = fixture.directory.0.join("layout-audit");
    let snapshot = tables::materialize(
        Capture {
            database: &fixture.database,
            database_sha256,
            wal: None,
        },
        &audit_directory,
        &mut Budget::new(),
    )
    .unwrap();
    assert_eq!(snapshot.version, 2_420_000);
    assert!(!snapshot.layout_qualified().unwrap());
    drop(snapshot);
    fs::remove_dir_all(audit_directory).unwrap();

    let catalog =
        catalogue::sqlite::read_snapshot(&fixture.database, None, &fixture.directory.0).unwrap();
    assert_eq!(catalog.user_version(), 2_420_000);
    assert!(catalog.full_model_shape());
    assert!(!catalog.user_version_tested());
    assert_eq!(catalog.tracks().len(), 1);
    assert_eq!(
        catalog.tracks()[0].afc_path.as_deref(),
        Some("iTunes_Control/Music/Iany/TEST.m4a")
    );
    let encoded = mutation::delete(&catalog, 777, std::time::UNIX_EPOCH).unwrap();
    let value = plist::Value::from_reader(std::io::Cursor::new(encoded)).unwrap();
    let operations = value.as_dictionary().unwrap()["operations"]
        .as_array()
        .unwrap();
    assert_eq!(
        operations[1].as_dictionary().unwrap()["operation"].as_string(),
        Some("delete_track")
    );

    let updated = music_protocol::catalogue::metadata_edit::encode(
        &music_protocol::catalogue::metadata_edit::Envelope {
            database_pid: 1,
            primary_container_pid: 1,
            revision: 2,
            timestamp: std::time::UNIX_EPOCH,
        },
        &[music_protocol::catalogue::metadata_edit::TrackUpdate {
            sync_id: 777,
            item: BTreeMap::from([("title".into(), "Updated Track".into())]),
        }],
    )
    .unwrap();
    let value = plist::Value::from_reader(std::io::Cursor::new(updated)).unwrap();
    let operations = value.as_dictionary().unwrap()["operations"]
        .as_array()
        .unwrap();
    assert_eq!(
        operations[1].as_dictionary().unwrap()["operation"].as_string(),
        Some("update_track")
    );

    let playlist = mutation::insert_playlist(
        &catalog,
        888,
        "Synthetic Playlist",
        &[777],
        std::time::UNIX_EPOCH,
    )
    .unwrap();
    let value = plist::Value::from_reader(std::io::Cursor::new(playlist)).unwrap();
    let operations = value.as_dictionary().unwrap()["operations"]
        .as_array()
        .unwrap();
    assert_eq!(
        operations[1].as_dictionary().unwrap()["operation"].as_string(),
        Some("insert_playlist")
    );
}

#[test]
fn windows_snapshot_reads_preserve_database_and_wal_sources() {
    let mut fixture = catalogue_fixture::Fixture::new(false);
    let connection = std::mem::replace(
        &mut fixture.connection,
        rusqlite::Connection::open_in_memory().unwrap(),
    );
    connection.close().unwrap();

    let writer = rusqlite::Connection::open(&fixture.database).unwrap();
    assert_eq!(
        writer
            .query_row("PRAGMA journal_mode=WAL", [], |row| row.get::<_, String>(0))
            .unwrap()
            .to_ascii_lowercase(),
        "wal"
    );
    writer
        .execute(
            "UPDATE _MLDatabaseProperties SET value='14' WHERE key='MLSyncClientSyncAnchor'",
            [],
        )
        .unwrap();
    let wal = fixture.database.with_file_name("fixture.db-wal");
    assert!(wal.is_file());
    let database_sha256: [u8; 32] = Sha256::digest(fs::read(&fixture.database).unwrap()).into();
    let wal_sha256: [u8; 32] = Sha256::digest(fs::read(&wal).unwrap()).into();

    let audit_directory = fixture.directory.0.join("wal-audit");
    let snapshot = tables::materialize(
        Capture {
            database: &fixture.database,
            database_sha256,
            wal: Some((&wal, wal_sha256)),
        },
        &audit_directory,
        &mut Budget::new(),
    )
    .unwrap();
    drop(snapshot);
    fs::remove_dir_all(audit_directory).unwrap();
    assert_eq!(
        Sha256::digest(fs::read(&fixture.database).unwrap()).as_slice(),
        database_sha256
    );
    assert!(wal.is_file());
    assert_eq!(
        Sha256::digest(fs::read(&wal).unwrap()).as_slice(),
        wal_sha256
    );

    let catalog =
        catalogue::sqlite::read_snapshot(&fixture.database, Some(&wal), &fixture.directory.0)
            .unwrap();
    assert_eq!(catalog.persisted_media_anchor(), 14);
    assert_eq!(
        Sha256::digest(fs::read(&fixture.database).unwrap()).as_slice(),
        database_sha256
    );
    assert!(wal.is_file());
    assert_eq!(
        Sha256::digest(fs::read(&wal).unwrap()).as_slice(),
        wal_sha256
    );
    drop(writer);
}

#[test]
fn populated_playlist_deletion_qualifies_only_a_complete_song_membership() {
    let table = |columns: &[&str], rows: Vec<Vec<Cell>>| Table {
        columns: columns.iter().map(|column| (*column).into()).collect(),
        definitions: Vec::new(),
        rows: rows.into_iter().map(|row| (row, 1)).collect(),
    };
    let mut tables = Tables::new();
    tables.insert(
        "db_info".into(),
        table(&["primary_container_pid"], vec![vec![Cell::Integer(-3)]]),
    );
    tables.insert(
        "container".into(),
        table(
            &[
                "container_pid",
                "sync_id",
                "is_src_remote",
                "smart_criteria",
                "cloud_global_id",
                "distinguished_kind",
                "container_type",
                "is_hidden",
                "parent_pid",
                "smart_is_folder",
                "smart_is_dynamic",
                "smart_is_filtered",
                "smart_is_genius",
                "is_external_vendor_playlist",
                "is_collaborative",
                "cloud_is_subscribed",
                "store_cloud_id",
                "contained_media_type",
                "name",
            ],
            vec![vec![
                Cell::Integer(88),
                Cell::Integer(88),
                Cell::Integer(1),
                Cell::Null,
                Cell::Text(String::new()),
                Cell::Integer(0),
                Cell::Integer(0),
                Cell::Integer(0),
                Cell::Integer(0),
                Cell::Integer(0),
                Cell::Integer(0),
                Cell::Integer(0),
                Cell::Integer(0),
                Cell::Integer(0),
                Cell::Integer(0),
                Cell::Integer(0),
                Cell::Integer(0),
                Cell::Integer(8),
                Cell::Text("Road Mix".into()),
            ]],
        ),
    );
    tables.insert(
        "container_item".into(),
        table(
            &[
                "container_item_pid",
                "container_pid",
                "item_pid",
                "position",
                "uuid",
                "position_uuid",
                "occurrence_id",
            ],
            vec![vec![
                Cell::Integer(601),
                Cell::Integer(88),
                Cell::Integer(2),
                Cell::Integer(0),
                Cell::Text(String::new()),
                Cell::Text(String::new()),
                Cell::Text("2_0".into()),
            ]],
        ),
    );
    tables.insert(
        "container_item_media_type".into(),
        table(
            &["container_pid", "media_type", "count"],
            vec![vec![Cell::Integer(88), Cell::Integer(8), Cell::Integer(1)]],
        ),
    );
    tables.insert(
        "container_seed".into(),
        table(
            &["container_pid", "item_pid", "seed_order"],
            vec![vec![Cell::Integer(88), Cell::Integer(0), Cell::Integer(0)]],
        ),
    );
    tables.insert(
        "entity_revision".into(),
        table(
            &[
                "revision",
                "entity_pid",
                "deleted",
                "class",
                "revision_type",
            ],
            vec![vec![
                Cell::Integer(8),
                Cell::Integer(88),
                Cell::Integer(0),
                Cell::Integer(1),
                Cell::Integer(0),
            ]],
        ),
    );
    tables.insert(
        "_MLDatabaseProperties".into(),
        table(
            &["key", "value"],
            [
                ("MLSyncClientSyncAnchor", "10"),
                ("MLSyncClientLastSyncedRevision", "8"),
                ("MLSyncClientGenerationID", "6"),
                ("MLArtistHeroImageImportDatabaseRevision", "8"),
            ]
            .into_iter()
            .map(|(key, value)| vec![Cell::Text(key.into()), Cell::Text(value.into())])
            .collect(),
        ),
    );

    removal::qualify_deletion(&tables, &[88]).unwrap();

    let mut mismatched_count = tables.clone();
    mismatched_count
        .get_mut("container_item_media_type")
        .unwrap()
        .rows = BTreeMap::from([(
        vec![Cell::Integer(88), Cell::Integer(8), Cell::Integer(2)],
        1,
    )]);
    assert!(removal::qualify_deletion(&mismatched_count, &[88]).is_err());
}

#[test]
fn playlist_creation_readback_accepts_only_the_complete_ordered_container_delta() {
    let table = |columns: &[&str], rows: Vec<Vec<Cell>>| Table {
        columns: columns.iter().map(|column| (*column).into()).collect(),
        definitions: Vec::new(),
        rows: rows.into_iter().map(|row| (row, 1)).collect(),
    };
    let ordinary_columns = [
        "container_pid",
        "sync_id",
        "is_src_remote",
        "smart_criteria",
        "cloud_global_id",
        "distinguished_kind",
        "container_type",
        "is_hidden",
        "parent_pid",
        "smart_is_folder",
        "smart_is_dynamic",
        "smart_is_filtered",
        "smart_is_genius",
        "is_external_vendor_playlist",
        "is_collaborative",
        "cloud_is_subscribed",
        "store_cloud_id",
        "contained_media_type",
        "keep_local_status",
        "name",
        "date_created",
        "date_modified",
        "filepath",
    ];
    let empty = |columns: &[&str]| table(columns, Vec::new());
    let mut before = Tables::new();
    before.insert(
        "db_info".into(),
        table(&["primary_container_pid"], vec![vec![Cell::Integer(-3)]]),
    );
    before.insert("container".into(), empty(&ordinary_columns));
    before.insert(
        "container_seed".into(),
        empty(&["container_pid", "item_pid", "seed_order"]),
    );
    before.insert(
        "container_item".into(),
        empty(&[
            "container_item_pid",
            "container_pid",
            "item_pid",
            "position",
            "uuid",
            "position_uuid",
            "occurrence_id",
        ]),
    );
    before.insert(
        "container_item_media_type".into(),
        empty(&["container_pid", "media_type", "count"]),
    );
    before.insert(
        "entity_revision".into(),
        empty(&[
            "revision",
            "entity_pid",
            "deleted",
            "class",
            "revision_type",
        ]),
    );
    before.insert(
        "item_stats".into(),
        empty(&["item_pid", "play_count_recent", "skip_count_recent"]),
    );
    before.insert(
        "_MLDatabaseProperties".into(),
        table(
            &["key", "value"],
            [
                ("MLSyncClientSyncAnchor", "12"),
                ("MLSyncClientLastSyncedRevision", "7"),
                ("MLSyncClientGenerationID", "-5"),
                ("MLArtistHeroImageImportDatabaseRevision", "7"),
            ]
            .into_iter()
            .map(|(key, value)| vec![Cell::Text(key.into()), Cell::Text(value.into())])
            .collect(),
        ),
    );

    let mut after = before.clone();
    after.get_mut("container").unwrap().rows.insert(
        vec![
            Cell::Integer(88),
            Cell::Integer(88),
            Cell::Integer(1),
            Cell::Null,
            Cell::Text(String::new()),
            Cell::Integer(0),
            Cell::Integer(0),
            Cell::Integer(0),
            Cell::Integer(0),
            Cell::Integer(0),
            Cell::Integer(0),
            Cell::Integer(0),
            Cell::Integer(0),
            Cell::Integer(0),
            Cell::Integer(0),
            Cell::Integer(0),
            Cell::Integer(0),
            Cell::Integer(8),
            Cell::Integer(0),
            Cell::Text("旅行".into()),
            Cell::Integer(1_700_000_000),
            Cell::Integer(1_700_000_000),
            Cell::Text("iTunes_Control/iTunes/OnTheGoPlaylist_88.plist".into()),
        ],
        1,
    );
    after.get_mut("container_seed").unwrap().rows.insert(
        vec![Cell::Integer(88), Cell::Integer(0), Cell::Integer(0)],
        1,
    );
    after.get_mut("container_item").unwrap().rows.insert(
        vec![
            Cell::Integer(501),
            Cell::Integer(88),
            Cell::Integer(2),
            Cell::Integer(0),
            Cell::Text(String::new()),
            Cell::Text(String::new()),
            Cell::Text("2_0".into()),
        ],
        1,
    );
    after
        .get_mut("container_item_media_type")
        .unwrap()
        .rows
        .insert(
            vec![Cell::Integer(88), Cell::Integer(8), Cell::Integer(1)],
            1,
        );
    after.get_mut("entity_revision").unwrap().rows.extend([
        (
            vec![
                Cell::Integer(8),
                Cell::Integer(88),
                Cell::Integer(0),
                Cell::Integer(1),
                Cell::Integer(0),
            ],
            1,
        ),
        (
            vec![
                Cell::Integer(9),
                Cell::Integer(88),
                Cell::Integer(0),
                Cell::Integer(1),
                Cell::Integer(1),
            ],
            1,
        ),
    ]);
    let props = after.get_mut("_MLDatabaseProperties").unwrap();
    for (key, value) in [
        ("MLSyncClientSyncAnchor", "13"),
        ("MLSyncClientLastSyncedRevision", "9"),
        ("MLSyncClientGenerationID", "6"),
        ("MLArtistHeroImageImportDatabaseRevision", "9"),
    ] {
        let row = props
            .rows
            .keys()
            .find(|row| row[0] == Cell::Text(key.into()))
            .unwrap()
            .clone();
        props.rows.remove(&row);
        props
            .rows
            .insert(vec![Cell::Text(key.into()), Cell::Text(value.into())], 1);
    }

    let receipt = removal::verify_playlist_creation(&before, &after, 88, "旅行", &[2], 12).unwrap();
    assert_eq!(receipt.member_count(), 1);

    let mut reordered = after.clone();
    let row = reordered
        .get_mut("container_item")
        .unwrap()
        .rows
        .keys()
        .next()
        .unwrap()
        .clone();
    reordered
        .get_mut("container_item")
        .unwrap()
        .rows
        .remove(&row);
    assert!(removal::verify_playlist_creation(&before, &reordered, 88, "旅行", &[3], 12).is_err());
    assert!(removal::verify_playlist_creation(&before, &after, 88, "Elsewhere", &[2], 12).is_err());
}
