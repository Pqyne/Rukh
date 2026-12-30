//! Unified persistent application settings stored in `assets/app_settings.json`.

use crate::accessibility::ColorblindMode;
use crate::i18n::Lang;
use crate::review::ClassificationConfig;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ReviewPreset {
    Fast,
    #[default]
    Balanced,
    Deep,
    Custom,
}

impl ReviewPreset {
    pub const ALL: &'static [ReviewPreset] = &[
        ReviewPreset::Fast,
        ReviewPreset::Balanced,
        ReviewPreset::Deep,
        ReviewPreset::Custom,
    ];

    pub fn label(self) -> &'static str {
        match self {
            ReviewPreset::Fast => "Fast (180ms, d12, PV2)",
            ReviewPreset::Balanced => "Balanced (420ms, d15)",
            ReviewPreset::Deep => "Deep (3000ms, d20)",
            ReviewPreset::Custom => "Custom",
        }
    }

    pub fn params(self, fallback_depth: u32) -> (u32, u64, usize) {
        match self {
            ReviewPreset::Fast => (12, 180, 2),
            ReviewPreset::Balanced => (15, 420, 2),
            ReviewPreset::Deep => (20, 3000, 3),
            ReviewPreset::Custom => {
                let ms = match fallback_depth {
                    0..=12 => 1000,
                    13..=16 => 2500,
                    17..=19 => 5000,
                    20..=22 => 9000,
                    _ => 15000,
                };
                let mpv = if fallback_depth >= 18 { 3 } else { 2 };
                (fallback_depth, ms, mpv)
            }
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct UciEngineConfig {
    pub threads: usize,
    pub hash_mb: usize,
    pub contempt: i32,
    pub use_contempt: bool,
    pub ponder: bool,
    pub syzygy_path: String,
    pub limit_strength: bool,
    pub uci_elo: u32,
    pub custom_options: Vec<(String, String)>,
}

impl Default for UciEngineConfig {
    fn default() -> Self {
        UciEngineConfig {
            threads: 2,
            hash_mb: 256,
            contempt: 0,
            use_contempt: false,
            ponder: false,
            syzygy_path: String::new(),
            limit_strength: false,
            uci_elo: 1800,
            custom_options: Vec::new(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct AppSettings {
    pub language: Lang,
    pub ui_scale: f32,
    pub light_mode: bool,
    pub reduced_motion: bool,
    pub theme_name: String,
    pub piece_set: String,
    pub sound_pack: String,
    pub sound_enabled: bool,
    pub hold_and_release: bool,
    pub allow_premove: bool,
    pub allow_multipremove: bool,
    pub colorblind: ColorblindMode,
    pub tts_enabled: bool,
    pub tts_rate: i32,
    pub start_on_startup: bool,
    pub allow_internet: bool,
    pub internet_prompt_dismissed: bool,
    pub auto_check_updates: bool,
    pub syzygy_online: bool,
    pub review_preset: ReviewPreset,
    pub review_depth: u32,
    pub review_workers: usize,
    pub multipv: usize,
    pub show_secondary_arrows: bool,
    pub classification_version: u32,
    pub classification: ClassificationConfig,
    pub uci_configs: HashMap<String, UciEngineConfig>,
}

impl Default for AppSettings {
    fn default() -> Self {
        AppSettings {
            language: Lang::En,
            ui_scale: 0.0,
            light_mode: false,
            reduced_motion: false,
            theme_name: "Green".into(),
            piece_set: "cburnett".into(),
            sound_pack: "standard".into(),
            sound_enabled: true,
            hold_and_release: true,
            allow_premove: true,
            allow_multipremove: false,
            colorblind: ColorblindMode::None,
            tts_enabled: false,
            tts_rate: 0,
            start_on_startup: false,
            allow_internet: false,
            internet_prompt_dismissed: false,
            auto_check_updates: false,
            syzygy_online: true,
            review_preset: ReviewPreset::Balanced,
            review_depth: 15,
            review_workers: 2,
            multipv: 3,
            show_secondary_arrows: false,
            classification_version: 4,
            classification: ClassificationConfig::expected_points(),
            uci_configs: HashMap::new(),
        }
    }
}

impl AppSettings {
    fn path() -> PathBuf {
        PathBuf::from("assets/app_settings.json")
    }

    pub fn load() -> Self {
        let Some(text) = crate::fs_atomic::read_string_or_backup(&Self::path()) else {
            let s = Self::default();
            crate::net::set_net_allowed(s.allow_internet);
            return s;
        };
        let Ok(val) = serde_json::from_str::<serde_json::Value>(&text) else {
            let s = Self::default();
            crate::net::set_net_allowed(s.allow_internet);
            return s;
        };
        let raw_ver = val
            .get("classification_version")
            .and_then(|x| x.as_u64())
            .unwrap_or(0) as u32;
        let mut s: AppSettings = serde_json::from_value(val).unwrap_or_default();
        if raw_ver < 4 || s.classification_version < 4 {
            s.classification = ClassificationConfig::expected_points();
            s.classification_version = 4;
            if s.review_preset == ReviewPreset::Balanced {
                s.review_depth = 15;
            }
            s.save();
        }
        crate::net::set_net_allowed(s.allow_internet);
        s
    }

    pub fn try_save(&self) -> Result<(), String> {
        crate::net::set_net_allowed(self.allow_internet);
        let json = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        crate::fs_atomic::write_atomic_with_backup(&Self::path(), json.as_bytes(), true)
            .map_err(|e| e.to_string())
    }

    pub fn save(&self) {
        if let Err(e) = self.try_save() {
            eprintln!("settings save error: {e}");
        }
    }

    pub fn uci_for(&mut self, key: &str, default_threads: usize, default_hash: usize) -> &mut UciEngineConfig {
        self.uci_configs.entry(key.to_string()).or_insert_with(|| UciEngineConfig {
            threads: default_threads,
            hash_mb: default_hash,
            ..Default::default()
        })
    }
}
