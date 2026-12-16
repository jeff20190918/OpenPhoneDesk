//! Private, bounded Windows copies used for read-only SQLite inspection.
//! The parent is retained by handle; source and scratch entries are opened
//! without following reparse points, then checked by volume/file ID and change
//! metadata. Cleanup marks only the handles this module created for deletion.

use super::{ReadControl, SCRATCH_SEQUENCE, check_control, copy_source_checked};
use crate::media::windows_file_identity::{
    Identity, mark_delete_by_handle, open_directory_without_following, read as handle_identity,
    read_path_without_following,
};
use anyhow::{Context, Result, bail, ensure};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, OpenOptions},
    io::Write,
    os::windows::fs::{FileExt, OpenOptionsExt},
    path::{Path, PathBuf},
    sync::atomic::Ordering,
};
use windows_sys::Win32::{
    Foundation::GENERIC_READ,
    Storage::FileSystem::{
        DELETE, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_GENERIC_WRITE,
        FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE,
    },
    System::SystemInformation::{GetSystemInfo, SYSTEM_INFO},
};

const DB: &str = "MediaLibrary.sqlitedb";
const WAL: &str = "MediaLibrary.sqlitedb-wal";
const SHM: &str = "MediaLibrary.sqlitedb-shm";

fn same_object(left: &Identity, right: &Identity) -> bool {
    left.volume == right.volume
        && left.file_id == right.file_id
        && left.directory == right.directory
        && left.attributes == right.attributes
}
fn stable(left: &Identity, right: &Identity) -> bool {
    same_object(left, right)
        && left.links == right.links
        && left.size == right.size
        && left.creation_time == right.creation_time
        && left.last_write_time == right.last_write_time
        && left.change_time == right.change_time
        && left.delete_pending == right.delete_pending
}
fn delete_held_file(path: &Path, expected: &Identity) -> Result<()> {
    let mut options = OpenOptions::new();
    options
        .read(true)
        .access_mode(GENERIC_READ | DELETE)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
    let file = options.open(path)?;
    let actual = handle_identity(&file)?;
    ensure!(
        !actual.directory
            && actual.volume == expected.volume
            && actual.file_id == expected.file_id
            && actual.links == 1,
        "catalog scratch file changed before handle-bound cleanup"
    );
    mark_delete_by_handle(&file)
}
fn named(path: &Path) -> Result<Option<Identity>> {
    match read_path_without_following(path) {
        Ok(identity) => Ok(Some(identity)),
        Err(error)
            if error
                .downcast_ref::<std::io::Error>()
                .is_some_and(|e| e.kind() == std::io::ErrorKind::NotFound) =>
        {
            Ok(None)
        }
        Err(error) => Err(error),
    }
}
fn directory_handle(path: &Path, delete: bool) -> Result<File> {
    let access = GENERIC_READ | if delete { DELETE } else { 0 };
    let mut options = OpenOptions::new();
    options
        .read(true)
        .access_mode(access)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT);
    let file = options.open(path)?;
    ensure!(file.metadata()?.is_dir(), "scratch path is not a directory");
    ensure!(
        handle_identity(&file)?.directory,
        "scratch path resolved to a non-directory"
    );
    Ok(file)
}
fn exact_read(file: &File, offset: u64, bytes: &mut [u8]) -> Result<()> {
    let mut done = 0;
    while done < bytes.len() {
        let count = file.seek_read(&mut bytes[done..], offset + done as u64)?;
        ensure!(count > 0, "held scratch file shortened");
        done += count;
    }
    Ok(())
}
fn hash_file(file: &File, bytes: u64, control: Option<&ReadControl>) -> Result<[u8; 32]> {
    let mut digest = Sha256::new();
    let mut offset = 0;
    let mut buffer = [0u8; 65_536];
    while offset < bytes {
        check_control(control)?;
        let count = (bytes - offset).min(buffer.len() as u64) as usize;
        exact_read(file, offset, &mut buffer[..count])?;
        digest.update(&buffer[..count]);
        offset += count as u64;
    }
    ensure!(
        file.seek_read(&mut buffer[..1], bytes)? == 0,
        "held scratch file grew"
    );
    Ok(digest.finalize().into())
}

pub(super) fn with_scratch<T>(
    input_parent: &Path,
    control: Option<&ReadControl>,
    operation: impl FnOnce(&mut Scratch) -> Result<T>,
) -> Result<T> {
    check_control(control)?;
    let mut scratch = Scratch::new(input_parent)?;
    let result = operation(&mut scratch);
    let custody = scratch
        .final_check(control)
        .context("catalog scratch final custody check");
    match (result, custody) {
        (Ok(value), Ok(())) => Ok(value),
        (Err(error), Ok(())) => Err(error),
        (Ok(_), Err(error)) => Err(error),
        (Err(error), Err(custody)) => Err(error.context(format!("{custody:#}"))),
    }
}

