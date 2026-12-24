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
        description: "Strong open-source UCI engine with clean, accurate positional evaluation.",
    },
    CatalogEngine {
        id: "weiss",
        name: "Weiss",
        repo: "TerjeKir/weiss",
        out_name: "weiss",
        description: "Compact, fast open-source UCI engine written in C.",
    },
    CatalogEngine {
        id: "alexandria",
        name: "Alexandria",
        repo: "PGG106/Alexandria",
        out_name: "alexandria",
        description: "Modern open-source NNUE engine with strong tactical search.",
    },
    CatalogEngine {
        id: "stormphrax",
        name: "Stormphrax",
        repo: "Ciekce/Stormphrax",
        out_name: "stormphrax",
        description: "Fast C++ open-source NNUE engine with rapid development.",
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

/// Look for an existing UCI executable inside the engines folder.
pub fn find_local_engines(engines_dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Ok(rd) = std::fs::read_dir(engines_dir) {
        for e in rd.flatten() {
            let p = e.path();
            let is_exe = p
                .extension()
                .map(|x| x.eq_ignore_ascii_case("exe"))
                .unwrap_or(false)
                || (!cfg!(windows) && p.is_file() && p.extension().is_none());
            if is_exe {
                out.push(p);
            }
        }
    }
    out.sort();
    out
}

fn pick_asset(assets: &[serde_json::Value], hw: &HardwareProfile) -> Option<(String, String)> {
    let os = if cfg!(windows) {
        "windows"
    } else if cfg!(target_os = "macos") {
        "macos"
    } else {
        "ubuntu"
    };
    let arch = if cfg!(target_arch = "aarch64") { "arm64" } else { "x86-64" };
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
        if !is_win || url.is_empty() {
            continue;
        }
        if !(lname.ends_with(".zip") || lname.ends_with(".exe")) {
            continue;
        }
        // Reject binaries built for the wrong CPU architecture (prevents "Machine Type Mismatch").
        let is_arm_asset = lname.contains("arm64") || lname.contains("armv8") || lname.contains("aarch64");
        if cfg!(target_arch = "aarch64") {
            if !is_arm_asset && !lname.contains("universal") {
                continue;
            }
        } else if is_arm_asset {
            continue;
        }
        let score = if lname.contains(&format!("{os}-{want_variant}.")) {
            100
        } else if lname.contains("universal") {
            90
        } else if lname.contains(arch) || lname.contains("x86_64") || lname.contains("x64") {
            if hw.avx2 && lname.contains("avx2") {
                80
            } else if hw.sse41 && hw.popcnt && (lname.contains("sse41") || lname.contains("popcnt")) {
                70
            } else {
                50
            }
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
        std::fs::write(&out, bytes).map_err(|e| format!("Cannot write {}: {e}", out.display()))?;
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
    std::fs::write(&out, data).map_err(|e| format!("Cannot write {}: {e}", out.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&out, std::fs::Permissions::from_mode(0o755));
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
