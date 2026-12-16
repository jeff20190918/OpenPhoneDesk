//! Runs the production history verifier on Windows without Unix-only test fixtures.
#![allow(dead_code)]

use anyhow::{Context, Result, ensure};
use music_protocol::catalogue::sqlite::tables::{Budget, Cell, Row, Table};
use serde_json::{Value, json};
use std::collections::BTreeMap;

#[path = "../src/engine/recovery/retained/playback/history.rs"]
mod history;

fn table(columns: &[&str], rows: Vec<Row>) -> Table {
    Table {
        columns: columns.iter().map(|s| (*s).into()).collect(),
        definitions: Vec::new(),
        rows: rows.into_iter().map(|r| (r, 1)).collect(),
    }
}

fn container(name: &str) -> Table {
    use Cell::{Integer as I, Text as T};
    table(
        &[
            "container_pid",
            "distinguished_kind",
            "name",
            "is_hidden",
            "is_editable",
            "is_owner",
            "contained_media_type",
            "is_src_remote",
            "sync_id",
            "date_modified",
        ],
        vec![vec![
            I(9),
            I(10000),
            T(name.into()),
            I(1),
            I(0),
            I(1),
            I(8),
            I(0),
            I(0),
            I(1),
        ]],
    )
}

#[test]
fn localized_history_is_accepted_but_changes_are_rejected() {
    let before = container("播放紀錄");
    let after = container("播放紀錄");
    let entries = table(&["container_item_pid", "container_pid", "position"], vec![]);
    let items = BTreeMap::new();
    assert!(
        history::check_history(&before, &after, &entries, &entries, &items, &Budget::new()).is_ok()
    );
    let renamed = container("其他名稱");
    assert!(
        history::check_history(
            &before,
            &renamed,
            &entries,
            &entries,
            &items,
            &Budget::new()
        )
        .is_err()
    );
    let mut invalid = container("播放紀錄");
    let (mut row, count) = invalid.rows.pop_first().unwrap();
    row[3] = Cell::Integer(0);
    invalid.rows.insert(row, count);
    assert!(
        history::check_history(
            &invalid,
            &invalid,
            &entries,
            &entries,
            &items,
            &Budget::new()
        )
        .is_err()
    );
}

// Optional read-only replay of a locally retained pair of SQL captures.
// Set OPENDESK_HISTORY_CAPTURE to the observe directory containing sql-before and sql-after.
#[test]
#[ignore = "requires local retained SQL captures"]
fn replay_local_capture() {
    use music_protocol::catalogue::sqlite::tables::{Capture, materialize};
    use sha2::{Digest, Sha256};
    use std::path::PathBuf;
    let root = PathBuf::from(std::env::var_os("OPENDESK_HISTORY_CAPTURE").unwrap());
    let output =
        std::env::temp_dir().join(format!("opendesk-history-replay-{}", std::process::id()));
    std::fs::create_dir(&output).unwrap();
    let snapshot = |name: &str| {
        let db = root.join(name).join("database.sqlite");
        let hash = Sha256::digest(std::fs::read(&db).unwrap()).into();
        let wal_path = root.join(name).join("database.sqlite-wal");
        let wal = wal_path.is_file().then(|| {
            (
                wal_path.as_path(),
                Sha256::digest(std::fs::read(&wal_path).unwrap()).into(),
            )
        });
        materialize(
            Capture {
                database: &db,
                database_sha256: hash,
                wal,
            },
            &output.join(name),
            &mut Budget::new(),
        )
        .unwrap()
    };
    let a = snapshot("sql-before");
    let b = snapshot("sql-after");
    let items = history::keyed(&a.tables["item"], "item_pid").unwrap();
    history::check_history(
        &a.tables["container"],
        &b.tables["container"],
        &a.tables["container_item"],
        &b.tables["container_item"],
        &items,
        &Budget::new(),
    )
    .unwrap();
    std::fs::remove_dir_all(output).unwrap();
}

#[cfg(feature = "offline-acceptance")]
#[test]
#[ignore = "requires local retained SQL captures and edit.plist"]
fn replay_metadata_capture() {
    use music_protocol::catalogue::sqlite::tables::{Capture, materialize};
    use sha2::{Digest, Sha256};
    use std::path::PathBuf;
    let root = PathBuf::from(std::env::var_os("OPENDESK_HISTORY_CAPTURE").unwrap());
    let operation =
        std::fs::read(root.parent().unwrap().parent().unwrap().join("edit.plist")).unwrap();
    let revision = plist::Value::from_reader(std::io::Cursor::new(&operation))
        .unwrap()
        .as_dictionary()
        .unwrap()["revision"]
        .as_unsigned_integer()
        .unwrap() as u32;
    let output =
        std::env::temp_dir().join(format!("opendesk-metadata-replay-{}", std::process::id()));
    std::fs::create_dir(&output).unwrap();
    let snapshot = |name: &str| {
        let db = root.join(name).join("database.sqlite");
        let hash = Sha256::digest(std::fs::read(&db).unwrap()).into();
        let wal_path = root.join(name).join("database.sqlite-wal");
        let wal = wal_path.is_file().then(|| {
            (
                wal_path.as_path(),
                Sha256::digest(std::fs::read(&wal_path).unwrap()).into(),
            )
        });
        materialize(
            Capture {
                database: &db,
                database_sha256: hash,
                wal,
            },
            &output.join(name),
            &mut Budget::new(),
        )
        .unwrap()
    };
    let a = snapshot("sql-before");
    let b = snapshot("sql-after");
    rustunes::engine::verify_retained_metadata(&a.tables, &b.tables, &operation, revision - 1)
        .unwrap();
    std::fs::remove_dir_all(output).unwrap();
}
