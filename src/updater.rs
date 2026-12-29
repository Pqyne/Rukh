//! Opt-in update checker for installed catalog engines and Rukh version metadata.

use crate::engine::stockfish_dl::{self, ENGINE_CATALOG};
use crate::net;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};

#[derive(Clone, Debug)]
pub struct EngineUpdateInfo {
    pub id: String,
    pub name: String,
    pub installed_tag: String,
    pub latest_tag: String,
    pub has_update: bool,
}

#[derive(Clone, Debug, Default)]
pub struct UpdateReport {
    pub app_current: String,
    pub app_latest: Option<String>,
    pub app_download_url: Option<String>,
    pub engines: Vec<EngineUpdateInfo>,
    pub error: Option<String>,
}

impl UpdateReport {
    pub fn has_app_update(&self) -> bool {
        self.app_latest
            .as_ref()
            .map(|l| l.trim_start_matches('v') != self.app_current.trim_start_matches('v'))
            .unwrap_or(false)
            && self.app_download_url.is_some()
    }

    pub fn has_any_update(&self) -> bool {
        self.engines.iter().any(|e| e.has_update) || self.has_app_update()
    }
}

fn versions_path() -> PathBuf {
    PathBuf::from("assets/engine_versions.json")
}

pub fn load_engine_versions() -> HashMap<String, String> {
    std::fs::read_to_string(versions_path())
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

pub fn record_engine_version(engine_id: &str, tag: &str) {
    let mut map = load_engine_versions();
    map.insert(engine_id.to_string(), tag.to_string());
    if let Ok(json) = serde_json::to_string_pretty(&map) {
        let _ = crate::fs_atomic::write_atomic(&versions_path(), json.as_bytes());
    }
}

pub fn check_updates_async(engines_dir: PathBuf) -> Receiver<UpdateReport> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let installed_files = stockfish_dl::find_local_engines(&engines_dir);
        let versions = load_engine_versions();
        let mut report = UpdateReport {
            app_current: env!("CARGO_PKG_VERSION").to_string(),
            app_latest: None,
            app_download_url: None,
            engines: Vec::new(),
            error: None,
        };
        let mut any_err: Option<String> = None;

        // Check Rukh app latest release on GitHub.
        let app_api_url = "https://api.github.com/repos/Pqyne/Rukh/releases/latest";
        match net::get_string(app_api_url, Some("application/vnd.github+json")) {
            Ok(json) => {
                if let Ok(v) = serde_json::from_str::<serde_json::Value>(&json) {
                    if let Some(tag) = v.get("tag_name").and_then(|t| t.as_str()) {
                        if !tag.is_empty() {
                            report.app_latest = Some(tag.to_string());
                        }
                    }
                    if let Some(assets) = v.get("assets").and_then(|a| a.as_array()) {
                        for asset in assets {
                            let name = asset
                                .get("name")
                                .and_then(|n| n.as_str())
                                .unwrap_or("")
                                .to_lowercase();
                            if name.ends_with(".zip") && name.contains("windows") {
                                if let Some(url) =
                                    asset.get("browser_download_url").and_then(|u| u.as_str())
                                {
                                    report.app_download_url = Some(url.to_string());
                                    break;
                                }
                            }
                        }
                    }
                }
            }
            Err(e) => {
                any_err = Some(e);
            }
        }

        for entry in ENGINE_CATALOG {
            let is_installed = installed_files.iter().any(|p| {
                p.file_name()
                    .map(|s| s.to_string_lossy().to_lowercase().contains(entry.id))
                    .unwrap_or(false)
            });
            if !is_installed {
                continue;
            }
            let api_url = format!("https://api.github.com/repos/{}/releases/latest", entry.repo);
            match net::get_string(&api_url, Some("application/vnd.github+json")) {
                Ok(json) => {
                    if let Ok(v) = serde_json::from_str::<serde_json::Value>(&json) {
                        let latest = v
                            .get("tag_name")
                            .and_then(|t| t.as_str())
                            .unwrap_or("")
                            .to_string();
                        if !latest.is_empty() {
                            let cur = versions
                                .get(entry.id)
                                .cloned()
                                .unwrap_or_else(|| "unknown".into());
                            let has_update = cur != "unknown" && cur != latest;
                            report.engines.push(EngineUpdateInfo {
                                id: entry.id.to_string(),
                                name: entry.name.to_string(),
                                installed_tag: cur,
                                latest_tag: latest,
                                has_update,
                            });
                        }
                    }
                }
                Err(e) => {
                    any_err = Some(e);
                }
            }
        }
        if report.engines.is_empty() && report.app_latest.is_none() {
            report.error = any_err;
        }
        let _ = tx.send(report);
    });
    rx
}

