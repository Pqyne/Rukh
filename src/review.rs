//! Game review: move classification, accuracy, sharpness / only-move index,
//! time-trouble correlation and summary statistics.

use crate::engine::see::{
    detect_quiet_brilliant_with_moves, detect_sacrifice_with_moves,
    sacrifice_leads_to_stalemate_with_moves, SacrificeMotif,
};
use crate::engine::{hash_position, PvLine, Score};
use crate::game::GameRecord;
use crate::openings::OpeningBook;
use eframe::egui::Color32;
use serde::{Deserialize, Serialize};
use shakmaty::{Chess, Color, Move, Position, Role, Square};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct ClassificationConfig {
    pub book_max_loss: f64,
    pub brilliant_max_loss: f64,
    pub brilliant_min_sharpness: f64,
    pub great_min_sharpness: f64,
    pub best_max_loss: f64,
    pub excellent_max_loss: f64,
    pub good_max_loss: f64,
    pub inaccuracy_max_loss: f64,
    pub miss_min_prev_loss: f64,
    pub blunder_min_loss: f64,
    pub acc_decay_k: f64,
    pub acc_weighted_ratio: f64,
    pub harmonic_floor: f64,
    pub crushing_guard_win: f64,
    pub ahead_guard_win: f64,
    pub lost_guard_win: f64,
}

impl Default for ClassificationConfig {
    fn default() -> Self {
        ClassificationConfig {
            book_max_loss: 8.0,
            brilliant_max_loss: 1.5,
            brilliant_min_sharpness: 8.0,
            great_min_sharpness: 16.0,
            best_max_loss: 0.8,
            excellent_max_loss: 2.5,
            good_max_loss: 5.5,
            inaccuracy_max_loss: 11.0,
            miss_min_prev_loss: 12.0,
            blunder_min_loss: 18.0,
            acc_decay_k: 0.056,
            acc_weighted_ratio: 0.50,
            harmonic_floor: 20.0,
            crushing_guard_win: 86.0,
            ahead_guard_win: 72.0,
            lost_guard_win: 20.0,
        }
    }
}

impl ClassificationConfig {
    /// Return a validated copy with finite values, ordered thresholds, and safe bounds.
    #[must_use]
    pub fn sanitized(&self) -> Self {
        let finite = |v: f64, fallback: f64| if v.is_finite() { v } else { fallback };
        let def = Self::default();
        let best_max_loss = finite(self.best_max_loss, def.best_max_loss).clamp(0.0, 20.0);
        let excellent_max_loss = finite(self.excellent_max_loss, def.excellent_max_loss)
            .clamp(best_max_loss, 30.0);
        let good_max_loss =
            finite(self.good_max_loss, def.good_max_loss).clamp(excellent_max_loss, 40.0);
        let inaccuracy_max_loss = finite(self.inaccuracy_max_loss, def.inaccuracy_max_loss)
            .clamp(good_max_loss, 50.0);
        let blunder_min_loss =
            finite(self.blunder_min_loss, def.blunder_min_loss).clamp(inaccuracy_max_loss, 80.0);
        let lost_guard_win = finite(self.lost_guard_win, def.lost_guard_win).clamp(0.0, 45.0);
        let ahead_guard_win =
            finite(self.ahead_guard_win, def.ahead_guard_win).clamp(lost_guard_win, 95.0);
        let crushing_guard_win =
            finite(self.crushing_guard_win, def.crushing_guard_win).clamp(ahead_guard_win, 100.0);

        ClassificationConfig {
            book_max_loss: finite(self.book_max_loss, def.book_max_loss).clamp(0.0, 25.0),
            brilliant_max_loss: finite(self.brilliant_max_loss, def.brilliant_max_loss)
                .clamp(0.0, 10.0),
            brilliant_min_sharpness: finite(
                self.brilliant_min_sharpness,
                def.brilliant_min_sharpness,
            )
            .clamp(0.0, 50.0),
            great_min_sharpness: finite(self.great_min_sharpness, def.great_min_sharpness)
                .clamp(0.0, 60.0),
            best_max_loss,
            excellent_max_loss,
            good_max_loss,
            inaccuracy_max_loss,
            miss_min_prev_loss: finite(self.miss_min_prev_loss, def.miss_min_prev_loss)
                .clamp(0.0, 50.0),
            blunder_min_loss,
            acc_decay_k: finite(self.acc_decay_k, def.acc_decay_k).clamp(0.01, 0.20),
            acc_weighted_ratio: finite(self.acc_weighted_ratio, def.acc_weighted_ratio)
                .clamp(0.0, 1.0),
            harmonic_floor: finite(self.harmonic_floor, def.harmonic_floor).clamp(5.0, 40.0),
            crushing_guard_win,
            ahead_guard_win,
            lost_guard_win,
        }
    }

    pub fn expected_points() -> Self {
        ClassificationConfig {
            book_max_loss: 8.0,
            brilliant_max_loss: 1.5,
            brilliant_min_sharpness: 8.0,
            great_min_sharpness: 16.0,
            best_max_loss: 0.5,
            excellent_max_loss: 2.0,
            good_max_loss: 5.0,
            inaccuracy_max_loss: 10.0,
            miss_min_prev_loss: 11.0,
            blunder_min_loss: 18.0,
            acc_decay_k: 0.056,
            acc_weighted_ratio: 0.50,
            harmonic_floor: 20.0,
            crushing_guard_win: 86.0,
            ahead_guard_win: 72.0,
            lost_guard_win: 20.0,
        }
    }

    pub fn strict() -> Self {
        ClassificationConfig {
            book_max_loss: 6.5,
            brilliant_max_loss: 0.8,
            brilliant_min_sharpness: 11.0,
            great_min_sharpness: 19.0,
            best_max_loss: 0.4,
            excellent_max_loss: 1.5,
            good_max_loss: 3.5,
            inaccuracy_max_loss: 7.5,
            miss_min_prev_loss: 10.0,
            blunder_min_loss: 15.0,
            acc_decay_k: 0.062,
            acc_weighted_ratio: 0.45,
            harmonic_floor: 18.0,
            crushing_guard_win: 88.0,
            ahead_guard_win: 72.0,
            lost_guard_win: 20.0,
        }
    }

    pub fn relaxed() -> Self {
        ClassificationConfig {
            book_max_loss: 12.0,
            brilliant_max_loss: 2.0,
            brilliant_min_sharpness: 6.0,
            great_min_sharpness: 12.0,
            best_max_loss: 1.2,
            excellent_max_loss: 3.5,
            good_max_loss: 7.5,
            inaccuracy_max_loss: 15.0,
            miss_min_prev_loss: 14.0,
            blunder_min_loss: 22.0,
            acc_decay_k: 0.04354,
            acc_weighted_ratio: 0.65,
            harmonic_floor: 22.0,
            crushing_guard_win: 84.0,
            ahead_guard_win: 68.0,
            lost_guard_win: 22.0,
        }
    }

    /// Lichess winning-chances thresholds: Inaccuracy >= 5%, Mistake >= 10%, Blunder >= 15%.
    pub fn lichess() -> Self {
        ClassificationConfig {
            book_max_loss: 10.0,
            brilliant_max_loss: 0.8,
            brilliant_min_sharpness: 10.0,
            great_min_sharpness: 16.0,
            best_max_loss: 0.5,
            excellent_max_loss: 2.0,
            good_max_loss: 5.0,
            inaccuracy_max_loss: 10.0,
            miss_min_prev_loss: 10.0,
            blunder_min_loss: 15.0,
            acc_decay_k: 0.04354,
            acc_weighted_ratio: 0.50,
            harmonic_floor: 20.0,
            crushing_guard_win: 86.0,
            ahead_guard_win: 60.0,
            lost_guard_win: 20.0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MoveClass {
    Brilliant,
    Great,
    Best,
    Excellent,
    Good,
    Book,
    Forced,
    Inaccuracy,
    Mistake,
    Miss,
    Blunder,
}

impl MoveClass {
    pub fn label(self) -> &'static str {
        match self {
            MoveClass::Brilliant => "Brilliant",
            MoveClass::Great => "Great",
            MoveClass::Best => "Best",
            MoveClass::Excellent => "Excellent",
            MoveClass::Good => "Good",
            MoveClass::Book => "Book",
            MoveClass::Forced => "Forced",
            MoveClass::Inaccuracy => "Inaccuracy",
            MoveClass::Mistake => "Mistake",
            MoveClass::Miss => "Miss",
            MoveClass::Blunder => "Blunder",
        }
    }

    pub fn glyph(self) -> &'static str {
        match self {
            MoveClass::Brilliant => "!!",
            MoveClass::Great => "!",
            MoveClass::Best => "*",
            MoveClass::Excellent => "v",
            MoveClass::Good => "o",
            MoveClass::Book => "B",
            MoveClass::Forced => "->",
            MoveClass::Inaccuracy => "?!",
            MoveClass::Mistake => "?",
            MoveClass::Miss => "X",
            MoveClass::Blunder => "??",
        }
    }

    pub fn nag(self) -> &'static str {
        match self {
            MoveClass::Brilliant => "!!",
            MoveClass::Great => "!",
            MoveClass::Inaccuracy => "?!",
            MoveClass::Mistake => "?",
            MoveClass::Blunder => "??",
            MoveClass::Best
            | MoveClass::Excellent
            | MoveClass::Good
            | MoveClass::Book
            | MoveClass::Forced
            | MoveClass::Miss => "",
        }
    }

    pub fn color(self) -> Color32 {
        match self {
            MoveClass::Brilliant => Color32::from_rgb(27, 172, 166),
            MoveClass::Great => Color32::from_rgb(92, 139, 176),
            MoveClass::Best => Color32::from_rgb(150, 188, 75),
            MoveClass::Excellent => Color32::from_rgb(102, 168, 92),
            MoveClass::Good => Color32::from_rgb(138, 174, 108),
            MoveClass::Book => Color32::from_rgb(60, 148, 237),
            MoveClass::Forced => Color32::from_rgb(150, 150, 150),
            MoveClass::Inaccuracy => Color32::from_rgb(247, 198, 49),
            MoveClass::Mistake => Color32::from_rgb(230, 145, 44),
            MoveClass::Miss => Color32::from_rgb(230, 110, 80),
            MoveClass::Blunder => Color32::from_rgb(202, 52, 49),
        }
    }

    pub fn is_bad(self) -> bool {
        matches!(self, MoveClass::Inaccuracy | MoveClass::Mistake | MoveClass::Miss | MoveClass::Blunder)
    }

    /// Monotonic severity rank (0 = optimal/forcing, 5 = blunder).
    #[must_use]
    pub fn severity_rank(self) -> u8 {
        match self {
            MoveClass::Brilliant
            | MoveClass::Great
            | MoveClass::Best
            | MoveClass::Book
            | MoveClass::Forced => 0,
            MoveClass::Excellent => 1,
            MoveClass::Good => 2,
            MoveClass::Inaccuracy => 3,
            MoveClass::Mistake | MoveClass::Miss => 4,
            MoveClass::Blunder => 5,
        }
    }

    pub fn from_label(s: &str) -> MoveClass {
        match s.trim().to_ascii_lowercase().as_str() {
            "sacrifice" | "brilliant" => MoveClass::Brilliant,
            "critical" | "great" => MoveClass::Great,
            "top move" | "best" => MoveClass::Best,
            "strong" | "excellent" => MoveClass::Excellent,
            "solid" | "good" => MoveClass::Good,
            "theory" | "book" => MoveClass::Book,
            "only move" | "forced" => MoveClass::Forced,
            "slip" | "inaccuracy" => MoveClass::Inaccuracy,
            "error" | "mistake" => MoveClass::Mistake,
            "missed" | "miss" => MoveClass::Miss,
            "fatal" | "blunder" => MoveClass::Blunder,
            _ => MoveClass::Good,
        }
    }
}

#[derive(Clone, Debug)]
pub struct MoveEval {
    pub class: MoveClass,
    pub accuracy: f64,
    pub win_loss: f64,
    pub ep_before: f64,
    pub ep_after: f64,
    pub ep_loss: f64,
    /// Gap between #1 and #2 engine move (in win% points) BEFORE this move.
    pub sharpness: f64,
    pub best_move: Option<Move>,
    pub best_san: String,
    pub reason: String,
    pub time_spent: Option<f32>,
    pub under_time_pressure: bool,
}

#[derive(Clone, Default)]
pub struct SideStats {
    pub accuracy: f64,
    pub opening_acc: Option<f64>,
    pub middlegame_acc: Option<f64>,
    pub endgame_acc: Option<f64>,
    pub acpl: f64,
    pub est_rating: u32,
    pub brilliant: usize,
    pub great: usize,
    pub best: usize,
    pub excellent: usize,
    pub good: usize,
    pub book: usize,
    pub forced: usize,
    pub inaccuracy: usize,
    pub mistake: usize,
    pub miss: usize,
    pub blunder: usize,
    pub time_trouble_errors: usize,
}

