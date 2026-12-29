//! Persistent desktop session state: window geometry and last open game.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SessionState {
    pub window_size: Option<[f32; 2]>,
    pub window_pos: Option<[f32; 2]>,
    pub window_maximized: Option<bool>,
    pub last_pgn: Option<String>,
    pub last_ply: usize,
}

impl SessionState {
    fn path() -> PathBuf {
        PathBuf::from("assets/session_state.json")
    }

    pub fn load() -> Self {
        crate::fs_atomic::read_string_or_backup(&Self::path())
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn try_save(&self) -> Result<(), String> {
        let json = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        crate::fs_atomic::write_atomic_with_backup(&Self::path(), json.as_bytes(), true)
            .map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn session_state_round_trip() {
        let state = SessionState {
            window_size: Some([1280.0, 780.0]),
            window_pos: Some([120.0, 80.0]),
            window_maximized: Some(false),
            last_pgn: Some("1. e4 e5 2. Nf3 Nc6 *".into()),
            last_ply: 3,
        };
        let json = serde_json::to_string(&state).unwrap();
        let parsed: SessionState = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed, state);
    }
}