struct Copy {
    path: PathBuf,
    file: File,
    identity: Identity,
    complete: Option<([u8; 32], u64)>,
    mutable_cap: Option<u64>,
}
impl Copy {
    fn check(&self, control: Option<&ReadControl>, hash: bool) -> Result<()> {
        let held = handle_identity(&self.file)?;
        ensure!(
            same_object(&self.identity, &held) && !held.directory,
            "held catalog scratch file identity changed"
        );
        let named_identity = named(&self.path)?;
        if self.mutable_cap.is_some() && named_identity.is_none() {
            ensure!(
                held.delete_pending,
                "catalog scratch sidecar disappeared without deletion"
            );
        } else {
            let named_identity =
                named_identity.context("named catalog scratch file disappeared")?;
            ensure!(
                held.links == 1 && named_identity.links == 1 && stable(&held, &named_identity),
                "named catalog scratch file identity changed"
            );
        }
        if let Some(cap) = self.mutable_cap {
            ensure!(held.size <= cap, "catalog scratch sidecar exceeds bound");
        }
        if let Some((expected, bytes)) = self.complete {
            ensure!(
                stable(&self.identity, &held),
                "held catalog scratch file changed"
            );
            let named_identity =
                named_identity.context("named catalog scratch file disappeared")?;
            ensure!(
                stable(&self.identity, &named_identity),
                "named catalog scratch bytes or metadata changed"
            );
            if hash {
                ensure!(
                    hash_file(&self.file, bytes, control)? == expected,
                    "held catalog scratch bytes changed"
                );
                ensure!(
                    stable(&self.identity, &handle_identity(&self.file)?),
                    "held catalog scratch changed during check"
                );
                let named =
                    named(&self.path)?.context("catalog scratch file replaced during check")?;
                ensure!(
                    stable(&self.identity, &named),
                    "catalog scratch file replaced during check"
                );
            }
        }
        Ok(())
    }
}

