//! Training system: persistent puzzle bank, automatic extraction of puzzles
//! from reviewed game mistakes & only-moves, verified starter tactics, and
//! decision-speed drill records.

use crate::engine::uci::move_to_uci;
use crate::engine::Score;
use crate::game::GameRecord;
use crate::review::{GameReview, MoveClass};
use serde::{Deserialize, Serialize};
use shakmaty::fen::Fen;
use shakmaty::{CastlingMode, Chess, Color, EnPassantMode, Position};
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PuzzleCategory {
    MyMistake,
    MissedWin,
    MissedMate,
    OnlyMove,
    ClassicTactic,
}

impl PuzzleCategory {
    pub fn label(self) -> &'static str {
        match self {
            PuzzleCategory::MyMistake => "My Mistake",
            PuzzleCategory::MissedWin => "Missed Win",
            PuzzleCategory::MissedMate => "Missed Mate",
            PuzzleCategory::OnlyMove => "Only Move",
            PuzzleCategory::ClassicTactic => "Classic Tactic",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ChessPuzzle {
    pub id: String,
    pub fen: String,
    pub solution_uci: Vec<String>,
    pub category: PuzzleCategory,
    pub source_label: String,
    pub played_bad_san: Option<String>,
    pub explanation: String,
    pub rating_est: u32,
    #[serde(default)]
    pub solved: bool,
    #[serde(default)]
    pub attempts: u32,
    #[serde(default)]
    pub solved_count: u32,
}

impl ChessPuzzle {
    pub fn start_position(&self) -> Option<Chess> {
        Fen::from_ascii(self.fen.trim().as_bytes())
            .ok()?
            .into_position(CastlingMode::Standard)
            .ok()
    }

    pub fn solver_color(&self) -> Color {
        self.start_position().map(|p| p.turn()).unwrap_or(Color::White)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SpeedDrillRecord {
    pub timestamp: u64,
    pub time_limit_s: u32,
    pub total: usize,
    pub correct: usize,
    pub avg_time_s: f32,
    pub fastest_s: f32,
    pub grade: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct PuzzleBank {
    pub puzzles: Vec<ChessPuzzle>,
    pub speed_records: Vec<SpeedDrillRecord>,
    pub streak: u32,
    pub best_streak: u32,
    pub puzzle_rating: u32,
}

impl PuzzleBank {
    fn path() -> PathBuf {
        PathBuf::from("assets/puzzle_bank.json")
    }

    pub fn load() -> Self {
        let mut bank: PuzzleBank = std::fs::read_to_string(Self::path())
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        if bank.puzzle_rating == 0 {
            bank.puzzle_rating = 1200;
        }
        if bank.puzzles.is_empty() {
            bank.puzzles = builtin_starter_puzzles();
            bank.save();
        }
        bank
    }

    pub fn try_save(&self) -> Result<(), String> {
        let json = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        crate::fs_atomic::write_atomic_with_backup(&Self::path(), json.as_bytes(), true)
            .map_err(|e| e.to_string())
    }

    pub fn save(&self) {
        if let Err(e) = self.try_save() {
            eprintln!("puzzle bank save error: {e}");
        }
    }

    pub fn add_unique(&mut self, incoming: Vec<ChessPuzzle>) -> usize {
        let mut added = 0usize;
        for pz in incoming {
            if !self.puzzles.iter().any(|e| e.id == pz.id || e.fen == pz.fen) {
                self.puzzles.push(pz);
                added += 1;
            }
        }
        if added > 0 {
            if self.puzzles.len() > 500 {
                let excess = self.puzzles.len() - 500;
                self.puzzles.drain(0..excess);
            }
            self.save();
        }
        added
    }

    /// Marks a puzzle as solved after the user already incurred a failure penalty on this attempt.
    pub fn mark_solved_after_retry(&mut self, puzzle_id: &str) {
        if let Some(p) = self.puzzles.iter_mut().find(|p| p.id == puzzle_id) {
            if !p.solved {
                p.solved = true;
            }
            p.solved_count += 1;
            self.save();
        }
    }

    pub fn record_attempt(&mut self, puzzle_id: &str, success: bool, used_hint: bool) {
        let mut target_rating = 1200u32;
        if let Some(p) = self.puzzles.iter_mut().find(|p| p.id == puzzle_id) {
            p.attempts += 1;
            target_rating = p.rating_est;
            if success {
                p.solved = true;
                p.solved_count += 1;
            }
        }
        if success && !used_hint {
            self.streak += 1;
            if self.streak > self.best_streak {
                self.best_streak = self.streak;
            }
            let delta = ((target_rating as i32 - self.puzzle_rating as i32) / 25 + 12).clamp(4, 28);
            self.puzzle_rating = (self.puzzle_rating as i32 + delta).clamp(600, 2800) as u32;
        } else if !success {
            self.streak = 0;
            let delta = ((self.puzzle_rating as i32 - target_rating as i32) / 25 + 10).clamp(4, 24);
            self.puzzle_rating = (self.puzzle_rating as i32 - delta).clamp(600, 2800) as u32;
        }
        self.save();
    }

    pub fn record_speed_drill(&mut self, time_limit_s: u32, total: usize, correct: usize, times: &[f32]) {
        let acc = if total > 0 { correct as f32 / total as f32 } else { 0.0 };
        let avg_time_s = if times.is_empty() {
            0.0
        } else {
            times.iter().sum::<f32>() / times.len() as f32
        };
        let fastest_s = times
            .iter()
            .copied()
            .fold(f32::INFINITY, f32::min);
        let fastest_s = if fastest_s.is_finite() { fastest_s } else { 0.0 };
        let grade = if acc >= 0.90 {
            "S"
        } else if acc >= 0.80 {
            "A"
        } else if acc >= 0.65 {
            "B"
        } else if acc >= 0.50 {
            "C"
        } else {
            "D"
        }
        .to_string();
        let ts = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        self.speed_records.insert(
            0,
            SpeedDrillRecord {
                timestamp: ts,
                time_limit_s,
                total,
                correct,
                avg_time_s,
                fastest_s,
                grade,
            },
        );
        self.speed_records.truncate(30);
        self.save();
    }
}

/// Extract interactive multi-move puzzles from a reviewed game.
pub fn extract_puzzles_from_review(
    game: &GameRecord,
    review: &GameReview,
    target_player: Option<&str>,
    max_count: usize,
) -> Vec<ChessPuzzle> {
    let target_lower = target_player.map(|s| s.trim().to_lowercase()).filter(|s| !s.is_empty());
    let w_name = game.player(Color::White);
    let b_name = game.player(Color::Black);
    let mut candidates: Vec<(f64, ChessPuzzle)> = Vec::new();

    for i in 0..game.len().min(review.moves.len()) {
        let Some(ev) = review.moves[i].as_ref() else { continue };
        let Some(before_lines) = review.positions.get(i).and_then(|o| o.as_ref()) else { continue };
        let Some(best_line) = before_lines.first() else { continue };
        if best_line.pv.is_empty() {
            continue;
        }
        let mover = game.positions[i].turn();
        let mover_name = if mover == Color::White { &w_name } else { &b_name };
        let opp_name = if mover == Color::White { &b_name } else { &w_name };
        if let Some(ref tl) = target_lower {
            if mover_name.trim().to_lowercase() != *tl {
                continue;
            }
        }

        let after_line = review
            .positions
            .get(i + 1)
            .and_then(|o| o.as_ref())
            .and_then(|lines| lines.first());
        let delivered_mate = game
            .positions
            .get(i + 1)
            .map(|p| p.is_checkmate())
            .unwrap_or(false)
            || matches!(after_line.map(|l| l.score), Some(Score::Mate(0)));
        let forces_mate = delivered_mate
            || matches!(after_line.map(|l| l.score), Some(Score::Mate(n)) if n <= 0);

        let is_missed_mate = matches!(best_line.score, Score::Mate(n) if n > 0)
            && !forces_mate
            && ev.class.is_bad();
        let is_only_move = !matches!(ev.class, MoveClass::Book | MoveClass::Forced)
            && (ev.sharpness >= 14.0 || ev.class == MoveClass::Great)
            && (ev.class == MoveClass::Great || ev.class.is_bad());
        let is_bad = matches!(ev.class, MoveClass::Blunder | MoveClass::Mistake | MoveClass::Miss);

        let category = if is_missed_mate {
            PuzzleCategory::MissedMate
        } else if ev.class == MoveClass::Miss {
            PuzzleCategory::MissedWin
        } else if is_only_move && !is_bad {
            PuzzleCategory::OnlyMove
        } else if is_bad {
            PuzzleCategory::MyMistake
        } else {
            continue;
        };

        // Keep up to 3 plies (player -> opponent -> player) so the user can play the tactical sequence.
        let mut pv_uci = Vec::new();
        let mut sim = game.positions[i].clone();
        for mv in best_line.pv.iter().take(3) {
            if !sim.is_legal(mv) {
                break;
            }
            pv_uci.push(move_to_uci(mv));
            sim.play_unchecked(mv);
        }
        // Prefer odd ply count so the sequence ends on the solver's move.
        if pv_uci.len() == 2 {
            pv_uci.truncate(1);
        }
        if pv_uci.is_empty() {
            continue;
        }

        let fen = Fen::from_position(game.positions[i].clone(), EnPassantMode::Legal).to_string();
        let played_san = game.sans.get(i).cloned().unwrap_or_default();
        let move_no = i / 2 + 1;
        let source_label = format!("vs {opp_name} (move {move_no})");
        let explanation = if category == PuzzleCategory::OnlyMove {
            format!(
                "Critical position against {opp_name}. {} was the only move keeping control (alternatives drop {:.0}%).",
                ev.best_san, ev.sharpness
            )
        } else {
            format!(
                "In your game vs {opp_name}, you played {played_san} ({}). Best was {} — {}",
                ev.class.label(),
                ev.best_san,
                ev.reason
            )
        };
        let rating_est = match category {
            PuzzleCategory::MissedMate => 1450,
            PuzzleCategory::OnlyMove => (1350.0 + ev.sharpness * 12.0).clamp(1100.0, 2200.0) as u32,
            PuzzleCategory::MissedWin => 1350,
            _ => (1150.0 + ev.win_loss * 10.0).clamp(900.0, 2000.0) as u32,
        };
        let priority = match category {
            PuzzleCategory::MissedMate => 100.0 + ev.win_loss,
            PuzzleCategory::OnlyMove => 60.0 + ev.sharpness,
            PuzzleCategory::MissedWin => 50.0 + ev.win_loss,
            _ => ev.win_loss,
        };
        let id = format!(
            "game_{}_{}_{}",
            i,
            crate::engine::hash_position(&game.positions[i]),
            pv_uci[0]
        );
        candidates.push((
            priority,
            ChessPuzzle {
                id,
                fen,
                solution_uci: pv_uci,
                category,
                source_label,
                played_bad_san: is_bad.then_some(played_san),
                explanation,
                rating_est,
                solved: false,
                attempts: 0,
                solved_count: 0,
            },
        ));
    }

    candidates.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
    candidates
        .into_iter()
        .take(max_count)
        .map(|(_, p)| p)
        .collect()
}

/// 16 verified classic tactical & only-move puzzles (offline starter pack).
pub fn builtin_starter_puzzles() -> Vec<ChessPuzzle> {
    vec![
        pz("classic_01", "r1bqkb1r/pppp1ppp/2n2n2/4p2Q/2B1P3/8/PPPP1PPP/RNB1K1NR w KQkq - 4 4", &["h5f7"], PuzzleCategory::ClassicTactic, "Scholar's mate: Queen captures f7 protected by the bishop.", 800),
        pz("classic_02", "6k1/5ppp/8/8/8/8/5PPP/4R1K1 w - - 0 1", &["e1e8"], PuzzleCategory::ClassicTactic, "Back-rank checkmate! Black's pawns trap the king.", 850),
        pz("classic_03", "6rk/6pp/7N/8/8/8/6PP/6K1 w - - 0 1", &["h6f7"], PuzzleCategory::ClassicTactic, "Smothered checkmate! The knight seals the corner.", 950),
        pz("classic_04", "r3k3/8/8/3N4/8/8/8/4K3 w - - 0 1", &["d5c7", "e8d7", "c7a8"], PuzzleCategory::ClassicTactic, "Knight fork on c7 winning the rook on a8.", 950),
        pz("classic_05", "7k/R7/5N2/8/8/8/8/6K1 w - - 0 1", &["a7h7"], PuzzleCategory::ClassicTactic, "Arabian checkmate! Rook delivers mate guarded by the knight.", 950),
        pz("classic_06", "4kb1r/p2n1ppp/4q3/4p1B1/4P3/1Q6/PPP2PPP/2KR4 w k - 0 16", &["b3b8", "d7b8", "d1d8"], PuzzleCategory::ClassicTactic, "Opera Game finale: Qb8+ sacrifices the queen to deflect the knight for Rd8#.", 1400),
        pz("classic_07", "6k1/5p2/5P1Q/8/8/8/8/6K1 w - - 0 1", &["h6g7"], PuzzleCategory::ClassicTactic, "Checkmate supported by the strong pawn on f6.", 800),
        pz("classic_08", "r5k1/5ppp/8/8/8/5Q2/5PPP/4R1K1 w - - 0 1", &["f3a8"], PuzzleCategory::ClassicTactic, "Back-rank deflection! Qxa8 wins a whole rook because Rxa8 allows Re8#.", 1200),
        pz("classic_09", "r1bq1rk1/pppn1ppp/4pn2/3p4/1b1P4/2NBPN2/PP3PPP/R1BQK2R w KQ - 2 7", &["d3h7"], PuzzleCategory::OnlyMove, "Greek Gift sacrifice: Bxh7+ cracks open Black's king shelter.", 1500),
        pz("classic_10", "6k1/8/5K1Q/8/8/8/8/8 w - - 0 1", &["h6g7"], PuzzleCategory::ClassicTactic, "Checkmate in one with the queen guarded by your king.", 800),
        pz("classic_11", "4k3/8/8/8/8/8/5PPP/r3K3 w - - 0 1", &["e1e2"], PuzzleCategory::OnlyMove, "King steps up to safety from the back-rank rook check.", 900),
        pz("classic_12", "8/4P1k1/8/8/8/8/8/4K3 w - - 0 1", &["e7e8q"], PuzzleCategory::ClassicTactic, "Promote the passed pawn to a Queen.", 800),
        pz("classic_13", "6k1/8/6KQ/8/8/8/8/8 w - - 0 1", &["h6g7"], PuzzleCategory::ClassicTactic, "Queen checkmate guarded by your king on g6.", 800),
        pz("classic_14", "4r1k1/pp3ppp/8/8/8/8/PP3PPP/R2R2K1 w - - 0 1", &["d1e1"], PuzzleCategory::OnlyMove, "Challenge the open e-file immediately to neutralize the back-rank threat.", 1100),
        pz("classic_15", "4k3/8/8/8/8/8/R6R/4K3 w - - 0 1", &["h2h8", "e8e7", "a2a7"], PuzzleCategory::ClassicTactic, "Ladder checkmate with two rooks.", 850),
        pz("classic_16", "2r3k1/5ppp/8/8/8/5Q2/5PPP/6K1 b - - 0 1", &["c8c1", "f3d1", "c1d1"], PuzzleCategory::ClassicTactic, "Back-rank checkmate! Rc1+ forces Qd1 and Rxd1#.", 1000),
    ]
}

fn pz(
    id: &str,
    fen: &str,
    sol: &[&str],
    category: PuzzleCategory,
    explanation: &str,
    rating_est: u32,
) -> ChessPuzzle {
    ChessPuzzle {
        id: id.into(),
        fen: fen.into(),
        solution_uci: sol.iter().map(|s| s.to_string()).collect(),
        category,
        source_label: "Classic Tactics".into(),
        played_bad_san: None,
        explanation: explanation.into(),
        rating_est,
        solved: false,
        attempts: 0,
        solved_count: 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use shakmaty::uci::UciMove;

    #[test]
    fn all_builtin_puzzles_have_valid_fen_and_legal_solutions() {
        let puzzles = builtin_starter_puzzles();
        assert_eq!(puzzles.len(), 16);
        for p in &puzzles {
            let mut pos = p
                .start_position()
                .unwrap_or_else(|| panic!("Bad FEN in {}: {}", p.id, p.fen));
            assert!(!p.solution_uci.is_empty(), "Empty solution in {}", p.id);
            for uci_s in &p.solution_uci {
                let u = UciMove::from_ascii(uci_s.as_bytes())
                    .unwrap_or_else(|_| panic!("Bad UCI '{uci_s}' in {}", p.id));
                let mv = u
                    .to_move(&pos)
                    .unwrap_or_else(|_| panic!("Illegal move '{uci_s}' in {} (fen {})", p.id, p.fen));
                pos.play_unchecked(&mv);
            }
        }
    }

    #[test]
    fn delivered_checkmate_is_not_missed_mate_puzzle_while_real_missed_mate_is() {
        use crate::engine::PvLine;
        use crate::openings::OpeningBook;
        use shakmaty::san::San;

        // Position with two legal mates in 1: Qg7# and Qg8#
        let fen = "7k/5Q1p/7K/8/8/8/8/6R1 w - - 0 1";
        let book = OpeningBook::default();

        // Case 1: White delivers alternate checkmate Qg8# when PV top move is Qg7#
        let mut game_mate = GameRecord::from_fen(fen).unwrap();
        let qg7 = San::from_ascii(b"Qg7#").unwrap().to_move(&game_mate.positions[0]).unwrap();
        let qg8 = San::from_ascii(b"Qg8#").unwrap().to_move(&game_mate.positions[0]).unwrap();
        let kh5 = San::from_ascii(b"Kh5").unwrap().to_move(&game_mate.positions[0]).unwrap();
        game_mate.push_move(qg8);

        let mut rev_mate = GameReview::empty(game_mate.len());
        rev_mate.positions[0] = Some(vec![
            PvLine { score: Score::Mate(1), depth: 12, pv: vec![qg7.clone()] },
            PvLine { score: Score::Cp(500), depth: 12, pv: vec![kh5.clone()] },
        ]);
        rev_mate.positions[1] = Some(vec![PvLine { score: Score::Mate(0), depth: 0, pv: vec![] }]);
        rev_mate.recompute(&game_mate, &book);

        let puzzles_mate = extract_puzzles_from_review(&game_mate, &rev_mate, None, 10);
        assert!(
            !puzzles_mate.iter().any(|p| p.category == PuzzleCategory::MissedMate),
            "Delivering checkmate (Mate(0)) must NEVER produce a MissedMate puzzle"
        );

        // Case 2: White plays Kh5 missing forced mate -> MUST produce MissedMate puzzle
        let mut game_miss = GameRecord::from_fen(fen).unwrap();
        game_miss.push_move(kh5);
        let mut rev_miss = GameReview::empty(game_miss.len());
        rev_miss.positions[0] = Some(vec![
            PvLine { score: Score::Mate(1), depth: 12, pv: vec![qg7] },
            PvLine { score: Score::Cp(200), depth: 12, pv: vec![] },
        ]);
        rev_miss.positions[1] = Some(vec![PvLine { score: Score::Cp(-150), depth: 12, pv: vec![] }]);
        rev_miss.recompute(&game_miss, &book);

        let puzzles_miss = extract_puzzles_from_review(&game_miss, &rev_miss, None, 10);
        assert_eq!(puzzles_miss.len(), 1);
        assert_eq!(puzzles_miss[0].category, PuzzleCategory::MissedMate);
    }

    #[test]
    fn parse_lichess_puzzle_json_builds_valid_puzzle() {
        let json = r#"{
            "game": { "pgn": "e4 e5 Nf3 Nc6 Bc4 Nf6 Ng5 d5" },
            "puzzle": {
                "id": "test123",
                "rating": 1450,
                "initialPly": 7,
                "solution": ["e4d5", "f6d5", "g5f7"],
                "themes": ["fork", "middlegame"]
            }
        }"#;
        let pz = parse_lichess_puzzle_json(json, "Lichess Daily").expect("should parse valid lichess puzzle");
        assert_eq!(pz.id, "lichess_test123");
        assert_eq!(pz.rating_est, 1450);
        assert_eq!(pz.solution_uci.len(), 3);
        assert!(pz.start_position().is_some());
    }
}

/// Parse a Lichess `/api/puzzle/daily` or `/api/puzzle/next` JSON payload into a verified `ChessPuzzle`.
pub fn parse_lichess_puzzle_json(json: &str, source_label: &str) -> Result<ChessPuzzle, String> {
    let v: serde_json::Value = serde_json::from_str(json).map_err(|e| format!("Bad puzzle JSON: {e}"))?;
    let pgn = v
        .pointer("/game/pgn")
        .and_then(|x| x.as_str())
        .ok_or("Missing game.pgn in Lichess puzzle response")?;
    let id_raw = v
        .pointer("/puzzle/id")
        .and_then(|x| x.as_str())
        .ok_or("Missing puzzle.id in Lichess puzzle response")?;
    let rating = v
        .pointer("/puzzle/rating")
        .and_then(|x| x.as_u64())
        .unwrap_or(1400) as u32;
    let initial_ply = v
        .pointer("/puzzle/initialPly")
        .and_then(|x| x.as_u64())
        .map(|n| n as usize);
    let solution: Vec<String> = v
        .pointer("/puzzle/solution")
        .and_then(|x| x.as_array())
        .ok_or("Missing puzzle.solution in Lichess puzzle response")?
        .iter()
        .filter_map(|m| m.as_str().map(|s| s.to_string()))
        .collect();
    if solution.is_empty() {
        return Err("Empty puzzle solution".into());
    }
    let themes: Vec<String> = v
        .pointer("/puzzle/themes")
        .and_then(|x| x.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|t| t.as_str().map(|s| s.replace('_', " ")))
                .take(4)
                .collect()
        })
        .unwrap_or_default();

    let mut positions = vec![Chess::default()];
    let mut cur = Chess::default();
    for tok in pgn.split_whitespace() {
        let clean = tok.trim();
        if clean.is_empty() || clean.ends_with('.') || clean == "*" || clean == "1-0" || clean == "0-1" || clean == "1/2-1/2" {
            continue;
        }
        if let Ok(san) = shakmaty::san::San::from_ascii(clean.as_bytes()) {
            if let Ok(mv) = san.to_move(&cur) {
                cur.play_unchecked(&mv);
                positions.push(cur.clone());
            }
        }
    }
    let first_uci = shakmaty::uci::UciMove::from_ascii(solution[0].as_bytes())
        .map_err(|e| format!("Invalid solution UCI: {e}"))?;

    // Lichess initialPly is 0-based index of the last move before the puzzle starts.
    let mut chosen_pos: Option<Chess> = None;
    let mut try_indices = Vec::new();
    if let Some(ip) = initial_ply {
        try_indices.push(ip + 1);
        try_indices.push(ip);
    }
    try_indices.push(positions.len().saturating_sub(1));
    for idx in try_indices {
        if let Some(p) = positions.get(idx) {
            if first_uci.to_move(p).is_ok() {
                chosen_pos = Some(p.clone());
                break;
            }
        }
    }
    let start_pos = chosen_pos.ok_or("Could not align Lichess puzzle start position with solution")?;
    // Validate the entire solution sequence to prevent softlocks on illegal replies.
    let mut check_pos = start_pos.clone();
    for (i, uci_s) in solution.iter().enumerate() {
        let u = shakmaty::uci::UciMove::from_ascii(uci_s.as_bytes())
            .map_err(|e| format!("Invalid solution UCI at step {i}: {e}"))?;
        let mv = u.to_move(&check_pos)
            .map_err(|e| format!("Illegal solution move at step {i}: {e}"))?;
        check_pos.play_unchecked(&mv);
    }
    let fen = Fen::from_position(start_pos, EnPassantMode::Legal).to_string();
    let explanation = if themes.is_empty() {
        format!("{source_label} puzzle — find the best tactical sequence!")
    } else {
        format!("Themes: {}", themes.join(", "))
    };
    Ok(ChessPuzzle {
        id: format!("lichess_{id_raw}"),
        fen,
        solution_uci: solution,
        category: PuzzleCategory::ClassicTactic,
        source_label: source_label.to_string(),
        played_bad_san: None,
        explanation,
        rating_est: rating,
        solved: false,
        attempts: 0,
        solved_count: 0,
    })
}

/// Fetch free puzzles from Lichess public API (`/api/puzzle/daily` + `/api/puzzle/next`).
/// Only call when the user has explicitly enabled internet access.
pub fn fetch_lichess_puzzles(count: usize) -> Result<Vec<ChessPuzzle>, String> {
    let target = count.clamp(1, 10);
    let mut out = Vec::new();
    let mut last_err: Option<String> = None;

    match crate::net::get_string("https://lichess.org/api/puzzle/daily", Some("application/json")) {
        Ok(json) => match parse_lichess_puzzle_json(&json, "Lichess Daily") {
            Ok(pz) => out.push(pz),
            Err(e) => last_err = Some(e),
        },
        Err(e) => last_err = Some(e),
    }

    for _ in 1..target {
        match crate::net::get_string("https://lichess.org/api/puzzle/next", Some("application/json")) {
            Ok(json) => match parse_lichess_puzzle_json(&json, "Lichess Puzzle") {
                Ok(pz) => {
                    if !out.iter().any(|e| e.id == pz.id) {
                        out.push(pz);
                    }
                }
                Err(e) => last_err = Some(e),
            },
            Err(e) => {
                last_err = Some(e);
                break;
            }
        }
    }

    if out.is_empty() {
        Err(last_err.unwrap_or_else(|| "Failed to fetch puzzles from Lichess.".into()))
    } else {
        Ok(out)
    }
}