#[derive(Clone)]
pub struct GameReview {
    /// Engine MultiPV lines for each position `0..=game.len()`.
    pub positions: Vec<Option<Vec<PvLine>>>,
    /// Classification for each move `0..game.len()`.
    pub moves: Vec<Option<MoveEval>>,
    pub white: SideStats,
    pub black: SideStats,
    pub opening_name: Option<String>,
    pub opening_eco: Option<String>,
    pub last_book_ply: usize,
}

impl GameReview {
    pub fn empty(num_plies: usize) -> Self {
        GameReview {
            positions: vec![None; num_plies + 1],
            moves: vec![None; num_plies],
            white: SideStats::default(),
            black: SideStats::default(),
            opening_name: None,
            opening_eco: None,
            last_book_ply: 0,
        }
    }

    /// Recompute move classification and statistics from whatever positions have finished so far.
    pub fn recompute(&mut self, game: &GameRecord, book: &OpeningBook) {
        self.recompute_with_config(game, book, &ClassificationConfig::default());
    }

    pub fn recompute_with_config(
        &mut self,
        game: &GameRecord,
        book: &OpeningBook,
        cfg: &ClassificationConfig,
    ) {
        let cfg = cfg.sanitized();
        let cfg = &cfg;
        let (opening, last_book) = book.detect_game(&game.hashes);
        if let Some(op) = opening {
            self.opening_eco = Some(op.eco);
            self.opening_name = Some(op.name);
        } else {
            self.opening_eco = None;
            self.opening_name = None;
        }
        self.last_book_ply = last_book;

        let mut w_accs: Vec<(f64, f64)> = Vec::new();
        let mut b_accs: Vec<(f64, f64)> = Vec::new();
        let mut w_book_accs: Vec<(f64, f64)> = Vec::new();
        let mut b_book_accs: Vec<(f64, f64)> = Vec::new();
        let mut w_cpl = Vec::new();
        let mut b_cpl = Vec::new();
        let mut w_book_cpl = Vec::new();
        let mut b_book_cpl = Vec::new();
        let mut w_open = Vec::new();
        let mut w_mid = Vec::new();
        let mut w_end = Vec::new();
        let mut b_open = Vec::new();
        let mut b_mid = Vec::new();
        let mut b_end = Vec::new();
        let mut white_win_series: Vec<Option<f64>> = Vec::with_capacity(game.len() + 1);
        for p in 0..=game.len() {
            let wp = self
                .positions
                .get(p)
                .and_then(|o| o.as_ref())
                .and_then(|ls| ls.first())
                .map(|l| {
                    let wt = game.positions.get(p).map(|pos| pos.turn() == Color::White).unwrap_or(true);
                    l.score.for_white(wt).win_percent()
                });
            white_win_series.push(wp);
        }
        let win_window = (game.len() / 10).clamp(2, 8);
        self.white = SideStats::default();
        self.black = SideStats::default();
        let white_elo: u32 = game.elo(Color::White).and_then(|s| s.parse().ok()).unwrap_or(1500);
        let black_elo: u32 = game.elo(Color::Black).and_then(|s| s.parse().ok()).unwrap_or(1500);

        let start_hash = hash_position(&Chess::default());
        let mut in_book = game.hashes.first() == Some(&start_hash);
        let mut last_stalemate_sac_ply: [Option<usize>; 2] = [None; 2];
        let mut last_declined_sac: [Option<(usize, Square)>; 2] = [None; 2];

        for i in 0..game.len() {
            let in_book_move = if in_book && i < 24 && book.is_book_position(game.hashes[i + 1]) {
                true
            } else {
                in_book = false;
                false
            };

            let Some(before_lines) = self.positions.get(i).and_then(|o| o.as_ref()) else {
                continue;
            };
            let Some(after_lines) = self.positions.get(i + 1).and_then(|o| o.as_ref()) else {
                continue;
            };
            let Some(best_line) = before_lines.first() else { continue };
            let Some(after_line) = after_lines.first() else { continue };

            let pos_before = &game.positions[i];
            let pos_after = &game.positions[i + 1];
            let played = &game.moves[i];
            let mover = pos_before.turn();

            let delivered_mate = pos_after.is_checkmate() || matches!(after_line.score, Score::Mate(0));
            let forces_mate = delivered_mate || matches!(after_line.score, Score::Mate(n) if n <= 0);
            let alternate_equal_or_faster_mate = if let Score::Mate(m) = after_line.score {
                m < 0
                    && match best_line.score {
                        Score::Mate(b) if b > 0 => (-m) < b,
                        _ => true,
                    }
            } else {
                false
            };
            let is_best_move = delivered_mate
                || alternate_equal_or_faster_mate
                || best_line.pv.first().is_some_and(|m| m == played);

            let win_before = practical_win_percent(best_line.score);
            // After our move it is the opponent's turn, so our win% is 100 - opp_win%.
            let (win_after, loss) = if delivered_mate {
                (100.0, 0.0)
            } else if is_best_move {
                let actual_after = 100.0 - practical_win_percent(after_line.score);
                (win_before.max(actual_after), 0.0)
            } else {
                let mut raw_after = 100.0 - practical_win_percent(after_line.score);
                if let Some(mb) = before_lines.iter().skip(1).find(|l| l.pv.first() == Some(played))
                {
                    if mb.depth >= after_line.depth {
                        let mpv_after = practical_win_percent(mb.score);
                        let w_mb = mb.depth.max(1) as f64;
                        let w_af = after_line.depth.max(1) as f64;
                        raw_after = (w_mb * mpv_after + w_af * raw_after) / (w_mb + w_af);
                    }
                }
                (raw_after, (win_before - raw_after).max(0.0))
            };

            let has_multipv = before_lines.len() >= 2;
            let sharpness = if has_multipv {
                (win_before - practical_win_percent(before_lines[1].score)).max(0.0)
            } else {
                0.0
            };
            let ctx_sharpness = if is_best_move {
                sharpness
            } else if win_after > win_before + 0.5 {
                (win_after - win_before).max(sharpness)
            } else if before_lines.len() >= 3 && before_lines[1].pv.first() == Some(played) {
                (win_after - practical_win_percent(before_lines[2].score)).max(0.0)
            } else if loss <= cfg.best_max_loss
                && before_lines.iter().skip(1).all(|l| l.pv.first() != Some(played))
            {
                // Tied with #1 after deeper search at `pos_after`: avoid zeroing sharpness arbitrarily.
                sharpness
            } else {
                0.0
            };

            let legal_before = pos_before.legal_moves();
            let legal_after = pos_after.legal_moves();
            let legal_count = legal_before.len();

            let sacrifice = detect_sacrifice_with_moves(
                pos_before,
                pos_after,
                played,
                &after_line.pv,
                &legal_before,
                &legal_after,
            );
            let sacrifice_motif = sacrifice.as_ref().and_then(|s| s.motif);
            let leads_to_stalemate = sacrifice_leads_to_stalemate_with_moves(
                pos_after,
                played,
                &after_line.pv,
                &legal_after,
            );
            let side_idx = if mover == Color::White { 0 } else { 1 };
            let material_diff_before = crate::engine::eval::material(pos_before.board(), mover)
                - crate::engine::eval::material(pos_before.board(), mover.other());

            let stalemate_sac_already_awarded =
                last_stalemate_sac_ply[side_idx].is_some_and(|p| i <= p + 12);
            let mut repeated_sac = false;
            if let Some((prev_ply, prev_sq)) = last_declined_sac[side_idx] {
                let opp_captured_prev = i > 0
                    && game.moves[i - 1].capture().is_some()
                    && game.moves[i - 1].to() == prev_sq;
                if opp_captured_prev || i > prev_ply + 6 {
                    last_declined_sac[side_idx] = None;
                } else {
                    let same_hanging_sq = sacrifice.as_ref().and_then(|s| s.sac_square) == Some(prev_sq);
                    let moved_same_declined = i == prev_ply + 2 && played.from() == Some(prev_sq);
                    if same_hanging_sq || moved_same_declined {
                        repeated_sac = true;
                    }
                    if moved_same_declined {
                        last_declined_sac[side_idx] = Some((i, played.to()));
                    }
                }
            }

            let is_piece_sac = sacrifice.as_ref().is_some_and(|s| s.role != Role::Pawn);
            let is_indirect_sac = sacrifice.as_ref().is_some_and(|s| s.is_indirect);
            let is_low_delta_exchange_sac = sacrifice
                .as_ref()
                .is_some_and(|s| s.is_exchange_sac && s.value_lost < 120);
            let quiet_brilliant = if sacrifice.is_none() && !leads_to_stalemate {
                detect_quiet_brilliant_with_moves(
                    pos_before,
                    pos_after,
                    played,
                    forces_mate,
                    ctx_sharpness,
                    &legal_after,
                )
            } else {
                None
            };

            // Simple recapture on the same square opponent just captured on, excluding
            // higher-value sacrifices onto a pawn/minor-piece recapture square.
            let played_cap_val = played
                .capture()
                .map(|r| crate::engine::eval::PIECE_VALUE[crate::engine::eval::role_index(r)])
                .unwrap_or(0);
            let played_piece_val =
                crate::engine::eval::PIECE_VALUE[crate::engine::eval::role_index(played.role())];
            let is_simple_recapture = i > 0
                && game.moves[i - 1].capture().is_some()
                && played.capture().is_some()
                && played.to() == game.moves[i - 1].to()
                && played_cap_val >= played_piece_val - 100;

            let prev_loss = if i > 0 {
                self.moves[i - 1].as_ref().map(|m| m.win_loss).unwrap_or(0.0)
            } else {
                0.0
            };
            let prev_was_bad = i > 0
                && self.moves[i - 1]
                    .as_ref()
                    .map(|m| m.class.is_bad())
                    .unwrap_or(false);

            let score_after_mover = after_line.score.negate().to_cp();
            let allows_mate = !delivered_mate
                && !is_best_move
                && matches!(after_line.score, Score::Mate(n) if n > 0)
                && !matches!(best_line.score, Score::Mate(n) if n < 0);
            let missed_mate = !is_best_move
                && matches!(
                    best_line.score,
                    Score::Mate(n) if n > 0 && (n <= 6 || score_after_mover < 600)
                )
                && !forces_mate;

            let opp_favored_after = allows_mate || score_after_mover <= -60 || win_after < 45.0;
            let sac_has_payoff = forces_mate
                || win_after >= 50.0
                || (win_after >= 46.0 && ctx_sharpness >= cfg.brilliant_min_sharpness.max(6.0))
                || (win_after >= 46.0 && is_best_move && !opp_favored_after)
                || (win_before < 42.0 && win_after >= 46.0 && win_after >= win_before + 8.0);
            let player_elo = if mover == Color::White { white_elo } else { black_elo };
            let is_book = in_book_move && !delivered_mate;

            let best_move = best_line.pv.first().cloned();
            let best_san = best_move
                .as_ref()
                .map(|m| shakmaty::san::San::from_move(pos_before, m).to_string())
                .unwrap_or_default();
            let best_move_wins_material_or_tactic = if !is_best_move && loss > cfg.inaccuracy_max_loss {
                best_move.as_ref().is_some_and(|bm| {
                    if sharpness >= 10.0 {
                        return true;
                    }
                    if bm.capture().is_some() {
                        let mut next = pos_before.clone();
                        next.play_unchecked(bm);
                        let cap_val = bm
                            .capture()
                            .map(|r| crate::engine::eval::PIECE_VALUE[crate::engine::eval::role_index(r)])
                            .unwrap_or(0);
                        let see_after = crate::engine::see::see_square(next.board(), bm.to());
                        if cap_val + see_after >= 150 {
                            return true;
                        }
                    }
                    let mut next = pos_before.clone();
                    next.play_unchecked(bm);
                    next.is_check() && loss >= cfg.blunder_min_loss * 0.75
                })
            } else {
                false
            };
            let saves_forced_mate = sacrifice.is_some()
                && !allows_mate
                && !missed_mate
                && (crate::engine::see::opp_had_mate_in_one(pos_before)
                    || (has_multipv && matches!(before_lines[1].score, Score::Mate(n) if n < 0)));
            let fastest_short_mate = if forces_mate && is_best_move {
                let best_m = match after_line.score {
                    Score::Mate(n) if n < 0 => Some((-n) as u32),
                    _ => match best_line.score {
                        Score::Mate(n) if n > 0 => Some(n as u32),
                        _ => None,
                    },
                };
                best_m.is_some_and(|bm| {
                    bm <= 3
                        && (!has_multipv
                            || !matches!(
                                before_lines[1].score,
                                Score::Mate(sm) if sm > 0 && (sm as u32) <= bm
                            ))
                })
            } else {
                false
            };
            let discovers_undefended_queen =
                discovers_undefended_enemy_queen_or_rook(pos_before.board(), pos_after.board(), played, mover);
            let undefended_pin_blunder = !is_best_move
                && !delivered_mate
                && !forces_mate
                && crate::engine::see::is_undefended_pin_capturable_by_queen(
                    pos_after.board(),
                    played.to(),
                    mover,
                    &legal_after,
                );

            let ctx = MoveContext {
                ply: i,
                legal_count,
                win_before,
                win_after,
                loss,
                sharpness: ctx_sharpness,
                is_best_move,
                is_book,
                is_simple_recapture,
                is_check_after: pos_after.is_check(),
                is_stalemate_after: pos_after.is_stalemate(),
                leads_to_stalemate,
                material_diff_before,
                stalemate_sac_already_awarded,
                has_multipv,
                has_sacrifice: sacrifice.is_some(),
                sacrifice_role: sacrifice.as_ref().map(|s| s.role),
                sacrifice_motif,
                quiet_brilliant,
                is_piece_sac,
                is_indirect_sac,
                is_low_delta_exchange_sac,
                repeated_sac,
                sac_has_payoff,
                forces_mate,
                fastest_short_mate,
                discovers_undefended_queen,
                undefended_pin_blunder,
                allows_mate,
                missed_mate,
                opp_favored_after,
                prev_loss,
                prev_was_bad,
                best_move_wins_material_or_tactic,
                saves_forced_mate,
                player_elo,
            };
            let (class, reason) = classify_move_with_config(&ctx, &best_san, cfg);
            if class == MoveClass::Brilliant {
                if leads_to_stalemate {
                    last_stalemate_sac_ply[side_idx] = Some(i);
                }
                if let Some(sq) = sacrifice.as_ref().and_then(|s| s.sac_square) {
                    last_declined_sac[side_idx] = Some((i, sq));
                }
            }

            let cpl = if delivered_mate || is_best_move || class == MoveClass::Forced {
                0.0
            } else {
                let cb = best_line.score.to_cp().clamp(-600, 600);
                let ca = score_after_mover.clamp(-600, 600);
                (cb - ca).clamp(0, 400) as f64
            };
            let acc = move_accuracy(is_best_move || class == MoveClass::Forced, loss, cfg);

            let clk_after = game.clocks.get(i).copied().flatten();
            let time_spent = game.time_spent(i);
            let under_time_pressure = clk_after.map(|c| c < 30.0).unwrap_or(false);

            let vol = window_stddev(&white_win_series, i, win_window);
            let sharpness_bonus = if has_multipv { (sharpness / 25.0).min(2.0) } else { 0.0 };
            let weight = (0.5 + vol * 0.1 + sharpness_bonus).clamp(0.5, 12.0);
            let non_pk = (pos_before.board().occupied()
                & !pos_before.board().pawns()
                & !pos_before.board().kings())
            .count();
            let stats = if mover == Color::White {
                if class != MoveClass::Book {
                    w_accs.push((acc, weight));
                    w_cpl.push(cpl);
                    if non_pk <= 6 {
                        w_end.push(acc);
                    } else if i < 20 && non_pk >= 10 {
                        w_open.push(acc);
                    } else {
                        w_mid.push(acc);
                    }
                } else {
                    w_book_accs.push((acc, weight));
                    w_book_cpl.push(cpl);
                }
                &mut self.white
            } else {
                if class != MoveClass::Book {
                    b_accs.push((acc, weight));
                    b_cpl.push(cpl);
                    if non_pk <= 6 {
                        b_end.push(acc);
                    } else if i < 20 && non_pk >= 10 {
                        b_open.push(acc);
                    } else {
                        b_mid.push(acc);
                    }
                } else {
                    b_book_accs.push((acc, weight));
                    b_book_cpl.push(cpl);
                }
                &mut self.black
            };
            match class {
                MoveClass::Brilliant => stats.brilliant += 1,
                MoveClass::Great => stats.great += 1,
                MoveClass::Best => stats.best += 1,
                MoveClass::Forced => stats.forced += 1,
                MoveClass::Excellent => stats.excellent += 1,
                MoveClass::Good => stats.good += 1,
                MoveClass::Book => stats.book += 1,
                MoveClass::Inaccuracy => stats.inaccuracy += 1,
                MoveClass::Mistake => stats.mistake += 1,
                MoveClass::Miss => stats.miss += 1,
                MoveClass::Blunder => stats.blunder += 1,
            }
            if class.is_bad() && under_time_pressure {
                stats.time_trouble_errors += 1;
            }

            self.moves[i] = Some(MoveEval {
                class,
                accuracy: acc,
                win_loss: loss,
                ep_before: (win_before / 100.0).clamp(0.0, 1.0),
                ep_after: (win_after / 100.0).clamp(0.0, 1.0),
                ep_loss: (loss / 100.0).clamp(0.0, 1.0),
                sharpness,
                best_move,
                best_san,
                reason,
                time_spent,
                under_time_pressure,
            });
        }

        let w_eff_accs = if w_accs.is_empty() { &w_book_accs } else { &w_accs };
        let b_eff_accs = if b_accs.is_empty() { &b_book_accs } else { &b_accs };
        let w_eff_cpl = if w_cpl.is_empty() { &w_book_cpl } else { &w_cpl };
        let b_eff_cpl = if b_cpl.is_empty() { &b_book_cpl } else { &b_cpl };

        self.white.accuracy = combined_accuracy_with_config(w_eff_accs, cfg);
        self.black.accuracy = combined_accuracy_with_config(b_eff_accs, cfg);
        self.white.opening_acc = opt_avg(&w_open);
        self.white.middlegame_acc = opt_avg(&w_mid);
        self.white.endgame_acc = opt_avg(&w_end);
        self.black.opening_acc = opt_avg(&b_open);
        self.black.middlegame_acc = opt_avg(&b_mid);
        self.black.endgame_acc = opt_avg(&b_end);
        self.white.acpl = avg(w_eff_cpl);
        self.black.acpl = avg(b_eff_cpl);
        self.white.est_rating = estimate_rating_for_len(self.white.accuracy, self.white.acpl, w_eff_accs.len());
        self.black.est_rating = estimate_rating_for_len(self.black.accuracy, self.black.acpl, b_eff_accs.len());
    }

