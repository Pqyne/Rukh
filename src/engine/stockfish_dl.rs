//! Downloads official open-source UCI engines (Stockfish, Berserk, Koivisto,
//! RubiChess) from GitHub Releases into `engines/`, and provides short
//! descriptions for each engine.

use crate::engine::EngineChoice;
use crate::hardware::HardwareProfile;
use crate::net;
use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy)]
pub struct CatalogEngine {
    pub id: &'static str,
    pub name: &'static str,
    pub repo: &'static str,
    pub out_name: &'static str,
    pub description: &'static str,
}

pub const ENGINE_CATALOG: &[CatalogEngine] = &[
    CatalogEngine {
        id: "stockfish",
        name: "Stockfish (Official)",
        repo: "official-stockfish/Stockfish",
        out_name: "stockfish",
        description: "The strongest classical + NNUE engine. Best for deep, accurate analysis.",
    },
    CatalogEngine {
        id: "berserk",
        name: "Berserk",
        repo: "jhonnold/berserk",
        out_name: "berserk",
        description: "Fast, lightweight open-source NNUE engine; great balance of speed and strength.",
    },
    CatalogEngine {
        id: "koivisto",
        name: "Koivisto",
        repo: "Luecx/Koivisto",
        out_name: "koivisto",
        description: "Sharp tactical NNUE engine with strong positional understanding.",
    },
    CatalogEngine {
        id: "rubichess",
        name: "RubiChess",
        repo: "Matthies/RubiChess",
        out_name: "rubichess",
        description: "Stable, low-overhead engine that runs smoothly on older CPUs.",
    },
    CatalogEngine {
        id: "ethereal",
        name: "Ethereal",
        repo: "AndyGrant/Ethereal",
        out_name: "ethereal",
        description: "Classic open-source grandmaster-strength engine with clean positional style.",
    },
    CatalogEngine {
        id: "weiss",
        name: "Weiss",
        repo: "TerjeKir/weiss",
        out_name: "weiss",
        description: "Clean, fast open-source C engine ideal for mid-range hardware.",
    },
    CatalogEngine {
        id: "igel",
        name: "Igel",
        repo: "vshcherbyna/igel",
        out_name: "igel",
        description: "Aggressive open-source NNUE engine with strong tactical play.",
    },
    CatalogEngine {
        id: "seer",
        name: "Seer",
        repo: "connormcmonigle/seer-nnue",
        out_name: "seer",
        description: "Innovative open-source NNUE engine known for creative sacrifices.",
    },
    CatalogEngine {
        id: "clover",
        name: "Clover",
        repo: "lucametehau/CloverEngine",
        out_name: "clover",
        description: "Strong open-source NNUE engine written in C++ with fast search.",
    },
    CatalogEngine {
        id: "obsidian",
        name: "Obsidian",
        repo: "gab8192/Obsidian",
        out_name: "obsidian",
        description: "Top-tier open-source NNUE engine built for deep tactical accuracy.",
    },
    CatalogEngine {
        id: "patricia",
        name: "Patricia (Aggressive)",
        repo: "Adam-Kulju/Patricia",
        out_name: "patricia",
        description: "Fun, aggressive engine tuned for sacrifices and fierce king hunts.",
    },
    CatalogEngine {
        id: "rodent",
        name: "Rodent IV (Personalities)",
        repo: "nescitus/rodent-iv",
        out_name: "rodent",
        description: "Fun personality engine mimicking Tal, Morphy, and Anderssen attacking styles.",
    },
    CatalogEngine {
        id: "zahak",
        name: "Zahak",
        repo: "amanjpro/zahak",
        out_name: "zahak",
        description: "Dynamic, lively open-source attacking engine written in Go.",
    },
    CatalogEngine {
        id: "viridithas",
        name: "Viridithas",
        repo: "cosmobobak/viridithas",
        out_name: "viridithas",
        description: "Sharp, creative open-source Rust NNUE engine.",
    },
];

pub fn engine_description(choice: &EngineChoice) -> &'static str {
    match choice {
        EngineChoice::Lite => {
            "Built-in fast alpha-beta engine with PeSTO eval. Instant startup, zero downloads."
        }
        EngineChoice::Pro => {
            "Advanced built-in engine: Lazy SMP, Aspiration Windows, SEE pruning, King Safety & Mobility."
        }
        EngineChoice::Uci(p) => {
            let fname = p
                .file_name()
                .map(|s| s.to_string_lossy().to_lowercase())
                .unwrap_or_default();
            for entry in ENGINE_CATALOG {
                if fname.contains(entry.id) {
                    return entry.description;
                }
            }
            "External UCI chess engine."
        }
    }
}

/// Resolve the best `engines/` directory across cwd, exe folder, and repo root.
pub fn resolve_engines_dir(data_dir: &Path) -> PathBuf {
    let cwd_engines = PathBuf::from("engines");
    let exe_engines = data_dir.join("engines");
    let repo_engines = data_dir.parent().and_then(|p| p.parent()).map(|r| r.join("engines"));

    if cwd_engines.exists() && !find_local_engines(&cwd_engines).is_empty() {
        return cwd_engines;
    }
    if exe_engines.exists() && !find_local_engines(&exe_engines).is_empty() {
        return exe_engines;
    }
    if let Some(ref re) = repo_engines {
        if re.exists() && !find_local_engines(re).is_empty() {
            return re.clone();
        }
    }
    if PathBuf::from("assets").exists() || !data_dir.join("assets").exists() {
        cwd_engines
    } else {
        exe_engines
    }
}

