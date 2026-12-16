//! Windows creation-held custody for bounded SQL copies.
//!
//! Handles are kept open without delete sharing while names and file IDs are
//! rechecked. Only the SHM handle created by this module is marked for delete.
use super::{
    Budget, Capture, LoadedInput, OwnedCapture, Snapshot, SqlHashes, analyze_copies, load_input,
    recheck_accepted_source,
};
use crate::media::windows_file_identity::{
    Identity, mark_delete_by_handle, read as handle_identity, read_path_without_following,
};
use anyhow::{Context, Result, ensure};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeSet,
    fs::{self, File, OpenOptions},
    io::Write,
    os::windows::fs::{FileExt, OpenOptionsExt},
    path::{Component, Path, PathBuf},
};
use windows_sys::Win32::Storage::FileSystem::{
    DELETE, FILE_FLAG_OPEN_REPARSE_POINT, FILE_GENERIC_WRITE, FILE_SHARE_READ, FILE_SHARE_WRITE,
};

const DB: &str = "database.sqlite";
const WAL: &str = "database.sqlite-wal";
const SHM: &str = "database.sqlite-shm";

pub struct Materialized<'a> {
    snapshot: &'a Snapshot,
    output: &'a CreatedOutput,
    budget: &'a Budget,
}
impl Materialized<'_> {
    pub fn snapshot(&self) -> &Snapshot {
        self.snapshot
    }
    pub fn budget(&self) -> &Budget {
        self.budget
    }
    pub fn recheck(&self) -> Result<()> {
        final_check(self.snapshot, self.output, self.budget)
    }
    pub fn ensure_disjoint_output(&self, proposed: &Path) -> Result<()> {
        self.recheck()?;
        let protected = &self.output.root.path;
        let proposed = fs::canonicalize(proposed).unwrap_or_else(|_| proposed.to_path_buf());
        let a = proposed.to_string_lossy().to_lowercase();
        let b = protected.to_string_lossy().to_lowercase();
        ensure!(
            !a.starts_with(&b) && !b.starts_with(&a),
            "proposed path overlaps creation-held SQL output"
        );
        Ok(())
    }
}

pub fn with_materialized_controlled<R>(
    input: Capture<'_>,
    out: &Path,
    budget: &mut Budget,
    visitor: impl for<'a> FnOnce(Materialized<'a>) -> Result<R>,
) -> Result<R> {
    run(input, out, budget, |_| Ok(()), |_, _, _| Ok(()), visitor)
}

fn run<R>(
    input: Capture<'_>,
    out: &Path,
    budget: &mut Budget,
    created: impl FnOnce(&CreatedOutput) -> Result<()>,
    live: impl FnOnce(&rusqlite::Connection, &CreatedOutput, &Budget) -> Result<()>,
    visitor: impl for<'a> FnOnce(Materialized<'a>) -> Result<R>,
) -> Result<R> {
    let (snapshot, output) = acquire(input, out, budget, created, live)?;
    let result = visitor(Materialized {
        snapshot: &snapshot,
        output: &output,
        budget,
    });
    combine(result, final_check(&snapshot, &output, budget))
}

fn acquire(
    input: Capture<'_>,
    out: &Path,
    budget: &mut Budget,
    created: impl FnOnce(&CreatedOutput) -> Result<()>,
    live: impl FnOnce(&rusqlite::Connection, &CreatedOutput, &Budget) -> Result<()>,
) -> Result<(Snapshot, CreatedOutput)> {
    ensure!(
        budget.cancelled.is_some(),
        "controlled SQL requires shared cancellation"
    );
    budget.check()?;
    let LoadedInput {
        source,
        db,
        wal,
        hashes,
    } = load_input(input, budget)?;
    let creation = CreatedOutput::create(out, input, &db, wal.as_deref(), budget);
    drop(db);
    drop(wal);
    let mut output = match creation {
        Ok(value) => value,
        Err(error) => {
            let accepted = recheck_accepted_source(&source, &hashes, budget)
                .context("accepted SQL input final check");
            let control = budget.check().context("original SQL Budget final check");
            return combine(combine(Err(error), accepted), control);
        }
    };
    let analysis = (|| {
        created(&output)?;
        output.check_live(budget)?;
        super::super::validate_container_with_control(
            &out.join(DB),
            input.wal.map(|_| out.join(WAL)).as_deref(),
            budget.deadline,
            budget
                .cancelled
                .as_ref()
                .context("controlled SQL flag absent")?
                .clone(),
        )?;
        output.check_live(budget)?;
        analyze_copies(
            &out.join(DB),
            hashes.clone(),
            source.clone(),
            budget,
            true,
            Some(&output),
            |connection| live(connection, &output, budget),
        )
    })();
    let closed = output.finish_sql(budget);
    let result = (|| {
        let (snapshot, deadline) = combine(analysis, closed)?;
        final_accepted_check(&source, &hashes, &output, budget)?;
        budget.check_phase(deadline)?;
        Ok((snapshot, deadline))
    })();
    let final_result = final_accepted_check(&source, &hashes, &output, budget);
    let (snapshot, deadline) = combine(result, final_result)?;
    budget.check_phase(deadline)?;
    Ok((snapshot, output))
}

