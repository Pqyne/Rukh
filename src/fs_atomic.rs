//! Atomic file write helpers with optional `.bak` backup and recovery.

use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};

/// Write `bytes` atomically to `path` via a temp file in the same directory.
/// When `backup` is true and `path` already exists, a `<name>.bak` copy is updated.
pub fn write_atomic_with_backup(path: &Path, bytes: &[u8], backup: bool) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent).map_err(|e| format!("create_dir_all failed: {e}"))?;
        }
    }

    let pid = std::process::id();
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("file");
    let tmp_path = path.with_file_name(format!("{file_name}.tmp.{pid}"));

    let write_res = (|| -> std::io::Result<()> {
        let mut f = File::create(&tmp_path)?;
        f.write_all(bytes)?;
        f.sync_all()?;
        Ok(())
    })();

    if let Err(e) = write_res {
        let _ = fs::remove_file(&tmp_path);
        return Err(format!("Write temp file failed: {e}"));
    }

    if backup && path.exists() {
        let bak_path = backup_path(path);
        let _ = fs::copy(path, &bak_path);
    }

    // On Windows, `fs::rename` fails if the destination exists, so replace safely.
    #[cfg(windows)]
    {
        if path.exists() {
            let bak_old = path.with_file_name(format!("{file_name}.old.{pid}"));
            let _ = fs::remove_file(&bak_old);
            fs::rename(path, &bak_old).map_err(|e| {
                let _ = fs::remove_file(&tmp_path);
                format!("Replace backup rename failed: {e}")
            })?;
            if let Err(e) = fs::rename(&tmp_path, path) {
                let _ = fs::rename(&bak_old, path);
                let _ = fs::remove_file(&tmp_path);
                return Err(format!("Atomic rename failed: {e}"));
            }
            let _ = fs::remove_file(&bak_old);
            return Ok(());
        }
    }

    fs::rename(&tmp_path, path).map_err(|e| {
        let _ = fs::remove_file(&tmp_path);
        format!("Atomic rename failed: {e}")
    })
}

/// Write `bytes` atomically to `path` without creating a `.bak` copy.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), String> {
    write_atomic_with_backup(path, bytes, false)
}

/// Return the `.bak` path alongside `path`.
pub fn backup_path(path: &Path) -> PathBuf {
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("file");
    path.with_file_name(format!("{file_name}.bak"))
}

/// Read UTF-8 text from `path`, falling back to `path.bak` if the main file is missing or corrupt.
pub fn read_string_or_backup(path: &Path) -> Option<String> {
    if let Ok(s) = fs::read_to_string(path) {
        if !s.trim().is_empty() {
            return Some(s);
        }
    }
    let bak = backup_path(path);
    fs::read_to_string(bak).ok()
}