    /// White-perspective score at ply `p` for the eval graph and eval bar.
    pub fn white_score_at(&self, game: &GameRecord, ply: usize) -> Option<Score> {
        let line = self.positions.get(ply)?.as_ref()?.first()?;
        let white_turn = game.positions.get(ply)?.turn() == Color::White;
        Some(line.score.for_white(white_turn))
    }
}

fn practical_win_percent(score: Score) -> f64 {
    match score {
        Score::Mate(0) => 0.0,
        Score::Mate(n) if n > 0 => (100.0 - (n.min(20) as f64) * 0.1).max(98.0),
        Score::Mate(n) => ((-n).min(20) as f64 * 0.1).min(2.0),
        Score::Cp(c) => {
            // Universal Lichess logistic curve (consistent across all ratings).
            let k = 0.003_682_08;
            let cp = c.clamp(-1000, 1000) as f64;
            50.0 + 50.0 * (2.0 / (1.0 + (-k * cp).exp()) - 1.0)
        }
    }
}

/// Continuous move accuracy in `0.0..=100.0` with `acc(0.0) == 100.0` and no step discontinuity.
fn move_accuracy(is_best_move: bool, loss: f64, cfg: &ClassificationConfig) -> f64 {
    if is_best_move || !loss.is_finite() || loss <= 0.0 {
        return 100.0;
    }
    let k = if cfg.acc_decay_k.is_finite() {
        cfg.acc_decay_k.clamp(0.01, 0.20)
    } else {
        0.056
    };
    (103.1668 * (-k * loss).exp() - 3.1668).clamp(0.0, 100.0)
}

#[cfg(test)]
fn combined_accuracy(items: &[(f64, f64)]) -> f64 {
    combined_accuracy_with_config(items, &ClassificationConfig::default())
}

fn combined_accuracy_with_config(items: &[(f64, f64)], cfg: &ClassificationConfig) -> f64 {
    if items.is_empty() {
        return 0.0;
    }
    let cfg = cfg.sanitized();
    let floor = cfg.harmonic_floor;
    let w_ratio = cfg.acc_weighted_ratio;
    let mut w_sum = 0.0;
    let mut v_sum = 0.0;
    let mut h_denom = 0.0;
    let mut valid_count = 0usize;
    for &(raw_acc, raw_w) in items {
        if !raw_acc.is_finite() || !raw_w.is_finite() || raw_w <= 0.0 {
            continue;
        }
        let acc = raw_acc.clamp(0.0, 100.0);
        let w = raw_w;
        let clamped = acc.max(floor);
        w_sum += w;
        v_sum += acc * w;
        h_denom += 1.0 / clamped;
        valid_count += 1;
    }
    if valid_count == 0 {
        return 0.0;
    }
    let weighted = v_sum / w_sum.max(1e-6);
    let harmonic = (valid_count as f64) / h_denom.max(1e-6);
    (weighted * w_ratio + harmonic * (1.0 - w_ratio)).clamp(0.0, 100.0)
}

fn window_stddev(series: &[Option<f64>], idx: usize, window: usize) -> f64 {
    if series.len() < 2 {
        return 0.0;
    }
    let half = window / 2;
    let start = idx.saturating_sub(half);
    let end = (idx + window - half + 1).min(series.len());
    let mut count = 0usize;
    let mut sum = 0.0;
    for v in series[start..end].iter().copied().flatten() {
        count += 1;
        sum += v;
    }
    if count < 2 {
        return 0.0;
    }
    let mean = sum / count as f64;
    let var = series[start..end]
        .iter()
        .copied()
        .flatten()
        .map(|v| (v - mean) * (v - mean))
        .sum::<f64>()
        / count as f64;
    var.sqrt()
}

fn opt_avg(v: &[f64]) -> Option<f64> {
    if v.is_empty() {
        None
    } else {
        Some(avg(v))
    }
}

fn estimate_rating_for_len(accuracy: f64, acpl: f64, scored_moves: usize) -> u32 {
    let raw = estimate_rating(accuracy, acpl);
    if raw == 0 || scored_moves == 0 || scored_moves >= 15 {
        return raw;
    }
    // Dampen extreme ratings on very short games (< 15 scored moves).
    let t = (scored_moves as f64 / 15.0).clamp(0.25, 1.0);
    let anchor = 1500.0;
    (anchor + (raw as f64 - anchor) * t).clamp(400.0, 2900.0).round() as u32
}

fn estimate_rating(accuracy: f64, acpl: f64) -> u32 {
    if accuracy <= 0.0 {
        return 0;
    }
    let acc = accuracy.clamp(0.0, 100.0);
    // Smooth piecewise-linear calibration anchored to standard chess accuracy-to-Elo benchmarks:
    // ~50% -> 700, ~70% -> 1250, ~80% -> 1650, ~90% -> 2150, ~96% -> 2550, ~99% -> 2850.
    const KNOTS: [(f64, f64); 9] = [
        (0.0, 400.0),
        (35.0, 500.0),
        (50.0, 700.0),
        (70.0, 1250.0),
        (80.0, 1650.0),
        (90.0, 2150.0),
        (96.0, 2550.0),
        (99.0, 2850.0),
        (100.0, 2900.0),
    ];
    let mut base = 2900.0;
    for w in KNOTS.windows(2) {
        let (x0, y0) = w[0];
        let (x1, y1) = w[1];
        if acc <= x1 {
            let t = ((acc - x0) / (x1 - x0)).clamp(0.0, 1.0);
            base = y0 + t * (y1 - y0);
            break;
        }
    }
    // Blend cleanly with ACPL deviation relative to expected ACPL at this accuracy level.
    let expected_acpl = (100.0 - acc) * 2.1;
    let acpl_adj = if acpl > expected_acpl {
        -((acpl - expected_acpl) * 1.6).min(200.0)
    } else {
        ((expected_acpl - acpl) * 0.6).min(45.0)
    };
    (base + acpl_adj).clamp(400.0, 2900.0).round() as u32
}

fn avg(v: &[f64]) -> f64 {
    if v.is_empty() {
        0.0
    } else {
        v.iter().sum::<f64>() / v.len() as f64
    }
}

fn role_label(r: Role) -> &'static str {
    match r {
        Role::Pawn => "Pawn",
        Role::Knight => "Knight",
        Role::Bishop => "Bishop",
        Role::Rook => "Rook",
        Role::Queen => "Queen",
        Role::King => "King",
    }
}

/// Strict factual context for classifying a single played move.
pub struct MoveContext {
    pub ply: usize,
    pub legal_count: usize,
    pub win_before: f64,
    pub win_after: f64,
    pub loss: f64,
    pub sharpness: f64,
    pub is_best_move: bool,
    pub is_book: bool,
    pub is_simple_recapture: bool,
    pub is_check_after: bool,
    pub is_stalemate_after: bool,
    pub leads_to_stalemate: bool,
    pub material_diff_before: i32,
    pub stalemate_sac_already_awarded: bool,
    pub has_multipv: bool,
    pub has_sacrifice: bool,
    pub sacrifice_role: Option<Role>,
    pub sacrifice_motif: Option<SacrificeMotif>,
    pub quiet_brilliant: Option<SacrificeMotif>,
    pub is_piece_sac: bool,
    pub is_indirect_sac: bool,
    pub is_low_delta_exchange_sac: bool,
    pub repeated_sac: bool,
    pub sac_has_payoff: bool,
    pub forces_mate: bool,
    pub fastest_short_mate: bool,
    pub discovers_undefended_queen: bool,
    pub undefended_pin_blunder: bool,
    pub allows_mate: bool,
    pub missed_mate: bool,
    pub opp_favored_after: bool,
    pub prev_loss: f64,
    pub prev_was_bad: bool,
    pub best_move_wins_material_or_tactic: bool,
    pub saves_forced_mate: bool,
    /// Stored for context/analytics only; move classification is intentionally objective
    /// and Elo-agnostic (matching Chesskit rather than Chess.com's rating-based boost).
    pub player_elo: u32,
}