fn combine<T>(result: Result<T>, final_result: Result<()>) -> Result<T> {
    match (result, final_result) {
        (Ok(value), Ok(())) => Ok(value),
        (Err(error), Ok(())) => Err(error),
        (Ok(_), Err(error)) => Err(error),
        (Err(error), Err(final_error)) => Err(error.context(format!(
            "SQL custody final check also failed: {final_error:#}"
        ))),
    }
}
fn final_check(snapshot: &Snapshot, output: &CreatedOutput, budget: &Budget) -> Result<()> {
    final_accepted_check(&snapshot.source, &snapshot.hashes, output, budget)
}
fn final_accepted_check(
    source: &OwnedCapture,
    hashes: &SqlHashes,
    output: &CreatedOutput,
    budget: &Budget,
) -> Result<()> {
    let accepted =
        recheck_accepted_source(source, hashes, budget).context("accepted SQL input final check");
    let copies = output
        .check_closed(budget)
        .context("creation-held SQL output final check");
    let control = budget.check().context("original SQL Budget final check");
    combine(combine(accepted, copies), control)
}

fn path(value: &Path) -> Result<()> {
    ensure!(
        value.is_absolute()
            && value.as_os_str().len() <= 4096
            && value.components().all(|c| matches!(
                c,
                Component::Prefix(_) | Component::RootDir | Component::Normal(_)
            ))
            && value.components().count() <= 128,
        "SQL custody requires bounded absolute canonical spelling"
    );
    ensure!(
        !value.to_string_lossy().chars().any(char::is_control),
        "SQL custody path contains control characters"
    );
    ensure!(
        fs::canonicalize(value.parent().context("SQL custody parent absent")?)?
            .join(value.file_name().context("SQL custody leaf absent")?)
            == value,
        "SQL custody path spelling aliases its components"
    );
    Ok(())
}
fn stable(a: &Identity, b: &Identity) -> bool {
    a.volume == b.volume
        && a.file_id == b.file_id
        && a.creation_time == b.creation_time
        && a.last_write_time == b.last_write_time
        && a.change_time == b.change_time
        && a.attributes == b.attributes
        && a.links == b.links
        && a.size == b.size
        && a.delete_pending == b.delete_pending
        && a.directory == b.directory
}
fn same_object(a: &Identity, b: &Identity) -> bool {
    a.volume == b.volume
        && a.file_id == b.file_id
        && a.directory == b.directory
        && a.attributes == b.attributes
        && !a.delete_pending
        && !b.delete_pending
}
fn open_directory(path: &Path) -> Result<File> {
    let mut options = OpenOptions::new();
    options
        .read(true)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
        .custom_flags(
            windows_sys::Win32::Storage::FileSystem::FILE_FLAG_BACKUP_SEMANTICS
                | FILE_FLAG_OPEN_REPARSE_POINT,
        );
    let file = options.open(path)?;
    let id = handle_identity(&file)?;
    ensure!(
        id.directory && !id.delete_pending,
        "SQL custody path is not a held directory"
    );
    Ok(file)
}
fn digest_held(file: &File, bytes: u64, budget: &Budget) -> Result<[u8; 32]> {
    let mut hash = Sha256::new();
    let mut offset = 0;
    let mut buffer = [0; 65_536];
    while offset < bytes {
        budget.check()?;
        let count = (bytes - offset).min(buffer.len() as u64) as usize;
        let read = file.seek_read(&mut buffer[..count], offset)?;
        ensure!(read > 0, "held SQL file was truncated");
        hash.update(&buffer[..read]);
        offset += read as u64;
        budget.check()?;
    }
    budget.check()?;
    ensure!(
        file.seek_read(&mut buffer[..1], bytes)? == 0,
        "held SQL file grew"
    );
    Ok(hash.finalize().into())
}

