//! Persistent history of reviewed games with full review metadata.

use crate::game::GameRecord;
use crate::openings::OpeningBook;
use crate::review::{GameReview, MoveClass, MoveEval};
use serde::{Deserialize, Serialize};
use shakmaty::san::San;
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
    #[serde(default)]
    pub sharpness: f64,
    #[serde(default)]
    pub time_spent: Option<f32>,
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
    #[serde(default)]
    pub forced: usize,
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
    #[serde(default)]
    pub time_control: String,
    #[serde(default)]
    pub utc_time: String,
    #[serde(default)]
    pub depth: u32,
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
        crate::fs_atomic::read_string_or_backup(&Self::path())
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn try_save(&self) -> Result<(), String> {
        let json = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        crate::fs_atomic::write_atomic_with_backup(&Self::path(), json.as_bytes(), true)
            .map_err(|e| e.to_string())
    }

    pub fn save(&self) {
        if let Err(e) = self.try_save() {
            eprintln!("history save error: {e}");
        }
    }

    pub fn record(&mut self, game: &GameRecord, review: &GameReview, engine_label: &str) {
        self.record_with_depth(game, review, engine_label, 0);
    }

    pub fn record_with_depth(&mut self, game: &GameRecord, review: &GameReview, engine_label: &str, depth: u32) {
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
                    sharpness: ev.sharpness,
                    time_spent: ev.time_spent,
                });
            }
        }
        let time_control = game.header("TimeControl").unwrap_or("").to_string();
        let utc_time = game
            .header("UTCTime")
            .or_else(|| game.header("StartTime"))
            .unwrap_or("")
            .to_string();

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
                forced: w.forced,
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
                forced: b.forced,
                inaccuracy: b.inaccuracy,
                mistake: b.mistake,
                miss: b.miss,
                blunder: b.blunder,
            },
            pgn: game.to_pgn(),
            moves,
            time_control,
            utc_time,
            depth,
        };

        self.entries.insert(0, entry);
        if self.entries.len() > 200 {
            self.entries.truncate(200);
        }
        self.save();
    }

    /// Find a game in review history matching White, Black, move count, and date.
    pub fn find_reviewed_game(&self, game: &GameRecord) -> Option<(usize, &ReviewedGameEntry)> {
        let w = game.player(Color::White);
        let b = game.player(Color::Black);
        let date = game.header("Date").unwrap_or("").trim();
        let plies = game.len();
        self.entries.iter().enumerate().find(|(_, e)| {
            e.white.eq_ignore_ascii_case(&w)
                && e.black.eq_ignore_ascii_case(&b)
                && e.moves.len() == plies
                && (e.date == date || date.is_empty() || e.date.is_empty())
        })
    }

    /// Returns true if `game` has already been reviewed and saved in History.
    pub fn is_game_reviewed(&self, game: &GameRecord) -> bool {
        self.find_reviewed_game(game).is_some()
    }

    pub fn remove_by_id(&mut self, id: u64) {
        self.entries.retain(|e| e.id != id);
        self.save();
    }
}