/// Downloads a Windows release zip, extracts it to a temp staging folder, and spawns
/// a detached batch script that replaces the current executable and `assets/` once
/// this process exits, then relaunches the updated app.
pub fn download_and_install_app_update(download_url: &str) -> Result<(), String> {
    #[cfg(not(target_os = "windows"))]
    {
        let _ = download_url;
        return Err("Automatic self-update is currently supported on Windows only.".to_string());
    }

    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        use std::process::Command;

        const CREATE_NO_WINDOW: u32 = 0x0800_0000;

        let current_exe = std::env::current_exe()
            .map_err(|e| format!("Failed to locate current executable: {e}"))?;
        let app_dir = current_exe
            .parent()
            .ok_or_else(|| "Failed to determine application directory.".to_string())?
            .to_path_buf();

        let bytes = net::get_bytes(download_url)?;
        let temp_root = std::env::temp_dir().join("rukh_self_update");
        let _ = std::fs::remove_dir_all(&temp_root);
        std::fs::create_dir_all(&temp_root)
            .map_err(|e| format!("Failed to create temp update directory: {e}"))?;

        let zip_path = temp_root.join("update.zip");
        std::fs::write(&zip_path, &bytes)
            .map_err(|e| format!("Failed to write update archive: {e}"))?;

        let stage_dir = temp_root.join("stage");
        std::fs::create_dir_all(&stage_dir)
            .map_err(|e| format!("Failed to create staging directory: {e}"))?;

        let status = Command::new("powershell")
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                &format!(
                    "Expand-Archive -Path '{}' -DestinationPath '{}' -Force",
                    zip_path.display(),
                    stage_dir.display()
                ),
            ])
            .creation_flags(CREATE_NO_WINDOW)
            .status()
            .map_err(|e| format!("Failed to extract update archive: {e}"))?;
        if !status.success() {
            return Err("Failed to extract update archive.".to_string());
        }

        // Locate extracted rukh.exe (either at root or one nested folder inside the zip).
        let src_dir = if stage_dir.join("rukh.exe").exists() {
            stage_dir.clone()
        } else {
            std::fs::read_dir(&stage_dir)
                .ok()
                .and_then(|rd| {
                    rd.flatten()
                        .map(|e| e.path())
                        .find(|p| p.is_dir() && p.join("rukh.exe").exists())
                })
                .ok_or_else(|| "Update archive does not contain rukh.exe.".to_string())?
        };

        let pid = std::process::id();
        let bat_path = temp_root.join("apply_update.bat");
        let bat_contents = format!(
            "@echo off\r\n\
             set \"PID={pid}\"\r\n\
             set \"SRC={src}\"\r\n\
             set \"DST={dst}\"\r\n\
             :wait\r\n\
             tasklist /FI \"PID eq %PID%\" 2>NUL | find \"%PID%\" >NUL\r\n\
             if not errorlevel 1 (\r\n\
                 timeout /t 1 /nobreak >NUL\r\n\
                 goto wait\r\n\
             )\r\n\
             xcopy /E /Y /I \"%SRC%\\*\" \"%DST%\\\" >NUL\r\n\
             start \"\" \"%DST%\\rukh.exe\"\r\n\
             rmdir /S /Q \"{temp}\"\r\n",
            pid = pid,
            src = src_dir.display(),
            dst = app_dir.display(),
            temp = temp_root.display()
        );
        std::fs::write(&bat_path, bat_contents)
            .map_err(|e| format!("Failed to write update script: {e}"))?;

        Command::new("cmd")
            .args(["/C", "start", "", "/MIN", &bat_path.to_string_lossy()])
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .map_err(|e| format!("Failed to launch update script: {e}"))?;

        std::process::exit(0);
    }
}