struct Ancestor {
    path: PathBuf,
    file: File,
    identity: Identity,
}
struct Root {
    ancestors: Vec<Ancestor>,
    path: PathBuf,
    file: File,
    identity: Identity,
}
impl Root {
    fn create(out: &Path, budget: &Budget) -> Result<Self> {
        path(out)?;
        budget.check()?;
        let parent_path = out.parent().context("SQL custody parent absent")?;
        let mut ancestors = Vec::new();
        for ancestor in parent_path
            .ancestors()
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
        {
            budget.check()?;
            let file = open_directory(ancestor)?;
            let identity = handle_identity(&file)?;
            if let Some(parent) = ancestors.last() {
                let parent: &Ancestor = parent;
                ensure!(
                    same_object(&handle_identity(&parent.file)?, &parent.identity),
                    "held SQL ancestor changed"
                );
            }
            ancestors.push(Ancestor {
                path: ancestor.to_path_buf(),
                file,
                identity,
            });
        }
        ancestors.last().context("SQL custody parent missing")?;
        ensure!(!out.exists(), "SQL custody output already exists");
        budget.check()?;
        fs::create_dir(out).context("creating SQL custody root")?;
        let file = open_directory(out)?;
        let identity = handle_identity(&file)?;
        ensure!(
            identity.directory && identity.links >= 1,
            "created SQL custody root is irregular"
        );
        let root = Self {
            ancestors,
            path: out.to_path_buf(),
            file,
            identity,
        };
        root.check(budget)?;
        Ok(root)
    }
    fn check(&self, budget: &Budget) -> Result<()> {
        budget.check()?;
        for ancestor in &self.ancestors {
            budget.check()?;
            ensure!(
                same_object(&ancestor.identity, &handle_identity(&ancestor.file)?),
                "held SQL ancestor identity changed"
            );
            let named = open_directory(&ancestor.path)?;
            ensure!(
                same_object(&ancestor.identity, &handle_identity(&named)?),
                "named SQL ancestor identity changed"
            );
        }
        ensure!(
            same_object(&self.identity, &handle_identity(&self.file)?),
            "held SQL output root identity changed"
        );
        let named = open_directory(&self.path)?;
        ensure!(
            same_object(&self.identity, &handle_identity(&named)?),
            "named SQL output root identity changed"
        );
        budget.check()
    }
    fn create_file(&self, name: &str, budget: &Budget) -> Result<File> {
        self.check(budget)?;
        ensure!(
            [DB, WAL, SHM].contains(&name),
            "invalid SQL custody component"
        );
        let mut options = OpenOptions::new();
        options
            .read(true)
            .write(true)
            .create_new(true)
            .access_mode(FILE_GENERIC_WRITE | DELETE)
            .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
        let file = options.open(self.path.join(name))?;
        let identity = handle_identity(&file)?;
        ensure!(
            !identity.directory && identity.links == 1 && !identity.delete_pending,
            "created SQL leaf is irregular or aliased"
        );
        Ok(file)
    }
    fn names(&self, budget: &Budget) -> Result<BTreeSet<String>> {
        self.check(budget)?;
        let mut names = BTreeSet::new();
        for entry in fs::read_dir(&self.path)? {
            budget.check()?;
            let entry = entry?;
            ensure!(names.len() < 4, "unknown SQL custody namespace entries");
            let name = entry
                .file_name()
                .into_string()
                .map_err(|_| anyhow::anyhow!("non-Unicode SQL custody entry"))?;
            ensure!(names.insert(name), "duplicate SQL custody entry");
        }
        self.check(budget)?;
        Ok(names)
    }
}

