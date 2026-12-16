use music_protocol::catalogue::sqlite::read_snapshot;
use rusqlite::{Connection, OpenFlags};
use std::path::Path;
fn main() {
    let args: Vec<String> = std::env::args().collect();
    let db = Path::new(&args[1]);
    let direct = Connection::open_with_flags(
        db,
        OpenFlags::SQLITE_OPEN_READ_ONLY
            | OpenFlags::SQLITE_OPEN_NO_MUTEX
            | OpenFlags::SQLITE_OPEN_NOFOLLOW,
    )
    .and_then(|c| c.query_row("pragma user_version", [], |r| r.get::<_, i64>(0)));
    eprintln!(
        "direct={direct:?} canonical={:?}",
        std::fs::canonicalize(db)
    );
    let result = read_snapshot(db, Some(Path::new(&args[2])), Path::new(&args[3]));
    match result {
        Ok(catalog) => println!(
            "{{\"ok\":true,\"user_version\":{},\"version_tested\":{},\"built_new\":{},\"full_model_shape\":{},\"track_count\":{}}}",
            catalog.user_version(),
            catalog.user_version_tested(),
            catalog.item_state_built_new(),
            catalog.full_model_shape(),
            catalog.tracks().len()
        ),
        Err(error) => {
            eprintln!("{{\"ok\":false,\"error\":{:?}}}", format!("{error:#}"));
            std::process::exit(2);
        }
    }
}
