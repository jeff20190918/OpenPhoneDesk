//! Native Windows handle observations for race-resistant source checks.
//!
//! The stable Rust Windows metadata API does not expose file IDs. Keep the
//! handle-bound identity and mutation times obtained from Win32 instead.

use std::{
    fs::{self, File, OpenOptions},
    mem::size_of,
    os::windows::{fs::{MetadataExt, OpenOptionsExt}, io::AsRawHandle},
    path::Path,
};

use anyhow::{Result, ensure};
use windows_sys::Win32::{
    Foundation::HANDLE,
    Storage::FileSystem::{
        DELETE, FILE_ATTRIBUTE_REPARSE_POINT, FILE_BASIC_INFO, FILE_DISPOSITION_INFO,
        FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_ID_INFO,
        FILE_STANDARD_INFO, FileBasicInfo, FileDispositionInfo, FileIdInfo,
        FileStandardInfo, GetFileInformationByHandleEx, SetFileInformationByHandle,
    },
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Identity {
    pub volume: u64,
    pub file_id: [u8; 16],
    pub creation_time: i64,
    pub last_write_time: i64,
    pub change_time: i64,
    pub attributes: u32,
    pub links: u32,
    pub size: u64,
    pub delete_pending: bool,
    pub directory: bool,
}

pub(crate) fn read(file: &File) -> Result<Identity> {
    let handle = file.as_raw_handle() as HANDLE;
    let mut id = FILE_ID_INFO::default();
    let mut basic = FILE_BASIC_INFO::default();
    let mut standard = FILE_STANDARD_INFO::default();
    // SAFETY: Both buffers have the exact Win32 structure size for their
    // information class, and the borrowed File keeps the handle alive.
    ensure!(
        unsafe {
            GetFileInformationByHandleEx(
                handle,
                FileIdInfo,
                (&mut id as *mut FILE_ID_INFO).cast(),
                size_of::<FILE_ID_INFO>() as u32,
            )
        } != 0,
        "reading Windows file identity failed"
    );
    // SAFETY: The same handle remains open and the output buffer has the exact
    // size required for FileBasicInfo.
    ensure!(
        unsafe {
            GetFileInformationByHandleEx(
                handle,
                FileBasicInfo,
                (&mut basic as *mut FILE_BASIC_INFO).cast(),
                size_of::<FILE_BASIC_INFO>() as u32,
            )
        } != 0,
        "reading Windows file change metadata failed"
    );
    // SAFETY: The output buffer has the exact size required for
    // FileStandardInfo and the borrowed File keeps its handle alive.
    ensure!(
        unsafe {
            GetFileInformationByHandleEx(
                handle,
                FileStandardInfo,
                (&mut standard as *mut FILE_STANDARD_INFO).cast(),
                size_of::<FILE_STANDARD_INFO>() as u32,
            )
        } != 0,
        "reading Windows file link and size metadata failed"
    );
    Ok(Identity {
        volume: id.VolumeSerialNumber,
        file_id: id.FileId.Identifier,
        creation_time: basic.CreationTime,
        last_write_time: basic.LastWriteTime,
        change_time: basic.ChangeTime,
        attributes: basic.FileAttributes,
        links: standard.NumberOfLinks,
        size: u64::try_from(standard.EndOfFile)?,
        delete_pending: standard.DeletePending,
        directory: standard.Directory,
    })
}

pub(crate) fn os_page_size() -> Result<u32> {
    let mut info = windows_sys::Win32::System::SystemInformation::SYSTEM_INFO::default();
    // SAFETY: GetSystemInfo writes one SYSTEM_INFO value to this valid buffer.
    unsafe { windows_sys::Win32::System::SystemInformation::GetSystemInfo(&mut info) };
    Ok(info.dwPageSize)
}

pub(crate) fn read_path_without_following(path: &Path) -> Result<Identity> {
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)?;
    let metadata = file.metadata()?;
    ensure!(
        metadata.is_file()
            && metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0,
        "source path is not a regular non-reparse file"
    );
    read(&file)
}

pub(crate) fn open_directory_without_following(path: &Path) -> Result<File> {
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)?;
    let metadata = file.metadata()?;
    ensure!(
        metadata.is_dir()
            && metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0,
        "directory path is not a regular non-reparse directory"
    );
    Ok(file)
}

pub(crate) fn mark_delete_by_handle(file: &File) -> Result<()> {
    let mut disposition = FILE_DISPOSITION_INFO { DeleteFile: true };
    // SAFETY: The structure matches FileDispositionInfo; the borrowed File
    // keeps the DELETE-capable handle alive for the call.
    ensure!(
        unsafe {
            SetFileInformationByHandle(
                file.as_raw_handle() as HANDLE,
                FileDispositionInfo,
                (&mut disposition as *mut FILE_DISPOSITION_INFO).cast(),
                size_of::<FILE_DISPOSITION_INFO>() as u32,
            )
        } != 0,
        "marking owned Windows file for deletion failed"
    );
    Ok(())
}

pub(crate) fn metadata_is_regular_nonsymlink(metadata: &fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    metadata.is_file() && metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0
}