pub(super) struct Scratch {
    input_parent: PathBuf,
    parent_path: PathBuf,
    parent: File,
    parent_identity: Identity,
    name: String,
    path: PathBuf,
    directory: File,
    identity: Identity,
    copies: Vec<Copy>,
}
impl Scratch {
    fn new(input_parent: &Path) -> Result<Self> {
        let parent_path =
            fs::canonicalize(input_parent).context("locate catalog scratch parent")?;
        let parent = open_directory_without_following(&parent_path)?;
        let parent_identity = handle_identity(&parent)?;
        ensure!(
            parent_identity.directory,
            "catalog scratch parent is not a directory"
        );
        ensure!(
            same_object(
                &parent_identity,
                &handle_identity(&directory_handle(&parent_path, false)?)?
            ),
            "catalog scratch parent association changed"
        );
        for _ in 0..32 {
            let leaf = format!(
                "catalog-sqlite-{}-{}",
                std::process::id(),
                SCRATCH_SEQUENCE.fetch_add(1, Ordering::Relaxed)
            );
            let path = parent_path.join(&leaf);
            match fs::create_dir(&path) {
                Ok(()) => {}
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(error) => {
                    return Err(error).context("create private catalog scratch directory");
                }
            }
            let directory = directory_handle(&path, true)?;
            let identity = handle_identity(&directory)?;
            ensure!(
                identity.directory && identity.links == 1,
                "catalog scratch directory is not privately held"
            );
            let value = Self {
                input_parent: input_parent.into(),
                parent_path,
                parent,
                parent_identity,
                name: leaf,
                path,
                directory,
                identity,
                copies: Vec::new(),
            };
            value.check_namespace()?;
            return Ok(value);
        }
        bail!("cannot allocate catalog scratch directory")
    }
    pub(super) fn path(&self) -> &Path {
        &self.path
    }
    pub(super) fn sqlite_path(&self, leaf: &str) -> Result<PathBuf> {
        ensure!(
            [DB, WAL, SHM].contains(&leaf),
            "unknown catalog scratch leaf"
        );
        let path = self.path.join(leaf);
        let value = path
            .to_str()
            .context("catalog scratch path is not Unicode")?;
        let value = if let Some(unc) = value.strip_prefix(r"\\?\UNC\") {
            format!(r"\\{unc}")
        } else if let Some(path) = value.strip_prefix(r"\\?\") {
            path.to_owned()
        } else {
            value.to_owned()
        };
        Ok(PathBuf::from(value))
    }
    fn check_namespace(&self) -> Result<()> {
        ensure!(
            fs::canonicalize(&self.input_parent)? == self.parent_path,
            "catalog scratch parent locator changed"
        );
        ensure!(
            same_object(&self.parent_identity, &handle_identity(&self.parent)?),
            "held catalog scratch parent changed"
        );
        let parent_path = directory_handle(&self.parent_path, false)?;
        ensure!(
            same_object(&self.parent_identity, &handle_identity(&parent_path)?),
            "named catalog scratch parent changed"
        );
        ensure!(
            same_object(&self.identity, &handle_identity(&self.directory)?),
            "held catalog scratch directory changed"
        );
        let named = directory_handle(&self.path, false)?;
        ensure!(
            same_object(&self.identity, &handle_identity(&named)?),
            "named catalog scratch directory changed"
        );
        ensure!(
            self.path.file_name().and_then(|v| v.to_str()) == Some(self.name.as_str()),
            "catalog scratch directory name changed"
        );
        Ok(())
    }
    pub(super) fn check(&self, control: Option<&ReadControl>) -> Result<()> {
        self.check_namespace()?;
        for copy in &self.copies {
            copy.check(control, false)?;
        }
        check_control(control)?;
        self.check_namespace()
    }
    fn final_check(&self, control: Option<&ReadControl>) -> Result<()> {
        self.check(control)?;
        for copy in &self.copies {
            copy.check(control, true)?;
        }
        self.check(control)
    }
    fn create(&mut self, leaf: &str, control: Option<&ReadControl>) -> Result<usize> {
        ensure!(
            [DB, WAL, SHM].contains(&leaf),
            "unknown catalog scratch leaf"
        );
        self.check(control)?;
        let path = self.path.join(leaf);
        let mut options = OpenOptions::new();
        options
            .read(true)
            .write(true)
            .create_new(true)
            .access_mode(GENERIC_READ | FILE_GENERIC_WRITE)
            .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
        let file = options.open(&path)?;
        let identity = handle_identity(&file)?;
        ensure!(
            !identity.directory && identity.links == 1,
            "catalog scratch copy is not a regular single-link file"
        );
        let index = self.copies.len();
        self.copies.push(Copy {
            path,
            file,
            identity,
            complete: None,
            mutable_cap: None,
        });
        Ok(index)
    }
    pub(super) fn copy(
        &mut self,
        source: &Path,
        leaf: &str,
        limit: u64,
        control: Option<&ReadControl>,
    ) -> Result<([u8; 32], u64)> {
        ensure!(
            [DB, WAL].contains(&leaf),
            "catalog scratch input leaf differs"
        );
        let index = self.create(leaf, control)?;
        let result = copy_source_checked(source, &mut self.copies[index].file, limit, control)?;
        self.copies[index].identity = handle_identity(&self.copies[index].file)?;
        self.copies[index].complete = Some(result);
        self.check(control)?;
        Ok(result)
    }
    pub(super) fn prepare_sql(
        &mut self,
        wal_bytes: Option<u64>,
        control: Option<&ReadControl>,
    ) -> Result<()> {
        let mut header = [0u8; 100];
        exact_read(&self.copies[0].file, 0, &mut header)?;
        if wal_bytes.is_none() && header[19] == 2 {
            let index = self.create(WAL, control)?;
            self.copies[index].mutable_cap = Some(0);
        }
        if wal_bytes.is_some() || header[19] == 2 {
            let raw = u16::from_be_bytes([header[16], header[17]]);
            let page = if raw == 1 { 65_536 } else { u64::from(raw) };
            ensure!(
                page >= 512 && page <= 65_536 && page.is_power_of_two(),
                "catalog scratch SHM page size invalid"
            );
            let frames = wal_bytes.unwrap_or(0).saturating_sub(32) / (page + 24);
            let regions = 1 + frames.saturating_sub(4062).div_ceil(4096);
            let mut info = SYSTEM_INFO::default();
            // SAFETY: GetSystemInfo initializes the caller-provided structure.
            unsafe { GetSystemInfo(&mut info) };
            let os_page = u64::from(info.dwPageSize);
            ensure!(
                os_page > 0 && os_page <= 1 << 20 && os_page.is_power_of_two(),
                "catalog scratch SHM OS page size invalid"
            );
            let quantum = os_page.max(32_768);
            let cap = (regions * 32_768).div_ceil(quantum) * quantum;
            let index = self.create(SHM, control)?;
            self.copies[index].mutable_cap = Some(cap);
        }
        self.check(control)
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        for copy in self.copies.drain(..) {
            let _ = delete_held_file(&copy.path, &copy.identity);
        }
        let _ = mark_delete_by_handle(&self.directory);
    }
}