struct Leaf {
    path: PathBuf,
    file: File,
    identity: Identity,
    hash: [u8; 32],
}
impl Leaf {
    fn create(root: &Root, name: &str, bytes: &[u8], budget: &Budget) -> Result<Self> {
        let mut file = root.create_file(name, budget)?;
        for chunk in bytes.chunks(65_536) {
            budget.check()?;
            file.write_all(chunk)?;
            budget.check()?;
        }
        file.sync_all()?;
        budget.check()?;
        let identity = handle_identity(&file)?;
        ensure!(
            identity.size == bytes.len() as u64,
            "created SQL length differs"
        );
        let leaf = Self {
            path: root.path.join(name),
            file,
            identity,
            hash: Sha256::digest(bytes).into(),
        };
        leaf.check(root, budget, true)?;
        Ok(leaf)
    }
    fn check(&self, root: &Root, budget: &Budget, hash: bool) -> Result<()> {
        budget.check()?;
        root.check(budget)?;
        let held = handle_identity(&self.file)?;
        ensure!(
            stable(&self.identity, &held) && !held.directory && held.links == 1,
            "held SQL leaf changed"
        );
        let named = read_path_without_following(&self.path)?;
        ensure!(
            stable(&self.identity, &named),
            "named SQL leaf identity changed"
        );
        if hash {
            ensure!(
                digest_held(&self.file, self.identity.size, budget)? == self.hash,
                "held SQL leaf SHA differs"
            );
        }
        ensure!(
            stable(&self.identity, &handle_identity(&self.file)?),
            "held SQL leaf changed during check"
        );
        ensure!(
            stable(&self.identity, &read_path_without_following(&self.path)?),
            "named SQL leaf changed during check"
        );
        Ok(())
    }
}
struct MutableShm {
    path: PathBuf,
    file: File,
    identity: Identity,
    cap: u64,
}
impl MutableShm {
    fn check(&self, root: &Root, budget: &Budget, allow_gone: bool) -> Result<bool> {
        budget.check()?;
        let held = handle_identity(&self.file)?;
        ensure!(
            same_object(&self.identity, &held) && !held.directory && held.size <= self.cap,
            "owned SQL SHM identity or bound changed"
        );
        match read_path_without_following(&self.path) {
            Ok(named) => {
                ensure!(
                    held.links == 1 && stable(&held, &named),
                    "foreign or aliased SQL SHM"
                );
                Ok(true)
            }
            Err(error)
                if error
                    .downcast_ref::<std::io::Error>()
                    .is_some_and(|e| e.kind() == std::io::ErrorKind::NotFound) =>
            {
                ensure!(
                    allow_gone && held.delete_pending,
                    "owned SQL SHM disappeared without unlink"
                );
                Ok(false)
            }
            Err(error) => Err(error),
        }
    }
}
fn shm_cap(database: &[u8], wal: &[u8]) -> Result<u64> {
    ensure!(
        database.len() >= 100 && &database[..16] == b"SQLite format 3\0",
        "SQL SHM needs valid database header"
    );
    let raw = u16::from_be_bytes([database[16], database[17]]);
    let page = if raw == 1 { 65_536u64 } else { u64::from(raw) };
    ensure!(
        (512..=65_536).contains(&page) && page.is_power_of_two(),
        "SQL SHM page size invalid"
    );
    let frames = (wal.len() as u64).saturating_sub(32) / (page + 24);
    let regions = 1 + frames.saturating_sub(4062).div_ceil(4096);
    let size = regions
        .checked_mul(32_768)
        .context("SQL SHM size overflow")?;
    let os_page = u64::from(crate::media::windows_file_identity::os_page_size()?);
    ensure!(
        os_page > 0 && os_page <= 1 << 20 && os_page.is_power_of_two(),
        "SQL SHM OS mapping page size unsupported"
    );
    let quantum = os_page.max(32_768);
    size.div_ceil(quantum)
        .checked_mul(quantum)
        .context("SQL SHM rounding overflow")
}

