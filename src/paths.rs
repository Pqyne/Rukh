//! Centralized path helpers separating read-only assets from writable user data.

use std::path::PathBuf;
use std::sync::OnceLock;

static EXE_DIR: OnceLock<PathBuf> = OnceLock::new();
static DATA_DIR: OnceLock<PathBuf> = OnceLock::new();

/// Directory containing the executable (falls back to current directory).
pub fn exe_dir() -> &'static PathBuf {
    EXE_DIR.get_or_init(|| {
        std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|d| d.to_path_buf()))
            .or_else(|| std::env::current_dir().ok())
            .unwrap_or_else(|| PathBuf::from("."))
    })
}

/// Writable user data directory.
/// Uses `exe_dir/user_data` if `portable.flag` exists next to the executable,
/// otherwise uses `%LOCALAPPDATA%\Rukh` on Windows (or `$XDG_DATA_HOME/rukh` on Unix).
pub fn data_dir() -> &'static PathBuf {
    DATA_DIR.get_or_init(|| {
        if exe_dir().join("portable.flag").exists() {
            let p = exe_dir().join("user_data");
            let _ = std::fs::create_dir_all(&p);
            return p;
        }
        if let Ok(local) = std::env::var("LOCALAPPDATA") {
            let p = PathBuf::from(local).join("Rukh");
            if std::fs::create_dir_all(&p).is_ok() {
                return p;
            }
        }
        if let Ok(xdg) = std::env::var("XDG_DATA_HOME") {
            let p = PathBuf::from(xdg).join("rukh");
            if std::fs::create_dir_all(&p).is_ok() {
                return p;
            }
        }
        PathBuf::from("assets")
    })
}

/// Path inside the writable `data_dir`.
pub fn data_file(name: &str) -> PathBuf {
    data_dir().join(name)
}

/// Path inside the executable's `assets` directory.
pub fn asset_file(name: &str) -> PathBuf {
    let p = exe_dir().join("assets").join(name);
    if p.exists() {
        p
    } else {
        PathBuf::from("assets").join(name)
    }
}
