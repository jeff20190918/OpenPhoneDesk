//! Durable state and retained evidence mechanisms.
#[cfg(unix)]
pub(crate) mod retained_files;
#[cfg(windows)]
#[path = "state/retained_files_windows.rs"]
pub(crate) mod retained_files;

pub(crate) mod audio_index;
pub(crate) mod cache_database;
pub(crate) mod current;
pub(crate) mod device_files;
pub(crate) mod held;
pub(crate) mod init_record;
pub(crate) mod journal;
pub(crate) mod layout;
pub(crate) mod snapshot;