/// Look for existing UCI executables inside the engines folder (up to 2 levels deep).
pub fn find_local_engines(engines_dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    collect_engines_recursive(engines_dir, 0, &mut out);
    out.sort();
    out
}

/// Verify on Windows that a PE executable matches the current CPU architecture.
#[cfg(windows)]
pub fn is_compatible_pe_bytes(bytes: &[u8]) -> bool {
    if bytes.len() < 0x40 || &bytes[0..2] != b"MZ" {
        return false;
    }
    let pe_off = u32::from_le_bytes([bytes[0x3c], bytes[0x3d], bytes[0x3e], bytes[0x3f]]) as usize;
    if pe_off + 6 > bytes.len() || &bytes[pe_off..pe_off + 4] != b"PE\0\0" {
        return false;
    }
    let machine = u16::from_le_bytes([bytes[pe_off + 4], bytes[pe_off + 5]]);
    if cfg!(target_arch = "x86_64") {
        machine == 0x8664 || machine == 0x014C
    } else if cfg!(target_arch = "aarch64") {
        machine == 0xAA64
    } else if cfg!(target_arch = "x86") {
        machine == 0x014C
    } else {
        true
    }
}

#[cfg(not(windows))]
pub fn is_compatible_pe_bytes(_bytes: &[u8]) -> bool {
    true
}

#[cfg(windows)]
pub fn is_compatible_pe_file(path: &Path) -> bool {
    use std::io::Read;
    let Ok(mut f) = std::fs::File::open(path) else { return false };
    let mut header = [0u8; 4096];
    let Ok(n) = f.read(&mut header) else { return false };
    is_compatible_pe_bytes(&header[..n])
}

#[cfg(not(windows))]
pub fn is_compatible_pe_file(_path: &Path) -> bool {
    true
}

fn collect_engines_recursive(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    if depth > 2 {
        return;
    }
    if let Ok(rd) = std::fs::read_dir(dir) {
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                collect_engines_recursive(&p, depth + 1, out);
                continue;
            }
            let is_exe = p
                .extension()
                .map(|x| x.eq_ignore_ascii_case("exe"))
                .unwrap_or(false)
                || (!cfg!(windows) && p.is_file() && p.extension().is_none());
            if is_exe && is_compatible_pe_file(&p) {
                out.push(p);
            }
        }
    }
}

fn pick_asset(assets: &[serde_json::Value], hw: &HardwareProfile) -> Option<(String, String)> {
    let os = if cfg!(windows) {
        "windows"
    } else if cfg!(target_os = "macos") {
        "macos"
    } else {
        "ubuntu"
    };
    let is_target_arm = cfg!(target_arch = "aarch64");
    let want_variant = hw.stockfish_variant();
    let mut candidates: Vec<(i32, String, String)> = Vec::new();
    for a in assets {
        let name = a.get("name").and_then(|v| v.as_str()).unwrap_or("").to_string();
        let url = a
            .get("browser_download_url")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let lname = name.to_lowercase();
        let is_win = lname.contains(os) || lname.contains("win64") || lname.contains("win");
        let is_other_os = lname.contains("linux")
            || lname.contains("ubuntu")
            || lname.contains("macos")
            || lname.contains("darwin")
            || lname.contains("android")
            || lname.contains("apple");
        if !is_win || is_other_os || url.is_empty() {
            continue;
        }
        if !(lname.ends_with(".zip") || lname.ends_with(".exe")) {
            continue;
        }
        // Strictly reject mismatched CPU architectures (prevents Windows Machine Type Mismatch).
        let mentions_arm = lname.contains("arm64")
            || lname.contains("aarch64")
            || lname.contains("armv8")
            || lname.contains("armv7")
            || lname.contains("arm");
        let mentions_x86 = lname.contains("x86-64")
            || lname.contains("x86_64")
            || lname.contains("x64")
            || lname.contains("amd64")
            || lname.contains("sse")
            || lname.contains("avx")
            || lname.contains("bmi2");
        if !is_target_arm && mentions_arm {
            continue;
        }
        if is_target_arm && mentions_x86 && !mentions_arm {
            continue;
        }
        let score = if lname.contains(&format!("{os}-{want_variant}.")) {
            100
        } else if !is_target_arm && hw.avx2 && lname.contains("avx2") {
            92
        } else if !is_target_arm && hw.sse41 && hw.popcnt && (lname.contains("sse41") || lname.contains("popcnt")) {
            85
        } else if lname.contains("universal") && (is_target_arm == mentions_arm) {
            80
        } else if (!is_target_arm && (lname.contains("x86-64") || lname.contains("x86_64") || lname.contains("x64")))
            || (is_target_arm && mentions_arm)
        {
            70
        } else {
            10
        };
        candidates.push((score, name, url));
    }
    candidates.sort_by(|a, b| b.0.cmp(&a.0));
    candidates.into_iter().next().map(|(_, n, u)| (n, u))
}