/// Evaluates every MoveClass in strict priority order where all conditions of a class must hold.
/// Returns true when `played` clears a line for a friendly sliding piece onto either:
/// - an undefended enemy queen (e.g. `17. Bh7+! Kxh7 18. Qxd4`), or
/// - an undefended enemy rook when the moving/sacrificed piece is worth less than a rook
///   (e.g. bishop or knight discovery with check).
fn discovers_undefended_enemy_queen_or_rook(
    board_before: &shakmaty::Board,
    board_after: &shakmaty::Board,
    played: &Move,
    mover: Color,
) -> bool {
    let Some(from_sq) = played.from() else {
        return false;
    };
    let to_sq = played.to();
    let opp = mover.other();
    let opp_queens = board_after.queens() & board_after.by_color(opp);
    let allow_rook = matches!(played.role(), Role::Bishop | Role::Knight);
    let opp_rooks = if allow_rook {
        board_after.rooks() & board_after.by_color(opp)
    } else {
        shakmaty::Bitboard::EMPTY
    };
    let targets = opp_queens | opp_rooks;
    if targets.is_empty() {
        return false;
    }
    let friendly_sliders = (board_after.bishops() | board_after.rooks() | board_after.queens())
        & board_after.by_color(mover);
    let occ_after = board_after.occupied();
    let theirs_after = board_after.by_color(opp);

    for s_sq in friendly_sliders {
        if s_sq == from_sq || s_sq == to_sq {
            continue;
        }
        let Some(p_before) = board_before.piece_at(s_sq) else {
            continue;
        };
        if board_after.piece_at(s_sq) != Some(p_before) {
            continue;
        }
        let before_reach = board_before.attacks_from(s_sq);
        let after_reach = board_after.attacks_from(s_sq);
        if !after_reach.contains(from_sq) {
            continue;
        }
        let newly_hit = (after_reach & !before_reach) & targets;
        for t_sq in newly_hit {
            let undefended = (board_after.attacks_to(t_sq, opp, occ_after) & theirs_after).is_empty();
            if undefended {
                return true;
            }
        }
    }
    false
}

pub fn classify_move(ctx: &MoveContext, best_san: &str) -> (MoveClass, String) {
    classify_move_with_config(ctx, best_san, &ClassificationConfig::default())
}

