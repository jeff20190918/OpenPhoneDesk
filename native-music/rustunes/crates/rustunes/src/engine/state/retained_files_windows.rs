//! Private, bounded Windows files for retained evidence.
//!
//! This Windows implementation checks the actual owner/DACL instead of
//! translating POSIX mode bits. Files are opened without following reparse
//! points and without sharing write/delete access while their bytes are read.
use anyhow::{Context, Result, ensure};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, OpenOptions},
    io::{Read, Write},
    os::windows::{
        ffi::{OsStrExt, OsStringExt},
        fs::{MetadataExt, OpenOptionsExt},
        io::{AsRawHandle, FromRawHandle},
    },
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Instant,
};
use windows_sys::Win32::{
    Foundation::{
        CloseHandle, ERROR_SUCCESS, GENERIC_READ, GENERIC_WRITE, HANDLE, INVALID_HANDLE_VALUE,
        LocalFree,
    },
    Security::Authorization::{GetSecurityInfo, SE_FILE_OBJECT, SetSecurityInfo},
    Security::{
        ACE_FLAGS, ACL, ACL_REVISION, AddAccessAllowedAceEx, CONTAINER_INHERIT_ACE,
        CreateWellKnownSid, DACL_SECURITY_INFORMATION, EqualSid, GetAce, GetLengthSid,
        GetTokenInformation, IsValidSid, OBJECT_INHERIT_ACE, OWNER_SECURITY_INFORMATION,
        PROTECTED_DACL_SECURITY_INFORMATION, TOKEN_QUERY, TOKEN_USER, TokenUser,
        WELL_KNOWN_SID_TYPE, WinBuiltinAdministratorsSid, WinLocalSystemSid,
    },
    Storage::FileSystem::{
        CreateFileW, FILE_ALL_ACCESS, FILE_ATTRIBUTE_REPARSE_POINT, FILE_BASIC_INFO,
        FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_ID_INFO,
        FILE_NAME_NORMALIZED, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE,
        FILE_STANDARD_INFO, FileBasicInfo, FileIdInfo, FileStandardInfo,
        GetFileInformationByHandleEx, GetFinalPathNameByHandleW, OPEN_EXISTING, READ_CONTROL,
        VOLUME_NAME_DOS, WRITE_DAC,
    },
    System::Threading::{GetCurrentProcess, OpenProcessToken},
};

const ACCESS_ALLOWED_ACE_TYPE: u8 = 0;
const ACCESS_DENIED_ACE_TYPE: u8 = 1;
const SYSTEM_AUDIT_ACE_TYPE: u8 = 2;
const SYSTEM_ALARM_ACE_TYPE: u8 = 3;
const SYSTEM_MANDATORY_LABEL_ACE_TYPE: u8 = 0x11;

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}
pub fn sha(bytes: &[u8]) -> [u8; 32] {
    Sha256::digest(bytes).into()
}
pub fn digest(value: &str) -> Result<[u8; 32]> {
    ensure!(
        value.len() == 64
            && value
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)),
        "noncanonical SHA256"
    );
    let mut out = [0; 32];
    for (index, pair) in value.as_bytes().chunks_exact(2).enumerate() {
        out[index] = u8::from_str_radix(std::str::from_utf8(pair)?, 16)?;
    }
    ensure!(out != [0; 32], "zero evidence hash");
    Ok(out)
}

