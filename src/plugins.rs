//! Local plugin / theme / piece-set / sound-pack loader.
//!
//! Directory layout under `plugins/`:
//!   - `plugins/themes/*.json` (CustomBoardTheme JSON files)
//!   - `plugins/pieces/<set_name>/wK..bP.(svg|png)`
//!   - `plugins/sounds/<pack_name>/(Move|Capture|Notify).(mp3|wav|ogg)`

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CustomBoardTheme {
    pub name: String,
    pub light: [u8; 3],
    pub dark: [u8; 3],
    pub last_move_light: [u8; 3],
    pub last_move_dark: [u8; 3],
    pub coord_on_light: [u8; 3],
    pub coord_on_dark: [u8; 3],
}

#[derive(Clone, Debug, Default)]
pub struct PluginRegistry {
    pub themes: Vec<CustomBoardTheme>,
    pub piece_sets: Vec<String>,
    pub sound_packs: Vec<String>,
}

pub fn plugins_root() -> PathBuf {
    PathBuf::from("plugins")
}

pub fn ensure_plugin_dirs() {
    let root = plugins_root();
    let themes = root.join("themes");
    let pieces = root.join("pieces");
    let sounds = root.join("sounds");
    let _ = std::fs::create_dir_all(&themes);
    let _ = std::fs::create_dir_all(&pieces);
    let _ = std::fs::create_dir_all(&sounds);

    let readme = root.join("README.txt");
    if !readme.exists() {
        let text = "Rukh Local Plugins Folder\n\
\n\
1. Themes: drop JSON files in plugins/themes/*.json\n\
2. Pieces: create plugins/pieces/<SetName>/ containing wK..bP (.svg or .png)\n\
3. Sounds: create plugins/sounds/<PackName>/ containing Move, Capture, Notify (.mp3/.wav/.ogg)\n";
        let _ = std::fs::write(readme, text);
    }

    let has_any_theme = std::fs::read_dir(&themes)
        .ok()
        .map(|rd| {
            rd.flatten()
                .any(|e| e.path().extension().map(|x| x == "json").unwrap_or(false))
        })
        .unwrap_or(false);
    if !has_any_theme {
        let starter = CustomBoardTheme {
            name: "Emerald Gold".into(),
            light: [236, 233, 212],
            dark: [68, 124, 98],
            last_move_light: [242, 224, 132],
            last_move_dark: [182, 168, 66],
            coord_on_light: [68, 124, 98],
            coord_on_dark: [236, 233, 212],
        };
        let _ = save_custom_theme(&starter);
    }
}

pub fn scan_plugins() -> PluginRegistry {
    ensure_plugin_dirs();
    let root = plugins_root();
    let mut reg = PluginRegistry::default();

    if let Ok(rd) = std::fs::read_dir(root.join("themes")) {
        for e in rd.flatten() {
            let p = e.path();
            if p.extension().map(|x| x.eq_ignore_ascii_case("json")).unwrap_or(false) {
                if let Ok(raw) = std::fs::read_to_string(&p) {
                    if let Ok(t) = serde_json::from_str::<CustomBoardTheme>(&raw) {
                        if !t.name.trim().is_empty() {
                            reg.themes.push(t);
                        }
                    }
                }
            }
        }
    }
    reg.themes.sort_by(|a, b| a.name.cmp(&b.name));

    reg.piece_sets = list_subdirs(&root.join("pieces"));
    reg.sound_packs = list_subdirs(&root.join("sounds"));
    reg
}

fn list_subdirs(dir: &Path) -> Vec<String> {
    let mut out = Vec::new();
    if let Ok(rd) = std::fs::read_dir(dir) {
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                if let Some(name) = p.file_name().and_then(|s| s.to_str()) {
                    out.push(name.to_string());
                }
            }
        }
    }
    out.sort();
    out
}

pub fn save_custom_theme(theme: &CustomBoardTheme) -> Result<PathBuf, String> {
    let dir = plugins_root().join("themes");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let slug: String = theme
        .name
        .trim()
        .to_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect();
    let slug = if slug.is_empty() { "custom_theme".into() } else { slug };
    let path = dir.join(format!("{slug}.json"));
    let json = serde_json::to_string_pretty(theme).map_err(|e| e.to_string())?;
    crate::fs_atomic::write_atomic(&path, json.as_bytes())?;
    Ok(path)
}