/// Download and install any catalog engine from GitHub Releases.
pub fn download_catalog_engine(
    entry: &CatalogEngine,
    engines_dir: &Path,
    hw: &HardwareProfile,
) -> Result<PathBuf, String> {
    std::fs::create_dir_all(engines_dir).map_err(|e| e.to_string())?;
    let api_url = format!("https://api.github.com/repos/{}/releases/latest", entry.repo);
    let json = net::get_string(&api_url, Some("application/vnd.github+json"))?;
    let v: serde_json::Value =
        serde_json::from_str(&json).map_err(|e| format!("Bad release JSON: {e}"))?;
    let tag_name = v
        .get("tag_name")
        .and_then(|t| t.as_str())
        .unwrap_or("")
        .to_string();
    let assets = v
        .get("assets")
        .and_then(|a| a.as_array())
        .cloned()
        .unwrap_or_default();
    let (name, url) =
        pick_asset(&assets, hw).ok_or_else(|| format!("No matching Windows build for {}", entry.name))?;
    let bytes = net::get_bytes(&url)?;

    let out_name = if cfg!(windows) {
        format!("{}.exe", entry.out_name)
    } else {
        entry.out_name.to_string()
    };
    let out = engines_dir.join(out_name);

    if name.to_lowercase().ends_with(".exe") {
        if !is_compatible_pe_bytes(&bytes) {
            return Err(format!("Downloaded {} does not match this PC's CPU architecture.", name));
        }
        std::fs::write(&out, bytes).map_err(|e| format!("Cannot write {}: {e}", out.display()))?;
        if !tag_name.is_empty() {
            crate::updater::record_engine_version(entry.id, &tag_name);
        }
        return Ok(out);
    }

    let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).map_err(|e| format!("Bad zip: {e}"))?;
    let mut best: Option<(usize, u64)> = None;
    for i in 0..zip.len() {
        let f = zip.by_index(i).map_err(|e| e.to_string())?;
        let n = f.name().to_lowercase();
        let looks_exe = if cfg!(windows) { n.ends_with(".exe") } else { !n.contains('.') };
        if looks_exe {
            let size = f.size();
            if best.map(|(_, s)| size > s).unwrap_or(true) {
                best = Some((i, size));
            }
        }
    }
    let (idx, _) = best.ok_or("No executable found inside archive")?;
    let mut f = zip.by_index(idx).map_err(|e| e.to_string())?;
    let mut data = Vec::with_capacity(f.size() as usize);
    f.read_to_end(&mut data).map_err(|e| e.to_string())?;
    if !is_compatible_pe_bytes(&data) {
        return Err(format!("Extracted executable in {} does not match this PC's CPU architecture.", name));
    }
    std::fs::write(&out, data).map_err(|e| format!("Cannot write {}: {e}", out.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&out, std::fs::Permissions::from_mode(0o755));
    }
    if !tag_name.is_empty() {
        crate::updater::record_engine_version(entry.id, &tag_name);
    }
    Ok(out)
}

pub fn download_stockfish(
    engines_dir: &Path,
    hw: &HardwareProfile,
    _progress: &dyn Fn(String),
) -> Result<PathBuf, String> {
    download_catalog_engine(&ENGINE_CATALOG[0], engines_dir, hw)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[cfg(all(windows, target_arch = "x86_64"))]
    fn pick_asset_rejects_arm64_and_picks_x86_64() {
        let assets = vec![
            serde_json::json!({
                "name": "stockfish-windows-arm64-universal.zip",
                "browser_download_url": "https://example.com/arm.zip"
            }),
            serde_json::json!({
                "name": "stockfish-windows-armv8-dotprod.zip",
                "browser_download_url": "https://example.com/armv8.zip"
            }),
            serde_json::json!({
                "name": "stockfish-windows-x86-64-avx2.zip",
                "browser_download_url": "https://example.com/x64.zip"
            }),
        ];
        let mut hw = HardwareProfile::detect();
        hw.avx2 = true;
        let picked = pick_asset(&assets, &hw).expect("should pick x86-64 build");
        assert!(picked.0.contains("x86-64"), "picked wrong arch: {}", picked.0);
    }

    #[test]
    #[cfg(all(windows, target_arch = "x86_64"))]
    fn pe_arch_validator_rejects_arm64_header() {
        let mut buf = vec![0u8; 0x80];
        buf[0..2].copy_from_slice(b"MZ");
        buf[0x3c..0x40].copy_from_slice(&0x40u32.to_le_bytes());
        buf[0x40..0x44].copy_from_slice(b"PE\0\0");
        buf[0x44..0x46].copy_from_slice(&0xAA64u16.to_le_bytes());
        assert!(!is_compatible_pe_bytes(&buf));

        buf[0x44..0x46].copy_from_slice(&0x8664u16.to_le_bytes());
        assert!(is_compatible_pe_bytes(&buf));
    }
}