fn utf16(path: &Path) -> Vec<u16> {
    path.as_os_str().encode_wide().chain(Some(0)).collect()
}
fn current_user_sid() -> Result<Vec<u8>> {
    let mut token: HANDLE = std::ptr::null_mut();
    // SAFETY: GetCurrentProcess returns a pseudo-handle; OpenProcessToken writes
    // one owned token handle to the initialized output slot.
    ensure!(
        unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) } != 0,
        "opening current Windows token failed"
    );
    struct Token(HANDLE);
    impl Drop for Token {
        fn drop(&mut self) {
            unsafe {
                CloseHandle(self.0);
            }
        }
    }
    let token = Token(token);
    let mut needed = 0u32;
    // SAFETY: A null buffer with size zero is the documented size query.
    unsafe {
        GetTokenInformation(token.0, TokenUser, std::ptr::null_mut(), 0, &mut needed);
    }
    ensure!(
        needed >= std::mem::size_of::<TOKEN_USER>() as u32 && needed <= 64 * 1024,
        "current Windows token user size is invalid"
    );
    let words = (needed as usize).div_ceil(std::mem::size_of::<usize>());
    let mut buffer = vec![0usize; words];
    // SAFETY: The buffer is sized from the preceding token query and remains
    // alive while TOKEN_USER is read.
    ensure!(
        unsafe {
            GetTokenInformation(
                token.0,
                TokenUser,
                buffer.as_mut_ptr().cast(),
                needed,
                &mut needed,
            )
        } != 0,
        "reading current Windows token user failed"
    );
    let user = unsafe { &*(buffer.as_ptr().cast::<TOKEN_USER>()) };
    ensure!(
        !user.User.Sid.is_null(),
        "current Windows user SID is absent"
    );
    let length = unsafe { GetLengthSid(user.User.Sid) };
    ensure!(
        length > 0 && length <= 1024,
        "current Windows user SID length is invalid"
    );
    let mut copy = vec![0u8; length as usize];
    // SAFETY: GetLengthSid supplied the destination length and CopySid copies
    // the complete validated SID into owned storage.
    ensure!(
        unsafe {
            windows_sys::Win32::Security::CopySid(length, copy.as_mut_ptr().cast(), user.User.Sid)
        } != 0,
        "copying current Windows user SID failed"
    );
    Ok(copy)
}
fn well_known_sid(kind: WELL_KNOWN_SID_TYPE) -> Result<Vec<u8>> {
    let mut bytes = [0u8; 68];
    let mut length = bytes.len() as u32;
    // SAFETY: The fixed buffer exceeds the maximum documented well-known SID size.
    ensure!(
        unsafe {
            CreateWellKnownSid(
                kind,
                std::ptr::null_mut(),
                bytes.as_mut_ptr().cast(),
                &mut length,
            )
        } != 0,
        "creating trusted Windows SID failed"
    );
    ensure!(
        length > 0 && length as usize <= bytes.len(),
        "trusted Windows SID length is invalid"
    );
    Ok(bytes[..length as usize].to_vec())
}
fn acl_is_private(path: &Path) -> Result<()> {
    let name = utf16(path);
    let (mut owner, mut dacl, mut descriptor) = (
        std::ptr::null_mut(),
        std::ptr::null_mut(),
        std::ptr::null_mut(),
    );
    // SAFETY: The path is null-terminated and CreateFile opens the directory
    // itself without following reparse points; the handle is closed below.
    let handle = unsafe {
        CreateFileW(
            name.as_ptr(),
            windows_sys::Win32::Storage::FileSystem::READ_CONTROL,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            std::ptr::null(),
            OPEN_EXISTING,
            FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT,
            std::ptr::null_mut(),
        )
    };
    ensure!(
        handle != INVALID_HANDLE_VALUE,
        "opening retained-file ACL handle failed"
    );
    struct Handle(HANDLE);
    impl Drop for Handle {
        fn drop(&mut self) {
            unsafe {
                CloseHandle(self.0);
            }
        }
    }
    let _handle = Handle(handle);
    // SAFETY: handle is live; output pointers are initialized and GetSecurityInfo
    // allocates descriptor storage released by LocalFree.
    let status = unsafe {
        GetSecurityInfo(
            handle,
            SE_FILE_OBJECT,
            OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION,
            &mut owner,
            std::ptr::null_mut(),
            &mut dacl,
            std::ptr::null_mut(),
            &mut descriptor,
        )
    };
    ensure!(
        status == ERROR_SUCCESS && !descriptor.is_null(),
        "reading retained-file Windows ACL failed ({status})"
    );
    struct Security(*mut std::ffi::c_void);
    impl Drop for Security {
        fn drop(&mut self) {
            unsafe {
                LocalFree(self.0);
            }
        }
    }
    let _security = Security(descriptor.cast());
    let user = current_user_sid()?;
    // SAFETY: owner and descriptor are valid outputs from GetNamedSecurityInfo.
    let user_sid = user.as_ptr().cast_mut().cast();
    ensure!(
        !owner.is_null() && unsafe { EqualSid(owner, user_sid) } != 0,
        "retained-file owner is not the current Windows user"
    );
    let system = well_known_sid(WinLocalSystemSid)?;
    let admins = well_known_sid(WinBuiltinAdministratorsSid)?;
    ensure!(!dacl.is_null(), "retained-file DACL is absent");
    let acl = unsafe { &*(dacl.cast::<ACL>()) };
    ensure!(
        acl.AceCount <= 1024,
        "retained-file DACL has too many entries"
    );
    for index in 0..u32::from(acl.AceCount) {
        let mut raw = std::ptr::null_mut();
        // SAFETY: index is bounded by ACL.AceCount and raw is an initialized output slot.
        ensure!(
            unsafe { GetAce(dacl, index, &mut raw) } != 0 && !raw.is_null(),
            "reading retained-file DACL entry failed"
        );
        let header = unsafe { &*(raw.cast::<windows_sys::Win32::Security::ACE_HEADER>()) };
        match header.AceType {
            ACCESS_ALLOWED_ACE_TYPE => {
                let sid = unsafe {
                    raw.cast::<u8>()
                        .add(
                            std::mem::size_of::<windows_sys::Win32::Security::ACE_HEADER>()
                                + std::mem::size_of::<u32>(),
                        )
                        .cast()
                };
                let ace_offset = (raw as usize).wrapping_sub(dacl as usize);
                let sid_offset = (sid as usize).wrapping_sub(dacl as usize);
                let ace_size =
                    unsafe { (*(raw.cast::<windows_sys::Win32::Security::ACE_HEADER>())).AceSize };
                // SAFETY: SID begins at SidStart in an ACCESS_ALLOWED_ACE returned by GetAce.
                ensure!(
                    unsafe { IsValidSid(sid) } != 0,
                    "retained-file DACL contains an invalid SID"
                );
                let sid_length = unsafe { GetLengthSid(sid) } as usize;
                ensure!(
                    sid_length > 0 && sid_length <= 1024,
                    "retained-file DACL SID length is invalid"
                );
                let ace_sid = unsafe { std::slice::from_raw_parts(sid.cast::<u8>(), sid_length) };
                let user_match = ace_sid == user.as_slice();
                let system_match = ace_sid == system.as_slice();
                let admins_match = ace_sid == admins.as_slice();
                ensure!(
                    user_match || system_match || admins_match,
                    "retained-file DACL grants access outside the user, SYSTEM, and administrators (ACE {index}: offset={ace_offset}, SID offset={sid_offset}, size={ace_size}, length={sid_length}, user={user_match}, SYSTEM={system_match}, administrators={admins_match})"
                );
            }
            ACCESS_DENIED_ACE_TYPE
            | SYSTEM_AUDIT_ACE_TYPE
            | SYSTEM_ALARM_ACE_TYPE
            | SYSTEM_MANDATORY_LABEL_ACE_TYPE => {}
            _ => anyhow::bail!("retained-file DACL contains an unsupported ACE type"),
        }
    }
    Ok(())
}
fn private_directory(path: &Path) -> Result<()> {
    let metadata = fs::symlink_metadata(path)?;
    let canonical = fs::canonicalize(path)?
        .to_string_lossy()
        .trim_start_matches("\\\\?\\")
        .to_lowercase();
    let requested = path
        .to_string_lossy()
        .trim_start_matches("\\\\?\\")
        .to_lowercase();
    ensure!(
        metadata.is_dir()
            && metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0
            && path.is_absolute()
            && canonical == requested,
        "evidence directory must be canonical and nonsymlink"
    );
    acl_is_private(path)
}
fn private_file(path: &Path, metadata: &fs::Metadata, cap: u64) -> Result<()> {
    ensure!(
        metadata.is_file()
            && metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0
            && metadata.len() <= cap,
        "input must be a bounded private regular file"
    );
    acl_is_private(path)
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct FileVersion {
    pub(crate) volume: u64,
    pub(crate) id: [u8; 16],
    pub(crate) basic: [i64; 3],
    pub(crate) links: u32,
    pub(crate) size: u64,
    pub(crate) attributes: u32,
    pub(crate) directory: bool,
    pub(crate) delete_pending: bool,
}
pub(crate) fn version(file: &std::fs::File) -> Result<FileVersion> {
    let handle = file.as_raw_handle() as HANDLE;
    let mut id = FILE_ID_INFO::default();
    let mut basic = FILE_BASIC_INFO::default();
    let mut standard = FILE_STANDARD_INFO::default();
    // SAFETY: Win32 fills initialized structures for the live borrowed file handle.
    ensure!(
        unsafe {
            GetFileInformationByHandleEx(
                handle,
                FileIdInfo,
                (&mut id as *mut FILE_ID_INFO).cast(),
                std::mem::size_of::<FILE_ID_INFO>() as u32,
            )
        } != 0,
        "reading retained-file identity failed"
    );
    // SAFETY: Win32 fills the initialized basic-information structure.
    ensure!(
        unsafe {
            GetFileInformationByHandleEx(
                handle,
                FileBasicInfo,
                (&mut basic as *mut FILE_BASIC_INFO).cast(),
                std::mem::size_of::<FILE_BASIC_INFO>() as u32,
            )
        } != 0,
        "reading retained-file timestamps failed"
    );
    // SAFETY: Win32 fills the initialized standard-information structure.
    ensure!(
        unsafe {
            GetFileInformationByHandleEx(
                handle,
                FileStandardInfo,
                (&mut standard as *mut FILE_STANDARD_INFO).cast(),
                std::mem::size_of::<FILE_STANDARD_INFO>() as u32,
            )
        } != 0,
        "reading retained-file link metadata failed"
    );
    Ok(FileVersion {
        volume: id.VolumeSerialNumber,
        id: id.FileId.Identifier,
        // Reading may advance LastAccessTime, so identity/change tracking uses
        // creation, last-write and change times only.
        basic: [basic.CreationTime, basic.LastWriteTime, basic.ChangeTime],
        links: standard.NumberOfLinks,
        size: u64::try_from(standard.EndOfFile)?,
        attributes: basic.FileAttributes,
        directory: standard.Directory,
        delete_pending: standard.DeletePending,
    })
}
pub(crate) fn path_version(path: &Path) -> Result<FileVersion> {
    let file = OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS)
        .open(path)?;
    version(&file)
}
pub fn path_from_handle(file: &std::fs::File) -> Result<std::path::PathBuf> {
    let mut buffer = vec![0u16; 32768];
    let count = unsafe {
        GetFinalPathNameByHandleW(
            file.as_raw_handle() as HANDLE,
            buffer.as_mut_ptr(),
            buffer.len() as u32,
            FILE_NAME_NORMALIZED | VOLUME_NAME_DOS,
        )
    };
    ensure!(
        count > 0 && (count as usize) < buffer.len(),
        "reading final path for retained handle failed: {}",
        std::io::Error::last_os_error()
    );
    buffer.truncate(count as usize);
    Ok(std::path::PathBuf::from(std::ffi::OsString::from_wide(
        &buffer,
    )))
}
pub fn open_directory(path: &Path) -> Result<std::fs::File> {
    private_directory(path)?;
    let file = open_directory_nofollow(path)?;
    acl_is_private(path)?;
    Ok(file)
}
pub fn open_directory_nofollow(path: &Path) -> Result<std::fs::File> {
    open_directory_with_access(path, true)
}
pub fn open_directory_readonly_nofollow(path: &Path) -> Result<std::fs::File> {
    open_directory_with_access(path, false)
}
fn open_directory_with_access(path: &Path, writable: bool) -> Result<std::fs::File> {
    let before = path_version(path)?;
    ensure!(
        before.directory
            && !before.delete_pending
            && before.attributes & FILE_ATTRIBUTE_REPARSE_POINT == 0,
        "directory must be a nonsymlink directory"
    );
    let mut options = OpenOptions::new();
    options
        .read(true)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT);
    if writable {
        options.write(true);
    }
    let file = options.open(path)?;
    let opened = version(&file)?;
    ensure!(
        opened == before
            && opened.directory
            && !opened.delete_pending
            && opened.attributes & FILE_ATTRIBUTE_REPARSE_POINT == 0
            && path_version(path)? == opened,
        "directory changed while opening"
    );
    Ok(file)
}
pub fn open_private_file(path: &Path, cap: u64) -> Result<std::fs::File> {
    private_directory(path.parent().context("missing file parent")?)?;
    let metadata = fs::symlink_metadata(path)?;
    private_file(path, &metadata, cap)?;
    let before = path_version(path)?;
    ensure!(
        !before.directory
            && !before.delete_pending
            && before.attributes & FILE_ATTRIBUTE_REPARSE_POINT == 0
            && before.links == 1
            && before.size <= cap,
        "input must be a bounded single-link regular file"
    );
    let file = OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)?;
    ensure!(
        version(&file)? == before && path_version(path)? == before,
        "input changed while opening"
    );
    acl_is_private(path)?;
    Ok(file)
}
pub fn open_private_lock(path: &Path) -> Result<std::fs::File> {
    private_directory(path.parent().context("missing lock parent")?)?;
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)?;
    let opened = version(&file)?;
    ensure!(
        !opened.directory
            && !opened.delete_pending
            && opened.attributes & FILE_ATTRIBUTE_REPARSE_POINT == 0
            && opened.links == 1
            && path_version(path)? == opened,
        "lock must be a nonsymlink single-link regular file"
    );
    acl_is_private(path)?;
    Ok(file)
}
pub fn sync_directory(path: &Path) -> Result<()> {
    private_directory(path)?;
    let before = path_version(path)?;
    ensure!(
        before.directory
            && !before.delete_pending
            && before.attributes & FILE_ATTRIBUTE_REPARSE_POINT == 0,
        "directory sync target is not a regular directory"
    );
    let name = utf16(path);
    // SAFETY: The path is NUL-terminated; the returned handle is owned below.
    let handle = unsafe {
        CreateFileW(
            name.as_ptr(),
            GENERIC_READ | GENERIC_WRITE,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            std::ptr::null(),
            OPEN_EXISTING,
            FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT,
            std::ptr::null_mut(),
        )
    };
    ensure!(
        handle != INVALID_HANDLE_VALUE,
        "opening directory for durable flush failed: {}",
        std::io::Error::last_os_error()
    );
    // SAFETY: CreateFileW returned a valid uniquely owned handle transferred to File.
    let file = unsafe { std::fs::File::from_raw_handle(handle.cast()) };
    let opened = version(&file)?;
    ensure!(
        opened == before
            && opened.directory
            && opened.attributes & FILE_ATTRIBUTE_REPARSE_POINT == 0,
        "directory changed while opening for durable flush"
    );
    acl_is_private(path)?;
    file.sync_all()
        .context("flushing Windows directory metadata")?;
    ensure!(
        version(&file)? == before && path_version(path)? == before,
        "directory changed during durable flush"
    );
    acl_is_private(path)?;
    Ok(())
}
fn same_file(file: &std::fs::File, expected: FileVersion) -> Result<bool> {
    Ok(version(file)? == expected)
}
fn current_path_matches(path: &Path, expected: FileVersion) -> Result<bool> {
    let current = OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)?;
    Ok(version(&current)? == expected)
}
pub fn directory(path: &Path) -> Result<()> {
    private_directory(path)
}
pub fn create_private_directory(path: &Path) -> Result<()> {
    fs::create_dir(path)?;
    set_private_directory_dacl(path)?;
    private_directory(path)
}
fn set_private_directory_dacl(path: &Path) -> Result<()> {
    let name = utf16(path);
    // SAFETY: The new directory path is NUL-terminated; the handle is opened
    // without following reparse points and is owned below.
    let handle = unsafe {
        CreateFileW(
            name.as_ptr(),
            READ_CONTROL | WRITE_DAC,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            std::ptr::null(),
            OPEN_EXISTING,
            FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT,
            std::ptr::null_mut(),
        )
    };
    ensure!(
        handle != INVALID_HANDLE_VALUE,
        "opening new private directory for ACL failed"
    );
    // SAFETY: CreateFileW returned a valid uniquely owned handle transferred to File.
    let file = unsafe { std::fs::File::from_raw_handle(handle.cast()) };
    let before = version(&file)?;
    ensure!(
        before.directory && before.attributes & FILE_ATTRIBUTE_REPARSE_POINT == 0,
        "new private directory changed while opening for ACL"
    );
    let user = current_user_sid()?;
    let system = well_known_sid(WinLocalSystemSid)?;
    let admins = well_known_sid(WinBuiltinAdministratorsSid)?;
    let mut storage = [0u32; 64];
    let acl = storage.as_mut_ptr().cast::<ACL>();
    // SAFETY: The aligned ACL storage is large enough for three bounded SIDs.
    ensure!(
        unsafe {
            windows_sys::Win32::Security::InitializeAcl(
                acl,
                std::mem::size_of_val(&storage) as u32,
                ACL_REVISION,
            )
        } != 0,
        "initializing new private directory ACL failed"
    );
    for sid in [&system, &admins, &user] {
        // SAFETY: ACL storage and each owned SID remain live for the call.
        ensure!(
            unsafe {
                AddAccessAllowedAceEx(
                    acl,
                    ACL_REVISION,
                    OBJECT_INHERIT_ACE | CONTAINER_INHERIT_ACE as ACE_FLAGS,
                    FILE_ALL_ACCESS,
                    sid.as_ptr().cast_mut().cast(),
                )
            } != 0,
            "adding trusted SID to new private directory ACL failed"
        );
    }
    // SAFETY: The live directory handle and initialized ACL describe a protected,
    // explicit DACL with only the current user, SYSTEM, and Administrators.
    let status = unsafe {
        SetSecurityInfo(
            file.as_raw_handle() as HANDLE,
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            acl,
            std::ptr::null_mut(),
        )
    };
    ensure!(
        status == ERROR_SUCCESS,
        "setting new private directory ACL failed ({status})"
    );
    let after = version(&file)?;
    ensure!(
        after.volume == before.volume
            && after.id == before.id
            && after.directory
            && after.attributes & FILE_ATTRIBUTE_REPARSE_POINT == 0,
        "new private directory identity changed while setting ACL"
    );
    Ok(())
}
pub fn ensure_private_file(path: &Path, cap: u64) -> Result<()> {
    private_directory(path.parent().context("missing file parent")?)?;
    let metadata = fs::symlink_metadata(path)?;
    private_file(path, &metadata, cap)
}
pub fn create_private_file(path: &Path, cap: u64) -> Result<std::fs::File> {
    private_directory(path.parent().context("missing output parent")?)?;
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .share_mode(FILE_SHARE_READ)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)?;
    let metadata = file.metadata()?;
    private_file(path, &metadata, cap)?;
    let opened = version(&file)?;
    ensure!(
        !opened.directory
            && !opened.delete_pending
            && opened.attributes & FILE_ATTRIBUTE_REPARSE_POINT == 0
            && opened.links == 1
            && opened.size == 0
            && opened.size <= cap
            && path_version(path)? == opened,
        "new private file changed during creation"
    );
    acl_is_private(path)?;
    Ok(file)
}
pub fn read(path: &Path, cap: u64) -> Result<Vec<u8>> {
    private_directory(path.parent().context("missing input parent")?)?;
    let before = fs::symlink_metadata(path)?;
    private_file(path, &before, cap)?;
    let mut file = OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)?;
    let opened_version = version(&file)?;
    ensure!(
        file.metadata()?.is_file()
            && file.metadata()?.len() == before.len()
            && opened_version.links == 1
            && current_path_matches(path, opened_version)?,
        "input changed during open"
    );
    let mut bytes = Vec::new();
    (&mut file).take(cap + 1).read_to_end(&mut bytes)?;
    ensure!(
        bytes.len() as u64 == before.len()
            && file.metadata()?.len() == before.len()
            && same_file(&file, opened_version)?
            && current_path_matches(path, opened_version)?,
        "input changed during read"
    );
    Ok(bytes)
}
pub fn file_hash(path: &Path, cap: u64) -> Result<(u64, [u8; 32])> {
    file_hash_checked(path, cap, None)
}
pub fn file_hash_with_control(
    path: &Path,
    cap: u64,
    deadline: Instant,
    cancelled: Arc<AtomicBool>,
) -> Result<(u64, [u8; 32])> {
    file_hash_checked(path, cap, Some((deadline, &cancelled)))
}
fn check_control(control: Option<(Instant, &AtomicBool)>) -> Result<()> {
    if let Some((deadline, cancelled)) = control {
        ensure!(
            !cancelled.load(Ordering::Relaxed),
            "retained hash cancelled"
        );
        ensure!(Instant::now() < deadline, "retained hash deadline exceeded");
    }
    Ok(())
}
fn file_hash_checked(
    path: &Path,
    cap: u64,
    control: Option<(Instant, &AtomicBool)>,
) -> Result<(u64, [u8; 32])> {
    check_control(control)?;
    private_directory(path.parent().context("missing input parent")?)?;
    let before = fs::symlink_metadata(path)?;
    private_file(path, &before, cap)?;
    let mut file = OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)?;
    let opened_version = version(&file)?;
    ensure!(
        file.metadata()?.is_file()
            && file.metadata()?.len() == before.len()
            && opened_version.links == 1
            && current_path_matches(path, opened_version)?,
        "input changed during open"
    );
    let mut hash = Sha256::new();
    let mut count = 0u64;
    let mut buffer = [0u8; 64 * 1024];
    loop {
        check_control(control)?;
        let n = file.read(&mut buffer)?;
        check_control(control)?;
        if n == 0 {
            break;
        }
        count = count
            .checked_add(n as u64)
            .context("file length overflow")?;
        ensure!(count <= cap, "file exceeds bound");
        hash.update(&buffer[..n]);
    }
    ensure!(
        count == before.len()
            && file.metadata()?.len() == before.len()
            && same_file(&file, opened_version)?
            && current_path_matches(path, opened_version)?,
        "input changed during read"
    );
    check_control(control)?;
    Ok((count, hash.finalize().into()))
}
#[cfg(test)]
pub fn make_directory(path: &Path) -> Result<()> {
    private_directory(path.parent().context("missing output parent")?)?;
    fs::create_dir(path)?;
    private_directory(path)
}
pub fn write(path: &Path, bytes: &[u8]) -> Result<()> {
    private_directory(path.parent().context("missing output parent")?)?;
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .share_mode(FILE_SHARE_READ)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)?;
    let metadata = file.metadata()?;
    private_file(path, &metadata, bytes.len() as u64)?;
    ensure!(
        version(&file)?.links == 1 && metadata.len() == 0,
        "new evidence file is not a single-link empty file"
    );
    file.write_all(bytes)?;
    file.sync_all()?;
    let written = file.metadata()?;
    let written_version = version(&file)?;
    ensure!(
        written.len() == bytes.len() as u64
            && written_version.links == 1
            && current_path_matches(path, written_version).unwrap_or(false),
        "written evidence changed"
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn root() -> std::path::PathBuf {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        std::env::var_os("LOCALAPPDATA")
            .map(std::path::PathBuf::from)
            .unwrap()
            .join("rustunes-retained-files-tests")
            .join(format!("case-{nonce}"))
    }

    #[test]
    fn bounded_private_write_read_and_hash() -> Result<()> {
        let root = root();
        fs::create_dir_all(&root)?;
        directory(&root)?;
        let path = root.join("receipt.bin");
        write(&path, b"music-evidence")?;
        ensure!(
            read(&path, 64)? == b"music-evidence",
            "read returned different bytes"
        );
        let (bytes, hash) = file_hash(&path, 64)?;
        ensure!(
            bytes == 14 && hex(&hash).len() == 64,
            "hash evidence is invalid"
        );
        ensure!(read(&path, 4).is_err(), "oversized read was accepted");
        fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn hard_link_inputs_are_rejected() -> Result<()> {
        let root = root();
        fs::create_dir_all(&root)?;
        directory(&root)?;
        let original = root.join("source.bin");
        let alias = root.join("alias.bin");
        fs::write(&original, b"same file identity")?;
        fs::hard_link(&original, &alias)?;
        ensure!(
            read(&original, 64).is_err(),
            "hard-linked input was accepted"
        );
        ensure!(
            file_hash(&alias, 64).is_err(),
            "hard-linked hash was accepted"
        );
        fs::remove_dir_all(root)?;
        Ok(())
    }
}
