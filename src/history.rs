//! Persistent history of reviewed games with full review metadata.

use crate::game::GameRecord;
use crate::review::GameReview;
use serde::{Deserialize, Serialize};
use shakmaty::Color;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Clone, Serialize, Deserialize)]
pub struct SavedMoveEval {
    pub san: String,
    pub class_label: String,
    pub accuracy: f64,
    pub win_loss: f64,
    pub best_san: String,
    pub reason: String,
}

#[derive(Clone, Default, Serialize, Deserialize)]
pub struct SavedSideStats {
    pub accuracy: f64,
    pub acpl: f64,
    pub est_rating: u32,
    pub brilliant: usize,
    pub great: usize,
    pub best: usize,
    pub excellent: usize,
    pub good: usize,
    pub book: usize,
    pub inaccuracy: usize,
    pub mistake: usize,
    pub miss: usize,
    pub blunder: usize,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct ReviewedGameEntry {
    pub id: u64,
    pub date: String,
    pub white: String,
    pub black: String,
    pub result: String,
    pub engine: String,
    pub opening: String,
    pub white_stats: SavedSideStats,
    pub black_stats: SavedSideStats,
    pub pgn: String,
    pub moves: Vec<SavedMoveEval>,
}

#[derive(Clone, Default, Serialize, Deserialize)]
pub struct ReviewHistory {
    pub entries: Vec<ReviewedGameEntry>,
}

impl ReviewHistory {
    fn path() -> PathBuf {
        PathBuf::from("assets/review_history.json")
    }

    pub fn load() -> Self {
        std::fs::read_to_string(Self::path())
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) {
        if let Some(p) = Self::path().parent() {
            let _ = std::fs::create_dir_all(p);
        }
        if let Ok(json) = serde_json::to_string_pretty(self) {
            let _ = std::fs::write(Self::path(), json);
        }
    }

    pub fn record(&mut self, game: &GameRecord, review: &GameReview, engine_label: &str) {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let date = game
            .headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case("Date"))
            .map(|(_, v)| v.clone())
            .unwrap_or_else(|| "Unknown".into());
        let opening = review
            .opening_name
            .clone()
            .unwrap_or_default();

        let mut moves = Vec::with_capacity(game.sans.len());
        for (i, san) in game.sans.iter().enumerate() {
            if let Some(Some(ev)) = review.moves.get(i) {
                moves.push(SavedMoveEval {
                    san: san.clone(),
                    class_label: ev.class.label().to_string(),
                    accuracy: ev.accuracy,
                    win_loss: ev.win_loss,
                    best_san: ev.best_san.clone(),
                    reason: ev.reason.clone(),
                });
            }
        }

        let w = &review.white;
        let b = &review.black;
        let entry = ReviewedGameEntry {
            id: now,
            date,
            white: game.player(Color::White),
            black: game.player(Color::Black),
            result: game.result(),
            engine: engine_label.to_string(),
            opening,
            white_stats: SavedSideStats {
                accuracy: w.accuracy,
                acpl: w.acpl,
                est_rating: w.est_rating,
                brilliant: w.brilliant,
                great: w.great,
                best: w.best,
                excellent: w.excellent,
                good: w.good,
                book: w.book,
                inaccuracy: w.inaccuracy,
                mistake: w.mistake,
                miss: w.miss,
                blunder: w.blunder,
            },
            black_stats: SavedSideStats {
                accuracy: b.accuracy,
                acpl: b.acpl,
                est_rating: b.est_rating,
                brilliant: b.brilliant,
                great: b.great,
                best: b.best,
                excellent: b.excellent,
                good: b.good,
                book: b.book,
                inaccuracy: b.inaccuracy,
                mistake: b.mistake,
                miss: b.miss,
                blunder: b.blunder,
            },
            pgn: game.to_pgn(),
            moves,
        };

        self.entries.insert(0, entry);
        if self.entries.len() > 200 {
            self.entries.truncate(200);
        }
        self.save();
    }

    pub fn remove_by_id(&mut self, id: u64) {
        self.entries.retain(|e| e.id != id);
        self.save();
    }
}