pub fn classify_move_with_config(
    ctx: &MoveContext,
    best_san: &str,
    cfg: &ClassificationConfig,
) -> (MoveClass, String) {
    let cfg = cfg.sanitized();
    let cfg = &cfg;
    // 1. Forced (Only Move)
    if ctx.legal_count == 1 {
        return (MoveClass::Forced, "Only legal move available".to_string());
    }

    // 1b. Undefended pin capturable by the pinned enemy queen -> always Blunder when it loses value.
    if ctx.undefended_pin_blunder && !ctx.allows_mate && ctx.loss >= cfg.good_max_loss {
        return (
            MoveClass::Blunder,
            "Undefended pin; enemy queen can capture the pinning piece".to_string(),
        );
    }

    let second_best_win = if ctx.has_multipv {
        (ctx.win_before - ctx.sharpness).max(0.0)
    } else {
        ctx.win_before
    };

    // 2b. Defensive sacrifice saving an immediate forced mate -> always Best (never Brilliant/Great).
    if ctx.saves_forced_mate
        && ctx.is_piece_sac
        && (ctx.is_best_move || ctx.loss <= cfg.best_max_loss)
        && !ctx.allows_mate
        && !ctx.missed_mate
    {
        return (
            MoveClass::Best,
            "Sacrifice saving forced mate".to_string(),
        );
    }

    // 3. Brilliant (Sacrifice) — strict real sacrifices only, independent of player Elo
    let eval_held_or_close = ctx.is_best_move || ctx.loss <= cfg.brilliant_max_loss;
    let suppress_repeated_stalemate =
        ctx.stalemate_sac_already_awarded && ctx.leads_to_stalemate;

    // 3a. Stalemate sacrifice saving a losing position (requires uniqueness; allows Queen recapture).
    let is_losing_for_stalemate =
        ctx.win_before <= 32.0 || (ctx.material_diff_before <= -300 && ctx.win_before <= 55.0);
    let stalemate_sharp_ok = !ctx.has_multipv
        || (if ctx.win_before > 32.0 {
            ctx.sharpness >= 15.0
        } else {
            ctx.sharpness >= 12.0
        });
    if !suppress_repeated_stalemate
        && !ctx.repeated_sac
        && ctx.leads_to_stalemate
        && is_losing_for_stalemate
        && stalemate_sharp_ok
        && (ctx.has_sacrifice || ctx.is_stalemate_after)
        && ctx.win_after >= 45.0
        && ctx.win_after <= 58.0
        && eval_held_or_close
        && !ctx.allows_mate
        && !ctx.missed_mate
    {
        return (
            MoveClass::Brilliant,
            "Stalemate sacrifice saving a lost position".to_string(),
        );
    }

    let valid_pre_state = ctx.win_before >= 28.0
        || (ctx.win_after >= 46.0 && ctx.win_after >= ctx.win_before + 10.0);
    let is_unique_fastest_mate_sac = ctx.fastest_short_mate
        && ctx.is_piece_sac
        && ctx.sacrifice_role != Some(Role::Pawn)
        && ctx.is_check_after;
    let is_discovered_queen_sac = ctx.discovers_undefended_queen
        && ctx.is_piece_sac
        && ctx.sacrifice_role != Some(Role::Pawn)
        && ctx.is_check_after;
    let not_trivially_won_for_sac = if is_unique_fastest_mate_sac || is_discovered_queen_sac {
        true
    } else if ctx.has_multipv {
        second_best_win <= 85.0
            || (ctx.forces_mate && second_best_win <= 90.0 && ctx.sharpness >= 8.0)
    } else {
        ctx.win_before <= 86.0 || (ctx.is_best_move && ctx.forces_mate && ctx.win_before <= 92.0)
    };
    let maintains_non_losing = ctx.forces_mate || (!ctx.opp_favored_after && ctx.win_after >= 46.0);
    let sac_valid_payoff = ctx.sac_has_payoff;
    let base_sharp = cfg.brilliant_min_sharpness.max(4.0);
    let min_sharp = if ctx.ply < 8 && !ctx.forces_mate {
        base_sharp + 4.0
    } else {
        base_sharp
    };
    let required_sharp = if ctx.is_low_delta_exchange_sac {
        min_sharp.max(10.0)
    } else {
        min_sharp
    };
    let clearly_unique_or_forcing =
        if !ctx.has_multipv || is_unique_fastest_mate_sac || is_discovered_queen_sac {
            true
        } else {
        ctx.sharpness >= required_sharp
            || (ctx.forces_mate && ctx.sharpness >= (required_sharp * 0.75).max(6.0))
            || (ctx.is_check_after
                && ctx.sharpness >= (required_sharp * 0.65).max(5.0)
                && !ctx.is_low_delta_exchange_sac)
            || (ctx.is_best_move
                && ctx.ply >= 8
                && !ctx.is_low_delta_exchange_sac
                && ctx.sharpness >= 4.0)
    };
    if !suppress_repeated_stalemate
        && !ctx.repeated_sac
        && eval_held_or_close
        && ctx.is_piece_sac
        && ctx.sacrifice_role != Some(Role::Pawn)
        && sac_valid_payoff
        && !ctx.allows_mate
        && !ctx.missed_mate
        && (!ctx.is_simple_recapture || ctx.is_indirect_sac)
        && valid_pre_state
        && maintains_non_losing
        && not_trivially_won_for_sac
        && clearly_unique_or_forcing
    {
        let rname = ctx.sacrifice_role.map(role_label).unwrap_or("Piece");
        let base_reason = if ctx.forces_mate {
            format!("{rname} sacrifice leading to forced mate")
        } else if ctx.win_before < 46.0 {
            format!("{rname} sacrifice saving the position")
        } else if ctx.win_after >= 60.0 {
            format!("{rname} sacrifice maintaining winning attack")
        } else if ctx.is_check_after {
            format!("Forcing {rname} sacrifice with check")
        } else {
            format!("{rname} sacrifice maintaining strong advantage")
        };
        let reason = match ctx.sacrifice_motif {
            Some(SacrificeMotif::PawnSacrifice) | None => base_reason,
            Some(m) => format!("{base_reason} ({})", m.label()),
        };
        return (MoveClass::Brilliant, reason);
    }

    // 3b. Quiet Brilliant — trapped attacked enemy Queen/Rook, uniquely forcing quiet mating move,
    //     underpromotion, or poisoned pinned-recapturer pseudo-sacrifice.
    if let Some(qmotif) = ctx.quiet_brilliant {
        let motif_ok = match qmotif {
            SacrificeMotif::QuietMate => ctx.forces_mate && ctx.sharpness >= 18.0,
            SacrificeMotif::TrappedPiece => ctx.sharpness >= 10.0,
            SacrificeMotif::Underpromotion => ctx.sharpness >= 12.0,
            SacrificeMotif::PoisonedPiece
            | SacrificeMotif::Deflection
            | SacrificeMotif::Decoy
            | SacrificeMotif::DecoyFork
            | SacrificeMotif::Interference
            | SacrificeMotif::Clearance
            | SacrificeMotif::PawnSacrifice
            | SacrificeMotif::StalemateSacrifice => false,
        };
        let quiet_not_trivially_won = if ctx.has_multipv {
            second_best_win <= 82.0
        } else {
            ctx.win_before <= 86.0
        };
        let quiet_win_after_ok = ctx.win_after >= 50.0
            || (qmotif == SacrificeMotif::Underpromotion
                && ctx.win_after >= 46.0
                && ctx.win_before <= 40.0);
        if !suppress_repeated_stalemate
            && !ctx.repeated_sac
            && motif_ok
            && (ctx.is_best_move || ctx.loss <= cfg.best_max_loss)
            && !ctx.allows_mate
            && !ctx.missed_mate
            && !ctx.is_simple_recapture
            && valid_pre_state
            && quiet_win_after_ok
            && quiet_not_trivially_won
        {
            return (
                MoveClass::Brilliant,
                format!("{} securing decisive advantage", qmotif.label()),
            );
        }
    }

    // 3c. Book (Theory) — placed after Brilliant so genuine opening sacrifices
    //     (e.g. Damiano 3. Nxe5!) are recognized as Brilliant rather than masked by Book.
    if ctx.is_book && ctx.loss <= cfg.book_max_loss && !ctx.allows_mate && !ctx.missed_mate {
        return (MoveClass::Book, "Standard opening book theory".to_string());
    }

    // 4. Great (Critical) — unique winning, saving, or opponent-punishing moves.
    let not_trivially_won_for_great = ctx.has_multipv && second_best_win <= 82.0;
    let punishing_opp_error =
        ctx.prev_loss >= 20.0 && ctx.sharpness >= 12.0 && ctx.win_after >= 65.0;
    if (ctx.is_best_move || ctx.loss <= cfg.best_max_loss)
        && (ctx.sharpness >= cfg.great_min_sharpness || punishing_opp_error)
        && ctx.win_before >= 25.0
        && not_trivially_won_for_great
        && !ctx.is_simple_recapture
        && !ctx.allows_mate
        && !ctx.missed_mate
    {
        let reason = if ctx.forces_mate {
            "Only move forcing checkmate".to_string()
        } else if punishing_opp_error && ctx.sharpness < cfg.great_min_sharpness {
            format!("Punished opponent error (alternatives drop {:.0}%)", ctx.sharpness)
        } else {
            format!("Only move to keep control (alternatives drop {:.0}%)", ctx.sharpness)
        };
        return (MoveClass::Great, reason);
    }

    // 5. Best (Top Move)
    if (ctx.is_best_move || ctx.loss <= cfg.best_max_loss) && !ctx.allows_mate && !ctx.missed_mate {
        return (MoveClass::Best, "Engine's top choice".to_string());
    }

    // 6. Excellent (Strong)
    if ctx.loss <= cfg.excellent_max_loss && !ctx.allows_mate && !ctx.missed_mate {
        return (MoveClass::Excellent, format!("Strong move (loss {:.1}%)", ctx.loss));
    }

    // 7. Good (Solid)
    if ctx.loss <= cfg.good_max_loss && !ctx.allows_mate && !ctx.missed_mate {
        return (MoveClass::Good, format!("Solid move (loss {:.1}%)", ctx.loss));
    }

    // 8a. Blunder (Fatal) — stalemating a winning position or allowing forced mate (unless already dead-lost)
    if ctx.is_stalemate_after && ctx.win_before >= 70.0 && !ctx.is_best_move {
        return (
            MoveClass::Blunder,
            format!("Stalemate blunder; {best_san} was winning"),
        );
    }
    if ctx.allows_mate && ctx.win_before > 12.0 {
        return (
            MoveClass::Blunder,
            format!("Allows forced mate; {best_san} was required"),
        );
    }

    // Crushing-position guard: if still completely winning (win_after >= crushing_guard_win),
    // NEVER classify as Blunder; cap at Inaccuracy (or Mistake if missed forced mate).
    if ctx.win_after >= cfg.crushing_guard_win {
        if ctx.missed_mate {
            return (
                MoveClass::Mistake,
                format!("Missed forced mate with {best_san} (still winning)"),
            );
        }
        return (
            MoveClass::Inaccuracy,
            format!("Slight inaccuracy in winning position; better was {best_san}"),
        );
    }

    // Still-clearly-ahead guard (ahead_guard_win <= win_after < crushing_guard_win): never Blunder.
    if ctx.win_after >= cfg.ahead_guard_win {
        if !ctx.missed_mate
            && ctx.prev_was_bad
            && ctx.prev_loss >= cfg.miss_min_prev_loss
            && ctx.loss >= cfg.inaccuracy_max_loss
        {
            return (
                MoveClass::Miss,
                format!("Missed opponent error (win% drop {:.1}%); best was {best_san}", ctx.loss),
            );
        }
        if ctx.missed_mate {
            return (
                MoveClass::Miss,
                format!("Missed forced mate with {best_san}"),
            );
        }
        if ctx.loss <= cfg.inaccuracy_max_loss {
            return (
                MoveClass::Inaccuracy,
                format!("Slight inaccuracy in winning position; better was {best_san}"),
            );
        }
        return (
            MoveClass::Mistake,
            format!("Inaccurate conversion in winning position; {best_san} was cleaner"),
        );
    }

    // Already-lost guard (win_before <= lost_guard_win): never Blunder.
    if ctx.win_before <= cfg.lost_guard_win {
        if ctx.win_before <= 12.0 || ctx.loss <= cfg.inaccuracy_max_loss {
            return (
                MoveClass::Inaccuracy,
                format!("Slight inaccuracy in difficult position; better was {best_san}"),
            );
        }
        return (
            MoveClass::Mistake,
            format!("Mistake in difficult position; {best_san} offered more resistance"),
        );
    }

    let effective_blunder_loss = if ctx.win_before <= 34.0 {
        cfg.blunder_min_loss + 3.0
    } else {
        cfg.blunder_min_loss
    };

    // 8b. Blunder — blew forced mate into a drawn or losing position
    if ctx.missed_mate && ctx.win_after <= 55.0 {
        return (
            MoveClass::Blunder,
            format!("Blunder: missed forced mate with {best_san}"),
        );
    }

    // 8c. Blunder — piece-hanging blunder (direct, indirect, or PV loss of a piece; exclude pawns).
    //     Pure eval drops without losing a piece, allowing mate, blowing mate, or stalemating
    //     never trigger Blunder; they fall through to Miss / Inaccuracy / Mistake.
    let sac_blunder_loss = (effective_blunder_loss * 0.88).max(cfg.inaccuracy_max_loss + 4.0);
    if ctx.is_piece_sac
        && ctx.sacrifice_role != Some(Role::Pawn)
        && ctx.win_before >= 35.0
        && ctx.loss >= sac_blunder_loss
        && ctx.win_after < 45.0
    {
        return (
            MoveClass::Blunder,
            format!("Blunder losing material (win% drop {:.0}%); best was {best_san}", ctx.loss),
        );
    }

    // 9. Miss (Missed forced mate staying clearly better, missed opponent error,
    //    or missed clear high-swing tactical/material opportunity)
    if ctx.missed_mate && ctx.win_after > 55.0 {
        return (
            MoveClass::Miss,
            format!("Missed forced mate with {best_san}"),
        );
    }
    let pre_opp_err_win = (ctx.win_before - ctx.prev_loss).max(0.0);
    if ctx.prev_was_bad
        && ctx.prev_loss >= cfg.miss_min_prev_loss
        && ctx.win_before >= 52.0
        && (ctx.win_after >= 35.0 || ctx.win_after + 6.0 >= pre_opp_err_win)
        && !(ctx.is_piece_sac
            && ctx.sacrifice_role != Some(Role::Pawn)
            && ctx.win_after + 8.0 < pre_opp_err_win)
        && ctx.loss >= cfg.inaccuracy_max_loss
    {
        return (
            MoveClass::Miss,
            format!("Missed opponent error (win% drop {:.1}%); best was {best_san}", ctx.loss),
        );
    }
    if ctx.best_move_wins_material_or_tactic
        && ctx.loss > cfg.inaccuracy_max_loss
        && ctx.win_before >= 55.0
        && !ctx.missed_mate
        && !(ctx.is_piece_sac && ctx.sacrifice_role != Some(Role::Pawn))
    {
        return (
            MoveClass::Miss,
            format!("Missed tactical/material chance (win% drop {:.1}%); best was {best_san}", ctx.loss),
        );
    }

    // 10. Inaccuracy — slight eval drop
    if ctx.loss > cfg.good_max_loss && ctx.loss <= cfg.inaccuracy_max_loss && !ctx.missed_mate {
        return (
            MoveClass::Inaccuracy,
            format!("Slight inaccuracy; better was {best_san}"),
        );
    }

    // 11. Mistake (Error) — meaningful eval damage below the blunder threshold
    let msg = if ctx.missed_mate {
        format!("Missed forced mate with {best_san}")
    } else {
        format!("Mistake (win% drop {:.0}%); {best_san} was much stronger", ctx.loss)
    };
    (MoveClass::Mistake, msg)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::GameSource;
    use crate::pgn::parse_pgn;
    use shakmaty::san::San;
    use std::path::PathBuf;

    fn base_ctx() -> MoveContext {
        MoveContext {
            ply: 10,
            legal_count: 25,
            win_before: 55.0,
            win_after: 55.0,
            loss: 0.0,
            sharpness: 3.0,
            is_best_move: false,
            is_book: false,
            is_simple_recapture: false,
            is_check_after: false,
            is_stalemate_after: false,
            leads_to_stalemate: false,
            material_diff_before: 0,
            stalemate_sac_already_awarded: false,
            has_multipv: true,
            has_sacrifice: false,
            sacrifice_role: None,
            sacrifice_motif: None,
            quiet_brilliant: None,
            is_piece_sac: false,
            is_indirect_sac: false,
            is_low_delta_exchange_sac: false,
            repeated_sac: false,
            sac_has_payoff: false,
            forces_mate: false,
            fastest_short_mate: false,
            discovers_undefended_queen: false,
            undefended_pin_blunder: false,
            allows_mate: false,
            missed_mate: false,
            opp_favored_after: false,
            prev_loss: 0.0,
            prev_was_bad: false,
            best_move_wins_material_or_tactic: false,
            saves_forced_mate: false,
            player_elo: 1400,
        }
    }

    #[test]
    fn classify_all_move_states() {
        // 1. Forced
        let mut c = base_ctx();
        c.legal_count = 1;
        assert_eq!(classify_move(&c, "Kh1").0, MoveClass::Forced);

        // 2. Book (up to 6.5% loss allowed for gambits/theory)
        let mut c = base_ctx();
        c.is_book = true;
        c.loss = 5.5;
        assert_eq!(classify_move(&c, "f4").0, MoveClass::Book);

        // 3. Brilliant (works at ANY Elo, including 2600 GM!)
        let mut c = base_ctx();
        c.player_elo = 2600;
        c.is_best_move = true;
        c.is_piece_sac = true;
        c.sacrifice_role = Some(Role::Knight);
        c.sac_has_payoff = true;
        c.win_after = 65.0;
        c.sharpness = 10.0;
        let (cls, reason) = classify_move(&c, "Nxf7+");
        assert_eq!(cls, MoveClass::Brilliant);
        assert!(reason.contains("Knight sacrifice"));

        // 4. Great
        let mut c = base_ctx();
        c.is_best_move = true;
        c.sharpness = 18.0;
        assert_eq!(classify_move(&c, "Qd5").0, MoveClass::Great);

        // 5. Best
        let mut c = base_ctx();
        c.is_best_move = true;
        assert_eq!(classify_move(&c, "Nf3").0, MoveClass::Best);

        // 6. Excellent
        let mut c = base_ctx();
        c.loss = 1.5;
        assert_eq!(classify_move(&c, "Be2").0, MoveClass::Excellent);

        // 7. Good
        let mut c = base_ctx();
        c.loss = 4.0;
        assert_eq!(classify_move(&c, "O-O").0, MoveClass::Good);

        // 8. Blunder (allows mate even at ply < 4, e.g. Fool's Mate 2. g4??)
        let mut c = base_ctx();
        c.ply = 2;
        c.is_book = true;
        c.loss = 48.0;
        c.win_after = 0.0;
        c.allows_mate = true;
        assert_eq!(classify_move(&c, "d4").0, MoveClass::Blunder);

        // 8b. Large eval drop (26% loss) without losing a piece -> Mistake (Blunder requires piece loss or mate/stalemate)
        let mut c = base_ctx();
        c.win_before = 55.0;
        c.win_after = 29.0;
        c.loss = 26.0;
        c.has_sacrifice = false;
        assert_eq!(classify_move(&c, "c5").0, MoveClass::Mistake);

        // 8b2. Missed capture/tactic exceeding inaccuracy_max_loss -> Miss
        let mut c = base_ctx();
        c.win_before = 60.0;
        c.win_after = 48.0;
        c.loss = 12.0;
        c.best_move_wins_material_or_tactic = true;
        assert_eq!(classify_move(&c, "Qxe5").0, MoveClass::Miss);

        // 8b3. Mild inaccuracy (6% loss) stays Inaccuracy even if best move was a capture/check
        let mut c = base_ctx();
        c.win_before = 56.0;
        c.win_after = 50.0;
        c.loss = 6.0;
        c.best_move_wins_material_or_tactic = true;
        assert_eq!(classify_move(&c, "Nxe5").0, MoveClass::Inaccuracy);

        // 8c. Unjustified hanging piece (is_piece_sac && win_before >= 28 && loss >= sac_blunder_loss && win_after < 45%)
        let mut c = base_ctx();
        c.win_before = 58.0;
        c.win_after = 35.0;
        c.loss = 23.0;
        c.has_sacrifice = true;
        c.is_piece_sac = true;
        assert_eq!(classify_move(&c, "Nf3").0, MoveClass::Blunder);

        // 9. Miss (after opponent bad move, still playable in [35%, 62%))
        let mut c = base_ctx();
        c.prev_was_bad = true;
        c.prev_loss = 16.0;
        c.win_before = 72.0;
        c.win_after = 55.0;
        c.loss = 17.0;
        assert_eq!(classify_move(&c, "Qxd7").0, MoveClass::Miss);

        // 10. Inaccuracy
        let mut c = base_ctx();
        c.loss = 7.5;
        assert_eq!(classify_move(&c, "Re1").0, MoveClass::Inaccuracy);

        // 11. Mistake
        let mut c = base_ctx();
        c.loss = 14.0;
        assert_eq!(classify_move(&c, "Rad1").0, MoveClass::Mistake);
    }

    #[test]
    fn defensive_and_mating_brilliant_sacrifices() {
        // Defensive saving sacrifice from a worse position (win_before = 30 -> win_after = 48)
        let mut c = base_ctx();
        c.is_best_move = true;
        c.is_piece_sac = true;
        c.sacrifice_role = Some(Role::Rook);
        c.sac_has_payoff = true;
        c.win_before = 30.0;
        c.win_after = 48.0;
        c.sharpness = 18.0;
        let (cls, reason) = classify_move(&c, "Rxf3+");
        assert_eq!(cls, MoveClass::Brilliant);
        assert!(reason.contains("Rook sacrifice saving the position"), "got: {reason}");

        // Forced-mate sacrifice when alternative isn't already crushing
        let mut c = base_ctx();
        c.is_best_move = true;
        c.is_piece_sac = true;
        c.sacrifice_role = Some(Role::Bishop);
        c.sac_has_payoff = true;
        c.forces_mate = true;
        c.win_before = 100.0;
        c.win_after = 100.0;
        c.sharpness = 45.0;
        let (cls, reason) = classify_move(&c, "Bxh7+");
        assert_eq!(cls, MoveClass::Brilliant);
        assert!(reason.contains("Bishop sacrifice leading to forced mate"), "got: {reason}");
    }

    #[test]
    fn quiet_brilliant_and_motif_labels_in_classification() {
        // Sacrifice with Deflection motif includes motif name in reason.
        let mut c = base_ctx();
        c.is_best_move = true;
        c.is_piece_sac = true;
        c.sacrifice_role = Some(Role::Queen);
        c.sacrifice_motif = Some(SacrificeMotif::Deflection);
        c.sac_has_payoff = true;
        c.forces_mate = true;
        c.win_after = 100.0;
        c.sharpness = 40.0;
        let (cls, reason) = classify_move(&c, "Qb8+");
        assert_eq!(cls, MoveClass::Brilliant);
        assert!(reason.contains("Deflection"), "got: {reason}");

        // Quiet mating attack with high sharpness classifies as Brilliant.
        let mut q = base_ctx();
        q.is_best_move = true;
        q.quiet_brilliant = Some(SacrificeMotif::QuietMate);
        q.forces_mate = true;
        q.win_before = 85.0;
        q.win_after = 100.0;
        q.sharpness = 30.0;
        let (cls, reason) = classify_move(&q, "Qg6");
        assert_eq!(cls, MoveClass::Brilliant);
        assert!(reason.contains("Quiet mating attack"), "got: {reason}");

        // Quiet trapped piece classifies as Brilliant when sharp and not trivially won.
        let mut t = base_ctx();
        t.is_best_move = true;
        t.quiet_brilliant = Some(SacrificeMotif::TrappedPiece);
        t.win_before = 58.0;
        t.win_after = 82.0;
        t.sharpness = 22.0;
        let (cls, reason) = classify_move(&t, "Bf1");
        assert_eq!(cls, MoveClass::Brilliant);
        assert!(reason.contains("Trapped piece"), "got: {reason}");
    }

    #[test]
    fn stalemate_sacrifice_awards_brilliant_only_once() {
        // First stalemate sacrifice in a losing position -> Brilliant.
        let mut c = base_ctx();
        c.is_best_move = true;
        c.has_sacrifice = true;
        c.is_piece_sac = true;
        c.sacrifice_role = Some(Role::Rook);
        c.leads_to_stalemate = true;
        c.material_diff_before = -500;
        c.win_before = 20.0;
        c.win_after = 50.0;
        c.sharpness = 25.0;
        c.stalemate_sac_already_awarded = false;
        let (cls, reason) = classify_move(&c, "Rg7");
        assert_eq!(cls, MoveClass::Brilliant);
        assert!(reason.contains("Stalemate sacrifice"), "got: {reason}");

        // Second repeated stalemate sacrifice after opponent declined -> NOT Brilliant.
        c.win_before = 50.0;
        c.stalemate_sac_already_awarded = true;
        let (cls2, _) = classify_move(&c, "Rg6");
        assert_ne!(cls2, MoveClass::Brilliant, "Repeated stalemate sacrifice must not be Brilliant");

        // Winning/equal position (not losing, not down material) -> NOT Stalemate sacrifice.
        let mut w = base_ctx();
        w.is_best_move = true;
        w.has_sacrifice = true;
        w.leads_to_stalemate = true;
        w.material_diff_before = 0;
        w.win_before = 50.0;
        w.win_after = 50.0;
        w.stalemate_sac_already_awarded = false;
        let (cls3, reason3) = classify_move(&w, "Rg7");
        assert_ne!(cls3, MoveClass::Brilliant, "Non-losing stalemate sac must not be Brilliant: {reason3}");
    }

    #[test]
    fn missed_mate_miss_vs_blunder_and_crushing_guard() {
        // Missed forced mate into a losing position -> Blunder
        let mut c = base_ctx();
        c.win_before = 100.0;
        c.win_after = 30.0;
        c.loss = 70.0;
        c.missed_mate = true;
        let (cls, reason) = classify_move(&c, "Qh7#");
        assert_eq!(cls, MoveClass::Blunder);
        assert!(reason.to_lowercase().contains("missed forced mate"));

        // Missed forced mate keeping playable/better position -> Miss
        let mut c = base_ctx();
        c.win_before = 100.0;
        c.win_after = 62.0;
        c.loss = 38.0;
        c.missed_mate = true;
        let (cls, reason) = classify_move(&c, "Qh7#");
        assert_eq!(cls, MoveClass::Miss);
        assert!(reason.to_lowercase().contains("missed forced mate"));

        // Missed forced mate while still completely crushing (>= 86%) -> capped at Mistake, NEVER Blunder
        let mut c = base_ctx();
        c.win_before = 100.0;
        c.win_after = 93.0;
        c.loss = 7.0;
        c.missed_mate = true;
        assert_eq!(classify_move(&c, "Qh7#").0, MoveClass::Mistake);

        // Still crushing (+6 instead of +12, win_after >= 86%) -> capped at Inaccuracy, NEVER Blunder
        let mut c = base_ctx();
        c.win_before = 99.0;
        c.win_after = 88.5;
        c.loss = 10.5;
        assert_eq!(classify_move(&c, "Qd7").0, MoveClass::Inaccuracy);
    }

    #[test]
    fn checkmate_delivery_is_never_missed_mate() {
        // Fool's Mate: 1. f3 e5 2. g4?? Qh4#
        let pgn = "[Event \"Test\"]\n1. f3 e5 2. g4 Qh4# 0-1";
        let parsed = parse_pgn(pgn);
        let game = GameRecord::from_pgn(&parsed[0], GameSource::Pgn).unwrap();
        let book = OpeningBook::default();
        let mut rev = GameReview::empty(game.len());

        let m_d4 = San::from_ascii(b"d4").unwrap().to_move(&game.positions[2]).unwrap();
        let m_qh4 = game.moves[3].clone();
        rev.positions[0] = Some(vec![PvLine { score: Score::Cp(20), depth: 12, pv: vec![] }]);
        rev.positions[1] = Some(vec![PvLine { score: Score::Cp(50), depth: 12, pv: vec![] }]);
        rev.positions[2] = Some(vec![PvLine { score: Score::Cp(-40), depth: 12, pv: vec![m_d4] }]);
        // After 2. g4, Black has Mate(1) with Qh4#; second-best is equal
        let alt_nf6 = San::from_ascii(b"Nf6").unwrap().to_move(&game.positions[3]).unwrap();
        rev.positions[3] = Some(vec![
            PvLine { score: Score::Mate(1), depth: 12, pv: vec![m_qh4] },
            PvLine { score: Score::Cp(40), depth: 12, pv: vec![alt_nf6] },
        ]);
        // After 2... Qh4#, terminal score is Score::Mate(0)
        rev.positions[4] = Some(vec![PvLine { score: Score::Mate(0), depth: 0, pv: vec![] }]);

        rev.recompute(&game, &book);

        // 2. g4?? at ply 2 MUST be Blunder!
        let g4 = rev.moves[2].as_ref().unwrap();
        assert_eq!(g4.class, MoveClass::Blunder, "2. g4?? allowing mate in 1 must be Blunder");

        // 2... Qh4# MUST NOT be classified as bad / missed mate; should be Great/Best with 100% accuracy!
        let qh4 = rev.moves[3].as_ref().unwrap();
        assert!(
            matches!(qh4.class, MoveClass::Great | MoveClass::Best | MoveClass::Brilliant),
            "Delivering checkmate Qh4# must be Great/Best/Brilliant, got {:?} ({})",
            qh4.class,
            qh4.reason
        );
        assert_eq!(qh4.win_loss, 0.0);
        assert_eq!(qh4.accuracy, 100.0);
    }

    #[test]
    fn continuous_book_theory_does_not_retroactively_mark_out_of_book_moves() {
        // Load builtin fallback book (missing dir forces fallback)
        let book = OpeningBook::load_local(&PathBuf::from("__nonexistent_openings_dir__"));
        // 1. Nf3 (in book) 1... Nc6 (leaves fallback book) 2. e4 e5 3. Bc4 (transposes to Italian!)
        let pgn = "[Event \"Test\"]\n1. Nf3 Nc6 2. e4 e5 3. Bc4 *";
        let parsed = parse_pgn(pgn);
        let game = GameRecord::from_pgn(&parsed[0], GameSource::Pgn).unwrap();
        let mut rev = GameReview::empty(game.len());
        for i in 0..=game.len() {
            let best_mv = game.moves.get(i).cloned();
            rev.positions[i] = Some(vec![PvLine {
                score: Score::Cp(20),
                depth: 12,
                pv: best_mv.into_iter().collect(),
            }]);
        }
        rev.recompute(&game, &book);

        assert_eq!(rev.moves[0].as_ref().unwrap().class, MoveClass::Book);
        assert_ne!(rev.moves[1].as_ref().unwrap().class, MoveClass::Book);
        assert_ne!(
            rev.moves[4].as_ref().unwrap().class,
            MoveClass::Book,
            "Transposing back into book later must NOT mark moves as Book after leaving book"
        );
        assert_eq!(rev.opening_name.as_deref(), Some("Italian Game"));
        assert_eq!(rev.last_book_ply, 1);
    }

    #[test]
    fn classification_config_strict_vs_relaxed() {
        let mut c = base_ctx();
        c.loss = 4.0;
        assert_eq!(classify_move_with_config(&c, "Nf3", &ClassificationConfig::default()).0, MoveClass::Good);
        assert_eq!(classify_move_with_config(&c, "Nf3", &ClassificationConfig::strict()).0, MoveClass::Inaccuracy);
        assert_eq!(classify_move_with_config(&c, "Nf3", &ClassificationConfig::relaxed()).0, MoveClass::Good);
        assert_eq!(classify_move_with_config(&c, "Nf3", &ClassificationConfig::lichess()).0, MoveClass::Good);
        c.loss = 15.5;
        c.win_after = c.win_before - c.loss;
        assert_eq!(classify_move_with_config(&c, "Nf3", &ClassificationConfig::lichess()).0, MoveClass::Mistake);
        assert_eq!(classify_move_with_config(&c, "Nf3", &ClassificationConfig::default()).0, MoveClass::Mistake);
        c.is_piece_sac = true;
        c.sacrifice_role = Some(Role::Knight);
        assert_eq!(classify_move_with_config(&c, "Nf3", &ClassificationConfig::lichess()).0, MoveClass::Blunder);
    }

    #[test]
    fn zero_elo_bias_across_all_ratings() {
        for elo in [400, 800, 1200, 1600, 2000, 2500, 3000] {
            let mut c = base_ctx();
            c.player_elo = elo;
            c.is_best_move = true;
            c.is_piece_sac = true;
            c.sacrifice_role = Some(Role::Knight);
            c.sac_has_payoff = true;
            c.win_after = 65.0;
            c.sharpness = 10.0;
            assert_eq!(classify_move(&c, "Nxf7+").0, MoveClass::Brilliant, "elo={elo}");

            c.is_piece_sac = true;
            c.sacrifice_role = Some(Role::Knight);
            c.is_best_move = false;
            c.loss = 20.0;
            c.win_after = 35.0;
            assert_eq!(classify_move(&c, "Nxf7+").0, MoveClass::Blunder, "elo={elo}");

            c.is_piece_sac = false;
            c.sacrifice_role = None;
            assert_eq!(classify_move(&c, "Nxf7+").0, MoveClass::Mistake, "elo={elo}");
        }
    }

    #[test]
    fn classification_and_accuracy_are_strictly_monotonic_in_loss() {
        let cfg = ClassificationConfig::expected_points();
        let mut prev_rank = 0u8;
        let mut prev_acc = 100.0_f64;
        for step in 0..=400 {
            let loss = step as f64 * 0.1;
            let mut c = base_ctx();
            c.win_before = 60.0;
            c.win_after = (60.0 - loss).max(0.0);
            c.loss = loss;
            c.is_best_move = step == 0;
            let cls = classify_move_with_config(&c, "Nf3", &cfg).0;
            let rank = cls.severity_rank();
            assert!(
                rank >= prev_rank,
                "monotonicity violated at loss={loss:.1}: {:?} (rank {rank}) improved over prev_rank {prev_rank}",
                cls
            );
            prev_rank = rank;

            let acc = move_accuracy(c.is_best_move, loss, &cfg);
            assert!(
                acc <= prev_acc + 1e-9,
                "accuracy monotonicity violated at loss={loss:.1}: acc={acc} > prev_acc={prev_acc}"
            );
            prev_acc = acc;
        }
    }

    #[test]
    fn punishing_opponent_error_awards_great_even_below_standard_sharpness() {
        let mut c = base_ctx();
        c.is_best_move = true;
        c.prev_loss = 22.0;
        c.sharpness = 13.0; // below default great_min_sharpness (16.0)
        c.win_before = 72.0;
        c.win_after = 72.0;
        let (cls, reason) = classify_move(&c, "Bxf7+");
        assert_eq!(cls, MoveClass::Great, "got {cls:?}: {reason}");
        assert!(reason.contains("Punished opponent error"), "got: {reason}");
    }

    #[test]
    fn accuracy_continuity_and_nan_safety() {
        let cfg = ClassificationConfig::default();
        assert!((move_accuracy(true, 0.0, &cfg) - 100.0).abs() < 1e-9);
        assert!((move_accuracy(false, 0.0, &cfg) - 100.0).abs() < 1e-9);
        let a_004 = move_accuracy(false, 0.04, &cfg);
        let a_006 = move_accuracy(false, 0.06, &cfg);
        assert!((a_004 - a_006).abs() < 0.2, "no step jump around 0.05: {a_004} vs {a_006}");

        // Inverted / NaN config values are sanitized safely without panicking.
        let bad_cfg = ClassificationConfig {
            best_max_loss: 20.0,
            excellent_max_loss: 2.0,
            good_max_loss: f64::NAN,
            inaccuracy_max_loss: 1.0,
            blunder_min_loss: -5.0,
            harmonic_floor: f64::INFINITY,
            acc_weighted_ratio: 5.0,
            lost_guard_win: 90.0,
            ahead_guard_win: 30.0,
            crushing_guard_win: 10.0,
            ..Default::default()
        };
        let san = bad_cfg.sanitized();
        assert!(san.best_max_loss <= san.excellent_max_loss);
        assert!(san.excellent_max_loss <= san.good_max_loss);
        assert!(san.good_max_loss <= san.inaccuracy_max_loss);
        assert!(san.inaccuracy_max_loss <= san.blunder_min_loss);
        assert!(san.lost_guard_win <= san.ahead_guard_win);
        assert!(san.ahead_guard_win <= san.crushing_guard_win);

        let mixed = vec![(95.0, 1.0), (f64::NAN, 1.0), (80.0, f64::INFINITY), (85.0, -2.0)];
        let res = combined_accuracy_with_config(&mixed, &bad_cfg);
        assert!(res.is_finite() && (0.0..=100.0).contains(&res), "got {res}");
    }

    #[test]
    fn practical_win_percent_mate_continuity() {
        let cp1000 = practical_win_percent(Score::Cp(1000));
        let m20 = practical_win_percent(Score::Mate(20));
        let m5 = practical_win_percent(Score::Mate(5));
        let m1 = practical_win_percent(Score::Mate(1));
        assert!(cp1000 < m20 && m20 < m5 && m5 < m1 && m1 <= 100.0);

        let neg_cp1000 = practical_win_percent(Score::Cp(-1000));
        let nm20 = practical_win_percent(Score::Mate(-20));
        let nm1 = practical_win_percent(Score::Mate(-1));
        assert!(neg_cp1000 > nm20 && nm20 > nm1 && nm1 >= 0.0);
    }

    #[test]
    fn book_only_side_reports_actual_book_accuracy_instead_of_zero() {
        let pgn = "[Event \"BookOnly\"]\n1. e4 e5 2. Nf3 Nc6 3. Bc4 Bc5 *";
        let parsed = parse_pgn(pgn);
        let game = GameRecord::from_pgn(&parsed[0], GameSource::Pgn).unwrap();
        let book = OpeningBook::load_local(&PathBuf::from("assets/openings"));
        let mut rev = GameReview::empty(game.len());
        for i in 0..=game.len() {
            let best_mv = game.moves.get(i).cloned();
            rev.positions[i] = Some(vec![PvLine {
                score: Score::Cp(20),
                depth: 12,
                pv: best_mv.into_iter().collect(),
            }]);
        }
        rev.recompute(&game, &book);
        assert_eq!(rev.white.book, 3);
        assert!((rev.white.accuracy - 100.0).abs() < 1e-6, "got {}", rev.white.accuracy);
        assert!((rev.black.accuracy - 100.0).abs() < 1e-6, "got {}", rev.black.accuracy);
        assert!(rev.white.est_rating > 0);
    }

    #[test]
    fn forced_move_is_counted_separately_from_best() {
        let pgn = "[Event \"ForcedCount\"]\n1. e4 f6 2. Qh5+ g6 *";
        let parsed = parse_pgn(pgn);
        let game = GameRecord::from_pgn(&parsed[0], GameSource::Pgn).unwrap();
        let book = OpeningBook::default();
        let mut rev = GameReview::empty(game.len());
        for i in 0..=game.len() {
            let best_mv = game.moves.get(i).cloned();
            rev.positions[i] = Some(vec![PvLine {
                score: Score::Cp(0),
                depth: 12,
                pv: best_mv.into_iter().collect(),
            }]);
        }
        rev.recompute(&game, &book);
        assert_eq!(rev.moves[3].as_ref().unwrap().class, MoveClass::Forced);
        assert_eq!(rev.black.forced, 1);
        assert_eq!(rev.black.best, 1); // only 1...f6 is counted as Best, not 2...g6
        assert!((rev.moves[3].as_ref().unwrap().accuracy - 100.0).abs() < 1e-6);
        assert!((rev.black.accuracy - 100.0).abs() < 1e-6);
        assert!(rev.black.opening_acc.is_some());
    }

    #[test]
    fn opening_brilliant_sacrifice_takes_priority_over_book() {
        // Damiano Defense style: 1. e4 e5 2. Nf3 f6?? 3. Nxe5! (in opening book, yet a real crushing sacrifice)
        let mut c = base_ctx();
        c.ply = 4;
        c.is_book = true;
        c.is_best_move = true;
        c.is_piece_sac = true;
        c.sacrifice_role = Some(Role::Knight);
        c.sac_has_payoff = true;
        c.win_before = 70.0;
        c.win_after = 70.0;
        c.sharpness = 22.0; // > base_sharp (8) + early penalty (4)
        assert_eq!(classify_move(&c, "Nxe5").0, MoveClass::Brilliant);

        // Routine opening move stays Book.
        let mut b = base_ctx();
        b.ply = 2;
        b.is_book = true;
        b.is_best_move = true;
        b.loss = 0.0;
        assert_eq!(classify_move(&b, "Nf3").0, MoveClass::Book);
    }

    #[test]
    fn pawn_sacrifice_is_never_brilliant() {
        let mut c = base_ctx();
        c.is_best_move = true;
        c.is_piece_sac = true;
        c.sacrifice_role = Some(Role::Pawn);
        c.sacrifice_motif = Some(SacrificeMotif::Clearance);
        c.sac_has_payoff = true;
        c.forces_mate = true;
        c.win_after = 100.0;
        c.sharpness = 35.0;
        assert_ne!(classify_move(&c, "d5").0, MoveClass::Brilliant);
    }

    #[test]
    fn dynamic_equality_rook_sacrifice_like_kasparov_rxd4_is_brilliant() {
        let mut c = base_ctx();
        c.is_best_move = true;
        c.is_piece_sac = true;
        c.sacrifice_role = Some(Role::Rook);
        c.sac_has_payoff = true;
        c.opp_favored_after = false;
        c.win_before = 48.2; // ~ -0.20 cp
        c.win_after = 48.2;
        c.sharpness = 9.0; // >= brilliant_min_sharpness (8.0), below old 12.0 gate
        let (cls, reason) = classify_move(&c, "Rxd4");
        assert_eq!(cls, MoveClass::Brilliant, "got {cls:?}: {reason}");
        assert!(reason.contains("Rook sacrifice"), "got: {reason}");

        // Real Stockfish d15/d24 sharpness from review_history.json:
        // 24. Rxd4 (sharp=5.4, win_after=48.2) & 28. Qc3 (sharp=5.9, win_after=63.0).
        c.ply = 46;
        c.sharpness = 5.4;
        assert_eq!(classify_move(&c, "Rxd4").0, MoveClass::Brilliant);

        c.ply = 54;
        c.win_before = 63.0;
        c.win_after = 63.0;
        c.sharpness = 5.9;
        assert_eq!(classify_move(&c, "Qc3").0, MoveClass::Brilliant);
    }

    #[test]
    fn lichess_accuracy_and_short_game_dampening() {
        // Single blunder drops 65/35 weighted+harmonic mean noticeably below arithmetic mean.
        let items = vec![(100.0, 1.0), (100.0, 1.0), (100.0, 1.0), (20.0, 2.0)];
        let acc = combined_accuracy(&items);
        let arith = (100.0 + 100.0 + 100.0 + 20.0) / 4.0;
        assert!(acc < arith - 10.0, "65/35 harmonic+weighted acc={acc:.1} should penalize blunder below arith={arith:.1}");

        // Short-game dampening pulls extreme 99% rating toward 1500 anchor.
        let full = estimate_rating_for_len(99.0, 3.0, 25);
        let short = estimate_rating_for_len(99.0, 3.0, 5);
        assert!(short < full - 400, "short={short} should be dampened relative to full={full}");
        assert_eq!(estimate_rating_for_len(99.0, 3.0, 15), full);
    }

    #[test]
    fn estimate_rating_calibration_is_smooth_and_accurate() {
        assert_eq!(estimate_rating(0.0, 0.0), 0);
        let r50 = estimate_rating(50.0, 110.0);
        let r70 = estimate_rating(70.0, 65.0);
        let r80 = estimate_rating(80.0, 40.0);
        let r90 = estimate_rating(90.0, 22.0);
        let r96 = estimate_rating(96.0, 10.0);
        let r99 = estimate_rating(99.0, 3.0);

        assert!((650..=750).contains(&r50), "50% acc rating={r50}");
        assert!((1200..=1300).contains(&r70), "70% acc rating={r70}");
        assert!((1600..=1700).contains(&r80), "80% acc rating={r80}");
        assert!((2100..=2200).contains(&r90), "90% acc rating={r90}");
        assert!((2500..=2600).contains(&r96), "96% acc rating={r96}");
        assert!((2800..=2900).contains(&r99), "99% acc rating={r99}");
        assert!(r50 < r70 && r70 < r80 && r80 < r90 && r90 < r96 && r96 < r99);
        assert!(estimate_rating(80.0, 100.0) < estimate_rating(80.0, 30.0));
    }

    #[test]
    fn move_class_from_label_maps_current_and_legacy_names() {
        assert_eq!(MoveClass::from_label("Sacrifice"), MoveClass::Brilliant);
        assert_eq!(MoveClass::from_label("brilliant"), MoveClass::Brilliant);
        assert_eq!(MoveClass::from_label("Critical"), MoveClass::Great);
        assert_eq!(MoveClass::from_label("Great"), MoveClass::Great);
        assert_eq!(MoveClass::from_label("Top Move"), MoveClass::Best);
        assert_eq!(MoveClass::from_label("best"), MoveClass::Best);
        assert_eq!(MoveClass::from_label("Strong"), MoveClass::Excellent);
        assert_eq!(MoveClass::from_label("Excellent"), MoveClass::Excellent);
        assert_eq!(MoveClass::from_label("Solid"), MoveClass::Good);
        assert_eq!(MoveClass::from_label("Good"), MoveClass::Good);
        assert_eq!(MoveClass::from_label("Theory"), MoveClass::Book);
        assert_eq!(MoveClass::from_label("Book"), MoveClass::Book);
        assert_eq!(MoveClass::from_label("Only Move"), MoveClass::Forced);
        assert_eq!(MoveClass::from_label("Forced"), MoveClass::Forced);
        assert_eq!(MoveClass::from_label("Slip"), MoveClass::Inaccuracy);
        assert_eq!(MoveClass::from_label("Inaccuracy"), MoveClass::Inaccuracy);
        assert_eq!(MoveClass::from_label("Error"), MoveClass::Mistake);
        assert_eq!(MoveClass::from_label("Mistake"), MoveClass::Mistake);
        assert_eq!(MoveClass::from_label("Missed"), MoveClass::Miss);
        assert_eq!(MoveClass::from_label("Miss"), MoveClass::Miss);
        assert_eq!(MoveClass::from_label("Fatal"), MoveClass::Blunder);
        assert_eq!(MoveClass::from_label("Blunder"), MoveClass::Blunder);
        assert_eq!(MoveClass::from_label("unknown"), MoveClass::Good);
    }

    #[test]
    fn already_lost_guard_never_blunders() {
        let mut c = base_ctx();
        c.win_before = 18.0;
        c.win_after = 2.0;
        c.loss = 16.0;
        assert_eq!(classify_move(&c, "Kf1").0, MoveClass::Mistake);

        let mut c = base_ctx();
        c.win_before = 18.0;
        c.win_after = 10.0;
        c.loss = 8.0;
        assert_eq!(classify_move(&c, "Kf1").0, MoveClass::Inaccuracy);

        let mut c = base_ctx();
        c.win_before = 10.0;
        c.win_after = 0.0;
        c.loss = 10.0;
        assert_eq!(classify_move(&c, "Kf1").0, MoveClass::Inaccuracy);
    }

    #[test]
    fn still_winning_guard_never_blunders() {
        let mut c = base_ctx();
        c.win_before = 98.0;
        c.win_after = 75.0;
        c.loss = 23.0;
        assert_eq!(classify_move(&c, "Qd7").0, MoveClass::Mistake);

        let mut c = base_ctx();
        c.win_before = 85.0;
        c.win_after = 75.0;
        c.loss = 10.0;
        assert_eq!(classify_move(&c, "Qd7").0, MoveClass::Inaccuracy);

        let mut c = base_ctx();
        c.win_before = 100.0;
        c.win_after = 76.0;
        c.loss = 24.0;
        c.missed_mate = true;
        assert_eq!(classify_move(&c, "Qh7#").0, MoveClass::Miss);
    }

    #[test]
    fn move_class_standard_labels_glyphs_and_nags() {
        let all = [
            (MoveClass::Brilliant, "Brilliant", "!!", "!!"),
            (MoveClass::Great, "Great", "!", "!"),
            (MoveClass::Best, "Best", "*", ""),
            (MoveClass::Excellent, "Excellent", "v", ""),
            (MoveClass::Good, "Good", "o", ""),
            (MoveClass::Book, "Book", "B", ""),
            (MoveClass::Forced, "Forced", "->", ""),
            (MoveClass::Inaccuracy, "Inaccuracy", "?!", "?!"),
            (MoveClass::Mistake, "Mistake", "?", "?"),
            (MoveClass::Miss, "Miss", "X", ""),
            (MoveClass::Blunder, "Blunder", "??", "??"),
        ];
        for (cls, label, glyph, nag) in all {
            assert_eq!(cls.label(), label);
            assert_eq!(cls.glyph(), glyph);
            assert_eq!(cls.nag(), nag);
            assert_ne!(cls.nag(), "+");
            assert_ne!(cls.glyph(), "+");
        }
        assert_eq!(MoveClass::Book.color(), Color32::from_rgb(60, 148, 237));
    }

    #[test]
    fn checking_sacrifice_when_already_crushing_is_not_brilliant() {
        let mut c = base_ctx();
        c.is_best_move = true;
        c.is_piece_sac = true;
        c.is_check_after = true;
        c.sacrifice_role = Some(Role::Rook);
        c.sac_has_payoff = true;
        c.win_before = 98.0;
        c.win_after = 98.0;
        c.sharpness = 2.0; // second best is 96.0% (already crushing)
        let (cls, _) = classify_move(&c, "Rxf7+");
        assert_ne!(cls, MoveClass::Brilliant);
    }

    #[test]
    fn zero_sharpness_checking_sacrifice_is_not_brilliant() {
        let mut c = base_ctx();
        c.is_best_move = true;
        c.is_piece_sac = true;
        c.is_check_after = true;
        c.sacrifice_role = Some(Role::Bishop);
        c.sac_has_payoff = true;
        c.win_before = 65.0;
        c.win_after = 65.0;
        c.sharpness = 0.0;
        let (cls, _) = classify_move(&c, "Bxh7+");
        assert_ne!(cls, MoveClass::Brilliant);
    }

    #[test]
    fn strict_config_brilliant_max_loss_is_honored() {
        let strict = ClassificationConfig::strict();
        let mut c = base_ctx();
        c.is_best_move = false;
        c.is_piece_sac = true;
        c.sacrifice_role = Some(Role::Knight);
        c.sac_has_payoff = true;
        c.win_before = 60.0;
        c.win_after = 58.8;
        c.loss = 1.2; // > strict.brilliant_max_loss (0.8), < 2.0
        c.sharpness = 15.0;
        assert_ne!(classify_move_with_config(&c, "Nxf7", &strict).0, MoveClass::Brilliant);

        c.loss = 0.5;
        c.win_after = 59.5;
        assert_eq!(classify_move_with_config(&c, "Nxf7", &strict).0, MoveClass::Brilliant);
    }

    #[test]
    fn sacrifice_saving_forced_mate_is_always_best() {
        let mut c = base_ctx();
        c.is_best_move = true;
        c.is_piece_sac = true;
        c.sacrifice_role = Some(Role::Rook);
        c.sac_has_payoff = true;
        c.saves_forced_mate = true;
        c.win_before = 85.0;
        c.win_after = 85.0;
        c.sharpness = 85.0; // all alternatives get mated
        assert_eq!(classify_move(&c, "Rxf3").0, MoveClass::Best);
    }

    #[test]
    fn losing_position_after_sacrifice_is_not_brilliant() {
        let mut c = base_ctx();
        c.is_best_move = true;
        c.is_piece_sac = true;
        c.sacrifice_role = Some(Role::Bishop);
        c.sac_has_payoff = false;
        c.opp_favored_after = true;
        c.win_before = 41.0;
        c.win_after = 41.0;
        c.sharpness = 14.0;
        assert_ne!(classify_move(&c, "Bxh6").0, MoveClass::Brilliant);
    }

    #[test]
    fn deep_horizon_saving_sacrifice_missed_before_is_brilliant() {
        let mut c = base_ctx();
        c.is_best_move = false;
        c.is_piece_sac = true;
        c.sacrifice_role = Some(Role::Rook);
        c.sac_has_payoff = true;
        c.win_before = 22.0;
        c.win_after = 50.0;
        c.loss = 0.0;
        c.sharpness = 28.0;
        assert_eq!(classify_move(&c, "Rxg7").0, MoveClass::Brilliant);
    }

    #[test]
    fn stalemate_sacrifice_requires_sharpness_and_allows_queen_recapture() {
        let mut flat = base_ctx();
        flat.is_best_move = true;
        flat.has_sacrifice = true;
        flat.leads_to_stalemate = true;
        flat.material_diff_before = -500;
        flat.win_before = 50.0;
        flat.win_after = 50.0;
        flat.sharpness = 0.0;
        assert_ne!(classify_move(&flat, "Rg7").0, MoveClass::Brilliant);

        let mut qrecap = base_ctx();
        qrecap.is_best_move = true;
        qrecap.has_sacrifice = true;
        qrecap.is_simple_recapture = true;
        qrecap.leads_to_stalemate = true;
        qrecap.material_diff_before = -300;
        qrecap.win_before = 20.0;
        qrecap.win_after = 50.0;
        qrecap.sharpness = 25.0;
        assert_eq!(classify_move(&qrecap, "Qxf7+").0, MoveClass::Brilliant);
    }

    #[test]
    fn fastest_short_mate_piece_sacrifice_is_brilliant_even_with_low_sharpness() {
        // Immortal Game style: 22. Qf6+! (M2) with a slower alternate mate (sharpness=0.20)
        let mut c = base_ctx();
        c.ply = 42;
        c.is_best_move = true;
        c.has_multipv = true;
        c.is_piece_sac = true;
        c.has_sacrifice = true;
        c.sacrifice_role = Some(Role::Queen);
        c.sac_has_payoff = true;
        c.forces_mate = true;
        c.fastest_short_mate = true;
        c.is_check_after = true;
        c.win_before = 99.8;
        c.win_after = 99.9;
        c.loss = 0.0;
        c.sharpness = 0.2;
        let (cls, reason) = classify_move(&c, "Qf6+");
        assert_eq!(cls, MoveClass::Brilliant);
        assert!(reason.contains("Queen sacrifice leading to forced mate"), "got: {reason}");

        // Equal-speed or slower alternate mate (fastest_short_mate = false) stays Best.
        c.fastest_short_mate = false;
        assert_eq!(classify_move(&c, "Qf6+").0, MoveClass::Best);
    }

    #[test]
    fn discovered_attack_sacrifice_on_undefended_queen_is_brilliant() {
        // Real game: barbabouille vs paynethepayne — 17. Bh7+! Kxh7 18. Qxd4
        let pgn = "[Event \"Test\"]\n1. d4 Nf6 2. Nc3 e6 3. Bf4 d5 4. e3 Bb4 5. Bd3 Bxc3+ 6. bxc3 O-O 7. Nf3 h6 8. O-O Nc6 9. c4 Re8 10. cxd5 Nxd5 11. Bg3 Nc3 12. Qd2 Nd5 13. c4 Nf6 14. e4 Nxd4 15. Nxd4 Qxd4 16. e5 Ng4 17. Bh7+ Kxh7 18. Qxd4 *";
        let parsed = parse_pgn(pgn).into_iter().next().unwrap();
        let game = GameRecord::from_pgn(&parsed, GameSource::Pgn).unwrap();
        let ply = 32; // 17. Bh7+
        let pv = game.moves[ply + 1..game.moves.len()].to_vec();
        let sac = crate::engine::see::detect_sacrifice(
            &game.positions[ply],
            &game.positions[ply + 1],
            &game.moves[ply],
            &pv,
        )
        .expect("17. Bh7+ must be detected as a sacrifice");
        assert_eq!(sac.role, Role::Bishop);
        assert!(discovers_undefended_enemy_queen_or_rook(
            game.positions[ply].board(),
            game.positions[ply + 1].board(),
            &game.moves[ply],
            Color::White,
        ));

        let mut c = base_ctx();
        c.ply = ply;
        c.is_best_move = true;
        c.has_multipv = true;
        c.is_piece_sac = true;
        c.has_sacrifice = true;
        c.sacrifice_role = Some(Role::Bishop);
        c.sac_has_payoff = true;
        c.is_check_after = true;
        c.discovers_undefended_queen = true;
        c.win_before = 96.15;
        c.win_after = 96.15;
        c.loss = 0.0;
        c.sharpness = 9.02; // second_best_win = 87.13 > 85.0
        assert_eq!(classify_move(&c, "Bh7+").0, MoveClass::Brilliant);
    }

    #[test]
    fn discovered_attack_on_undefended_rook_only_counts_for_minor_piece_sac() {
        // White Bishop on d4 blocks White Rook on d2 from Black Rook on d7;
        // 1. Bxf6+ discovers attack on undefended Rd7 (minor piece < rook -> allowed).
        let fen_minor = "7k/3r4/5p2/8/3B4/8/3R4/4K3 w - - 0 1";
        let pos_m: shakmaty::Chess = fen_minor
            .parse::<shakmaty::fen::Fen>()
            .unwrap()
            .into_position(shakmaty::CastlingMode::Standard)
            .unwrap();
        let mv_m = shakmaty::san::San::from_ascii(b"Be5")
            .unwrap()
            .to_move(&pos_m)
            .unwrap();
        let mut after_m = pos_m.clone();
        after_m.play_unchecked(&mv_m);
        assert!(discovers_undefended_enemy_queen_or_rook(
            pos_m.board(),
            after_m.board(),
            &mv_m,
            Color::White,
        ));

        // If the discovered piece is a Queen moving away from blocking Rook -> must NOT count for Rook target.
        let fen_queen = "4k3/3r4/8/8/3Q4/8/3R4/4K3 w - - 0 1";
        let pos_q: shakmaty::Chess = fen_queen
            .parse::<shakmaty::fen::Fen>()
            .unwrap()
            .into_position(shakmaty::CastlingMode::Standard)
            .unwrap();
        let mv_q = shakmaty::san::San::from_ascii(b"Qe4")
            .unwrap()
            .to_move(&pos_q)
            .unwrap();
        let mut after_q = pos_q.clone();
        after_q.play_unchecked(&mv_q);
        assert!(!discovers_undefended_enemy_queen_or_rook(
            pos_q.board(),
            after_q.board(),
            &mv_q,
            Color::White,
        ));
    }

    #[test]
    fn undefended_pin_capturable_by_queen_is_blunder() {
        let mut c = base_ctx();
        c.is_best_move = false;
        c.undefended_pin_blunder = true;
        c.loss = 10.0;
        let (cls, reason) = classify_move(&c, "Rd2");
        assert_eq!(cls, MoveClass::Blunder);
        assert!(reason.to_lowercase().contains("undefended pin"), "got: {reason}");
    }

    #[test]
    fn missing_winning_tactic_to_equality_is_miss_not_blunder() {
        let mut c = base_ctx();
        c.is_best_move = false;
        c.win_before = 78.0;
        c.win_after = 52.0; // +0.19 — equal, not losing
        c.loss = 26.0; // >= blunder_min_loss
        c.opp_favored_after = false;
        c.best_move_wins_material_or_tactic = true;
        let (cls, reason) = classify_move(&c, "Bxa6");
        assert_eq!(cls, MoveClass::Miss, "got {cls:?}: {reason}");
        assert!(reason.contains("Missed tactical/material chance"), "got: {reason}");
    }

    #[test]
    fn missing_opponent_error_to_equality_is_miss_not_blunder() {
        let mut c = base_ctx();
        c.is_best_move = false;
        c.win_before = 75.0;
        c.win_after = 50.0;
        c.loss = 25.0;
        c.opp_favored_after = false;
        c.prev_was_bad = true;
        c.prev_loss = 20.0;
        let (cls, reason) = classify_move(&c, "Bxa6");
        assert_eq!(cls, MoveClass::Miss, "got {cls:?}: {reason}");
        assert!(reason.contains("Missed opponent error"), "got: {reason}");
    }

    #[test]
    fn non_hanging_drop_to_equality_is_mistake_not_blunder() {
        // Matches Ba6 (-0.29 after, best h4) where White is not losing and did not hang a piece.
        let mut c = base_ctx();
        c.is_best_move = false;
        c.is_piece_sac = false;
        c.win_before = 68.0;
        c.win_after = 47.0;
        c.loss = 21.0;
        c.opp_favored_after = false;
        c.best_move_wins_material_or_tactic = false;
        let (cls, reason) = classify_move(&c, "h4");
        assert_eq!(cls, MoveClass::Mistake, "got {cls:?}: {reason}");
    }
}