pub(super) struct CreatedOutput {
    root: Root,
    database: Leaf,
    wal: Option<Leaf>,
    shm: Option<MutableShm>,
    finished: bool,
}
impl CreatedOutput {
    fn create(
        out: &Path,
        input: Capture<'_>,
        db: &[u8],
        wal: Option<&[u8]>,
        budget: &Budget,
    ) -> Result<Self> {
        budget.check()?;
        path(out)?;
        let mut sources = Vec::new();
        for source in std::iter::once(input.database).chain(input.wal.map(|(p, _)| p)) {
            path(source)?;
            ensure!(
                fs::canonicalize(source)? == source,
                "SQL custody source ancestry aliases"
            );
            ensure!(
                !source.starts_with(out) && out != source,
                "SQL custody output overlaps source"
            );
            let id = read_path_without_following(source)?;
            ensure!(
                id.links == 1 && !id.directory,
                "SQL custody source is aliased or irregular"
            );
            let key = (id.volume, id.file_id);
            ensure!(!sources.contains(&key), "SQL custody input files alias");
            sources.push(key);
        }
        let root = Root::create(out, budget)?;
        let database = Leaf::create(&root, DB, db, budget)?;
        let wal_leaf = wal
            .map(|bytes| Leaf::create(&root, WAL, bytes, budget))
            .transpose()?;
        for leaf in std::iter::once(&database).chain(wal_leaf.as_ref()) {
            let key = (leaf.identity.volume, leaf.identity.file_id);
            ensure!(!sources.contains(&key), "SQL copy aliases input");
        }
        if let Some(wal) = &wal_leaf {
            ensure!(
                wal.identity.volume != database.identity.volume
                    || wal.identity.file_id != database.identity.file_id,
                "SQL copies alias each other"
            );
        }
        let shm = wal
            .map(|bytes| -> Result<_> {
                let file = root.create_file(SHM, budget)?;
                let identity = handle_identity(&file)?;
                ensure!(identity.size == 0, "new SQL SHM is not empty");
                file.sync_all()?;
                Ok(MutableShm {
                    path: root.path.join(SHM),
                    file,
                    identity,
                    cap: shm_cap(db, bytes)?,
                })
            })
            .transpose()?;
        let result = Self {
            root,
            database,
            wal: wal_leaf,
            shm,
            finished: false,
        };
        result.check_live(budget)?;
        Ok(result)
    }
    fn shape(&self, budget: &Budget, shm_present: bool) -> Result<()> {
        let mut expected = BTreeSet::from([DB.to_owned()]);
        if self.wal.is_some() {
            expected.insert(WAL.to_owned());
        }
        if shm_present {
            expected.insert(SHM.to_owned());
        }
        ensure!(
            self.root.names(budget)? == expected,
            "SQL custody namespace differs"
        );
        Ok(())
    }
    pub(super) fn check_live(&self, budget: &Budget) -> Result<()> {
        ensure!(!self.finished, "SQL custody live check after closure");
        self.root.check(budget)?;
        self.database.check(&self.root, budget, false)?;
        if let Some(wal) = &self.wal {
            wal.check(&self.root, budget, false)?;
        }
        if let Some(shm) = &self.shm {
            shm.check(&self.root, budget, false)?;
        }
        self.shape(budget, self.shm.is_some())?;
        budget.check()
    }
    fn finish_sql(&mut self, budget: &Budget) -> Result<()> {
        self.root.check(budget)?;
        self.database.check(&self.root, budget, true)?;
        if let Some(wal) = &self.wal {
            wal.check(&self.root, budget, true)?;
        }
        let present = self
            .shm
            .as_ref()
            .map(|v| v.check(&self.root, budget, true))
            .transpose()?
            .unwrap_or(false);
        self.shape(budget, present)?;
        if present {
            let shm = self.shm.as_ref().context("owned SQL SHM absent")?;
            ensure!(
                shm.check(&self.root, budget, false)?,
                "owned SQL SHM disappeared before cleanup"
            );
            mark_delete_by_handle(&shm.file)?;
        }
        budget.check()?;
        self.finished = true;
        self.check_closed(budget)
    }
    fn check_closed(&self, budget: &Budget) -> Result<()> {
        ensure!(self.finished, "SQL custody analysis did not close");
        self.root.check(budget)?;
        self.database.check(&self.root, budget, true)?;
        if let Some(wal) = &self.wal {
            wal.check(&self.root, budget, true)?;
        }
        if let Some(shm) = &self.shm {
            ensure!(
                !shm.check(&self.root, budget, true)?,
                "SQL SHM survived final closure"
            );
        }
        self.shape(budget, false)?;
        budget.check()
    }
}

#[cfg(test)]
fn with_checkpoints<R>(
    input: Capture<'_>,
    out: &Path,
    budget: &mut Budget,
    created: impl FnOnce(&CreatedOutput) -> Result<()>,
    live: impl FnOnce(&rusqlite::Connection, &CreatedOutput, &Budget) -> Result<()>,
    visitor: impl for<'a> FnOnce(Materialized<'a>) -> Result<R>,
) -> Result<R> {
    run(input, out, budget, created, live, visitor)
}

#[path = "custody/owned.rs"]
mod owned;
pub use owned::{OwnedMaterialized, materialize_owned_controlled};