impl ReviewedGameEntry {
    pub fn to_game_review(&self, game: &GameRecord, book: &OpeningBook) -> GameReview {
        let mut rev = GameReview::empty(game.len());
        let (opening, last_book) = book.detect_game(&game.hashes);
        if let Some(op) = opening {
            rev.opening_eco = Some(op.eco);
            rev.opening_name = Some(op.name);
        } else if !self.opening.is_empty() {
            rev.opening_name = Some(self.opening.clone());
        }
        rev.last_book_ply = last_book;

        rev.white.accuracy = self.white_stats.accuracy;
        rev.white.acpl = self.white_stats.acpl;
        rev.white.est_rating = self.white_stats.est_rating;
        rev.white.brilliant = self.white_stats.brilliant;
        rev.white.great = self.white_stats.great;
        rev.white.best = self.white_stats.best;
        rev.white.excellent = self.white_stats.excellent;
        rev.white.good = self.white_stats.good;
        rev.white.book = self.white_stats.book;
        rev.white.forced = self.white_stats.forced;
        rev.white.inaccuracy = self.white_stats.inaccuracy;
        rev.white.mistake = self.white_stats.mistake;
        rev.white.miss = self.white_stats.miss;
        rev.white.blunder = self.white_stats.blunder;

        rev.black.accuracy = self.black_stats.accuracy;
        rev.black.acpl = self.black_stats.acpl;
        rev.black.est_rating = self.black_stats.est_rating;
        rev.black.brilliant = self.black_stats.brilliant;
        rev.black.great = self.black_stats.great;
        rev.black.best = self.black_stats.best;
        rev.black.excellent = self.black_stats.excellent;
        rev.black.good = self.black_stats.good;
        rev.black.book = self.black_stats.book;
        rev.black.forced = self.black_stats.forced;
        rev.black.inaccuracy = self.black_stats.inaccuracy;
        rev.black.mistake = self.black_stats.mistake;
        rev.black.miss = self.black_stats.miss;
        rev.black.blunder = self.black_stats.blunder;

        let mut upgraded_any = false;
        let mut last_declined_sac: [Option<(usize, shakmaty::Square)>; 2] = [None; 2];
        for (i, saved) in self.moves.iter().enumerate().take(game.len()) {
            let side_idx = i % 2;
            let best_move = if !saved.best_san.trim().is_empty() {
                San::from_ascii(saved.best_san.trim().as_bytes())
                    .ok()
                    .and_then(|s| s.to_move(&game.positions[i]).ok())
            } else {
                None
            };
            let mut class = MoveClass::from_label(&saved.class_label);
            let mut reason = saved.reason.clone();
            let mut repeated_sac = false;
            if let Some((prev_ply, prev_sq)) = last_declined_sac[side_idx] {
                let opp_captured_prev = i > 0
                    && game.moves[i - 1].capture().is_some()
                    && game.moves[i - 1].to() == prev_sq;
                if opp_captured_prev || i > prev_ply + 6 {
                    last_declined_sac[side_idx] = None;
                } else if i == prev_ply + 2 && game.moves[i].from() == Some(prev_sq) {
                    repeated_sac = true;
                    last_declined_sac[side_idx] = Some((i, game.moves[i].to()));
                }
            }
            if matches!(class, MoveClass::Best | MoveClass::Great)
                && saved.win_loss <= 0.8
                && saved.sharpness >= 10.0
            {
                let played = &game.moves[i];
                let played_cap_val = played
                    .capture()
                    .map(|r| crate::engine::eval::PIECE_VALUE[crate::engine::eval::role_index(r)])
                    .unwrap_or(0);
                let played_piece_val = crate::engine::eval::PIECE_VALUE
                    [crate::engine::eval::role_index(played.role())];
                let is_simple_recapture = i > 0
                    && game.moves[i - 1].capture().is_some()
                    && played.capture().is_some()
                    && played.to() == game.moves[i - 1].to()
                    && played_cap_val >= played_piece_val - 100;
                let pv_end = (i + 5).min(game.moves.len());
                let pv_after = &game.moves[i + 1..pv_end];
                if let Some(sac) = crate::engine::see::detect_sacrifice(
                    &game.positions[i],
                    &game.positions[i + 1],
                    played,
                    pv_after,
                ) {
                    let same_hanging_sq = last_declined_sac[side_idx]
                        .is_some_and(|(_, prev_sq)| sac.sac_square == Some(prev_sq));
                    let allow_recapture = !is_simple_recapture || sac.is_indirect;
                    let exchange_ok = !sac.is_exchange_sac || sac.value_lost >= 120;
                    if !repeated_sac
                        && !same_hanging_sq
                        && allow_recapture
                        && sac.role != shakmaty::Role::Pawn
                        && exchange_ok
                    {
                        class = MoveClass::Brilliant;
                        reason = format!("{:?} sacrifice maintaining strong advantage", sac.role);
                        upgraded_any = true;
                        if let Some(sq) = sac.sac_square {
                            last_declined_sac[side_idx] = Some((i, sq));
                        }
                    }
                }
            }
            rev.moves[i] = Some(MoveEval {
                class,
                accuracy: saved.accuracy,
                win_loss: saved.win_loss,
                ep_before: 0.5,
                ep_after: (0.5 - saved.win_loss / 100.0).clamp(0.0, 1.0),
                ep_loss: (saved.win_loss / 100.0).clamp(0.0, 1.0),
                sharpness: saved.sharpness,
                best_move,
                best_san: saved.best_san.clone(),
                reason,
                time_spent: saved.time_spent,
                under_time_pressure: false,
            });
        }
        if upgraded_any {
            rev.white.brilliant = 0;
            rev.white.great = 0;
            rev.white.best = 0;
            rev.white.excellent = 0;
            rev.white.good = 0;
            rev.white.book = 0;
            rev.white.forced = 0;
            rev.white.inaccuracy = 0;
            rev.white.mistake = 0;
            rev.white.miss = 0;
            rev.white.blunder = 0;
            rev.black.brilliant = 0;
            rev.black.great = 0;
            rev.black.best = 0;
            rev.black.excellent = 0;
            rev.black.good = 0;
            rev.black.book = 0;
            rev.black.forced = 0;
            rev.black.inaccuracy = 0;
            rev.black.mistake = 0;
            rev.black.miss = 0;
            rev.black.blunder = 0;
            for (i, mv_opt) in rev.moves.iter().enumerate() {
                if let Some(mv) = mv_opt {
                    let s = if i % 2 == 0 { &mut rev.white } else { &mut rev.black };
                    match mv.class {
                        MoveClass::Brilliant => s.brilliant += 1,
                        MoveClass::Great => s.great += 1,
                        MoveClass::Best => s.best += 1,
                        MoveClass::Forced => s.forced += 1,
                        MoveClass::Excellent => s.excellent += 1,
                        MoveClass::Good => s.good += 1,
                        MoveClass::Book => s.book += 1,
                        MoveClass::Inaccuracy => s.inaccuracy += 1,
                        MoveClass::Mistake => s.mistake += 1,
                        MoveClass::Miss => s.miss += 1,
                        MoveClass::Blunder => s.blunder += 1,
                    }
                }
            }
        }
        rev
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::GameSource;
    use crate::pgn::parse_pgn;

    #[test]
    fn to_game_review_restores_stats_classes_and_best_move() {
        let pgn = "[Event \"Test\"]\n[White \"A\"]\n[Black \"B\"]\n[Result \"*\"]\n\n1. e4 e5 2. Nf3 *";
        let parsed = parse_pgn(pgn);
        let game = GameRecord::from_pgn(&parsed[0], GameSource::Pgn).unwrap();
        let entry = ReviewedGameEntry {
            id: 1,
            date: "2026.01.01".into(),
            white: "A".into(),
            black: "B".into(),
            result: "*".into(),
            engine: "Stockfish".into(),
            opening: "King's Pawn".into(),
            white_stats: SavedSideStats {
                accuracy: 91.5,
                acpl: 18.0,
                est_rating: 2100,
                brilliant: 1,
                best: 1,
                ..Default::default()
            },
            black_stats: SavedSideStats {
                accuracy: 72.0,
                acpl: 45.0,
                est_rating: 1450,
                blunder: 1,
                ..Default::default()
            },
            pgn: game.to_pgn(),
            moves: vec![
                SavedMoveEval {
                    san: "e4".into(),
                    class_label: "Book".into(),
                    accuracy: 100.0,
                    win_loss: 0.0,
                    best_san: "e4".into(),
                    reason: "Theory".into(),
                    sharpness: 0.0,
                    time_spent: Some(1.0),
                },
                SavedMoveEval {
                    san: "e5".into(),
                    class_label: "Fatal".into(),
                    accuracy: 25.0,
                    win_loss: 22.0,
                    best_san: "c5".into(),
                    reason: "Drops center".into(),
                    sharpness: 10.0,
                    time_spent: Some(2.5),
                },
                SavedMoveEval {
                    san: "Nf3".into(),
                    class_label: "Sacrifice".into(),
                    accuracy: 99.0,
                    win_loss: 0.2,
                    best_san: "Nf3".into(),
                    reason: "Strong".into(),
                    sharpness: 12.0,
                    time_spent: None,
                },
            ],
            time_control: String::new(),
            utc_time: String::new(),
            depth: 14,
        };

        let rev = entry.to_game_review(&game, &OpeningBook::default());
        assert_eq!(rev.white.accuracy, 91.5);
        assert_eq!(rev.black.accuracy, 72.0);
        assert_eq!(rev.white.est_rating, 2100);
        assert_eq!(rev.opening_name.as_deref(), Some("King's Pawn"));
        assert_eq!(rev.moves[0].as_ref().unwrap().class, MoveClass::Book);
        assert_eq!(rev.moves[1].as_ref().unwrap().class, MoveClass::Blunder);
        assert!(rev.moves[1].as_ref().unwrap().best_move.is_some());
        assert_eq!(rev.moves[2].as_ref().unwrap().class, MoveClass::Brilliant);
    }
}
