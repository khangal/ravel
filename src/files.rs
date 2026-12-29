//! Durable file primitives shared by the config and the store.

use std::fs::{self, DirBuilder, File, OpenOptions, TryLockError};
use std::io::{self, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant};

use tempfile::NamedTempFile;

use crate::error::{Error, Result};

const LOCK_WAIT: Duration = Duration::from_secs(5);

/// Hold the machine-wide write lock until the returned file is dropped.
pub fn lock(config_dir: &Path) -> Result<File> {
    create_dir(config_dir)?;
    let path = config_dir.join("ravel.lock");
    let file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .mode(0o600)
        .open(&path)
        .map_err(|e| Error::io("open", &path, &e))?;
    let started = Instant::now();
    loop {
        match file.try_lock() {
            Ok(()) => return Ok(file),
            Err(TryLockError::Error(e)) => return Err(Error::io("lock", &path, &e)),
            Err(TryLockError::WouldBlock) if started.elapsed() >= LOCK_WAIT => {
                return Err(Error::storage(
                    "another ravel process is still writing, try again",
                ));
            }
            Err(TryLockError::WouldBlock) => thread::sleep(Duration::from_millis(10)),
        }
    }
}

/// Create a directory and its parents, readable only by the user.
pub fn create_dir(path: &Path) -> Result<()> {
    DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(path)
        .map_err(|e| Error::io("create", path, &e))
}

/// Read a file, or None when it does not exist.
pub fn read(path: &Path) -> Result<Option<Vec<u8>>> {
    match fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(Error::io("read", path, &e)),
    }
}

/// Create a complete file, failing if anything already has that name.
pub fn create(path: &Path, bytes: &[u8]) -> Result<()> {
    let (dir, temp) = write_temp(path, bytes)?;
    temp.persist_noclobber(path)
        .map_err(|e| Error::io("create", path, &e.error))?;
    sync_dir(dir)
}

/// Swap a file's content, but only if it still holds `before`.
pub fn replace(path: &Path, before: &[u8], after: &[u8]) -> Result<()> {
    let (dir, temp) = write_temp(path, after)?;
    let permissions = fs::metadata(path)
        .map_err(|e| Error::io("read", path, &e))?
        .permissions();
    temp.as_file()
        .set_permissions(permissions)
        .map_err(|e| Error::io("write", path, &e))?;
    if read(path)?.as_deref() != Some(before) {
        return Err(Error::storage(format!(
            "{} was changed by another program, nothing was saved",
            path.display()
        )));
    }
    temp.persist(path)
        .map_err(|e| Error::io("replace", path, &e.error))?;
    sync_dir(dir)
}

/// Remove a file, but only if it still holds `bytes`.
pub fn remove(path: &Path, bytes: &[u8]) -> Result<()> {
    if read(path)?.as_deref() != Some(bytes) {
        return Err(Error::storage(format!(
            "{} was changed by another program and was not removed",
            path.display()
        )));
    }
    fs::remove_file(path).map_err(|e| Error::io("remove", path, &e))?;
    sync_dir(path.parent().unwrap_or(Path::new(".")))
}

/// Write and flush a hidden sibling, which readers ignore.
fn write_temp<'a>(path: &'a Path, bytes: &[u8]) -> Result<(&'a Path, NamedTempFile)> {
    let dir = path.parent().unwrap_or(Path::new("."));
    let write = || {
        let mut temp = tempfile::Builder::new()
            .prefix(".ravel-")
            .tempfile_in(dir)?;
        temp.write_all(bytes)?;
        temp.as_file().sync_all()?;
        Ok(temp)
    };
    let temp = write().map_err(|e| Error::io("write", path, &e))?;
    Ok((dir, temp))
}

/// How many files a sync service has listed but not downloaded. Reading one
/// waits for the download. Asking does not.
pub fn online_only(paths: &[PathBuf]) -> usize {
    paths
        .iter()
        .filter(|path| fs::symlink_metadata(path).is_ok_and(|file| is_online_only(&file)))
        .count()
}

#[cfg(target_os = "macos")]
fn is_online_only(file: &fs::Metadata) -> bool {
    use std::os::macos::fs::MetadataExt;
    /// From sys/stat.h. Dropbox, iCloud and OneDrive all use it.
    const SF_DATALESS: u32 = 0x4000_0000;
    file.st_flags() & SF_DATALESS != 0
}

#[cfg(not(target_os = "macos"))]
fn is_online_only(_: &fs::Metadata) -> bool {
    false
}

fn sync_dir(dir: &Path) -> Result<()> {
    File::open(dir)
        .and_then(|dir| dir.sync_all())
        .map_err(|e| Error::io("flush", dir, &e))
}
