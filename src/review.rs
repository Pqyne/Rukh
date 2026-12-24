//! Game review: move classification, accuracy, sharpness / only-move index,
//! time-trouble correlation and summary statistics.

use crate::engine::see::detect_sacrifice;
use crate::engine::{PvLine, Score};
use crate::game::GameRecord;
use crate::openings::OpeningBook;
use eframe::egui::Color32;
use shakmaty::{Color, Move, Position, Role};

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
            MoveClass::Brilliant => "Sacrifice",
            MoveClass::Great => "Critical",
            MoveClass::Best => "Top Move",
            MoveClass::Excellent => "Strong",
            MoveClass::Good => "Solid",
            MoveClass::Book => "Theory",
            MoveClass::Forced => "Only Move",
            MoveClass::Inaccuracy => "Slip",
            MoveClass::Mistake => "Error",
            MoveClass::Miss => "Missed",
            MoveClass::Blunder => "Fatal",
        }
    }

    pub fn glyph(self) -> &'static str {
        match self {
            MoveClass::Brilliant => "!!",
            MoveClass::Great => "!",
            MoveClass::Best => "*",
            MoveClass::Excellent => "+",
            MoveClass::Good => "o",
            MoveClass::Book => "B",
            MoveClass::Forced => "F",
            MoveClass::Inaccuracy => "?!",
            MoveClass::Mistake => "?",
            MoveClass::Miss => "X",
            MoveClass::Blunder => "??",
        }
    }

    pub fn color(self) -> Color32 {
        match self {
            MoveClass::Brilliant => Color32::from_rgb(27, 172, 166),
            MoveClass::Great => Color32::from_rgb(92, 139, 176),
            MoveClass::Best => Color32::from_rgb(150, 188, 75),
            MoveClass::Excellent => Color32::from_rgb(150, 188, 75),
            MoveClass::Good => Color32::from_rgb(138, 174, 108),
            MoveClass::Book => Color32::from_rgb(168, 136, 101),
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
}

#[derive(Clone, Debug)]
pub struct MoveEval {
    pub class: MoveClass,
    pub accuracy: f64,
    pub win_loss: f64,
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
        let mut w_cpl = Vec::new();
        let mut b_cpl = Vec::new();
        self.white = SideStats::default();
        self.black = SideStats::default();
        let white_elo: u32 = game.elo(Color::White).and_then(|s| s.parse().ok()).unwrap_or(1200);
        let black_elo: u32 = game.elo(Color::Black).and_then(|s| s.parse().ok()).unwrap_or(1200);

        for i in 0..game.len() {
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

            let win_before = best_line.score.win_percent();
            // After our move it is the opponent's turn, so our win% is 100 - opp_win%.
            let win_after = 100.0 - after_line.score.win_percent();
            let loss = (win_before - win_after).max(0.0);

            let sharpness = if before_lines.len() >= 2 {
                (win_before - before_lines[1].score.win_percent()).max(0.0)
            } else {
                0.0
            };

            let is_best_move = best_line.pv.first().map(|m| m == played).unwrap_or(false);
            let legal_count = pos_before.legal_moves().len();

            let sacrifice = detect_sacrifice(pos_before, pos_after, played, &after_line.pv);
            let is_piece_sac = sacrifice
                .as_ref()
                .map(|s| s.role != Role::Pawn && s.value_lost >= 200)
                .unwrap_or(false);

            // Simple recapture on the same square opponent just captured on.
            let is_simple_recapture = i > 0
                && game.moves[i - 1].capture().is_some()
                && played.capture().is_some()
                && played.to() == game.moves[i - 1].to();

            let prev_loss = if i > 0 {
                self.moves[i - 1].as_ref().map(|m| m.win_loss).unwrap_or(0.0)
            } else {
                0.0
            };

            let allows_mate = matches!(after_line.score, Score::Mate(n) if n > 0)
                && !matches!(best_line.score, Score::Mate(n) if n < 0);
            let missed_mate = matches!(best_line.score, Score::Mate(n) if n > 0)
                && !matches!(after_line.score, Score::Mate(n) if n < 0);

            let score_after_mover = after_line.score.negate().to_cp();
            let opp_favored_after = allows_mate || score_after_mover <= -120 || win_after < 40.0;
            let sac_has_payoff = matches!(after_line.score, Score::Mate(n) if n < 0)
                || win_after >= 55.0
                || (pos_after.is_check() && win_after >= 48.0);
            let player_elo = if mover == Color::White { white_elo } else { black_elo };
            let is_book = game
                .hashes
                .get(i + 1)
                .copied()
                .map(|h| book.is_book_position(h))
                .unwrap_or(false)
                || i < last_book;

            let best_move = best_line.pv.first().cloned();
            let best_san = best_move
                .as_ref()
                .map(|m| shakmaty::san::San::from_move(pos_before, m).to_string())
                .unwrap_or_default();

            let ctx = MoveContext {
                ply: i,
                legal_count,
                win_before,
                win_after,
                loss,
                sharpness,
                is_best_move,
                is_book,
                is_simple_recapture,
                is_check_after: pos_after.is_check(),
                has_sacrifice: sacrifice.is_some(),
                sacrifice_role: sacrifice.as_ref().map(|s| s.role),
                is_piece_sac,
                sac_has_payoff,
                allows_mate,
                missed_mate,
                opp_favored_after,
                prev_loss,
                player_elo,
            };
            let (class, reason) = classify_move(&ctx, &best_san);

            let cpl = (best_line.score.to_cp() - (-after_line.score.to_cp())).clamp(0, 1000) as f64;
            let acc = if is_best_move {
                100.0
            } else {
                (103.1668 * (-0.04354 * loss).exp() - 3.1669).clamp(0.0, 100.0)
            };

            let clk_after = game.clocks.get(i).copied().flatten();
            let time_spent = game.time_spent(i);
            let under_time_pressure = clk_after.map(|c| c < 30.0).unwrap_or(false);

            let weight = 1.0 + (sharpness / 15.0).min(2.0);
            let stats = if mover == Color::White {
                if class != MoveClass::Book {
                    w_accs.push((acc, weight));
                    w_cpl.push(cpl);
                }
                &mut self.white
            } else {
                if class != MoveClass::Book {
                    b_accs.push((acc, weight));
                    b_cpl.push(cpl);
                }
                &mut self.black
            };
            match class {
                MoveClass::Brilliant => stats.brilliant += 1,
                MoveClass::Great => stats.great += 1,
                MoveClass::Best | MoveClass::Forced => stats.best += 1,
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
                sharpness,
                best_move,
                best_san,
                reason,
                time_spent,
                under_time_pressure,
            });
        }

        self.white.accuracy = combined_accuracy(&w_accs);
        self.black.accuracy = combined_accuracy(&b_accs);
        self.white.acpl = avg(&w_cpl);
        self.black.acpl = avg(&b_cpl);
        self.white.est_rating = estimate_rating(self.white.accuracy, self.white.acpl);
        self.black.est_rating = estimate_rating(self.black.accuracy, self.black.acpl);
    }

    /// White-perspective score at ply `p` for the eval graph and eval bar.
    pub fn white_score_at(&self, game: &GameRecord, ply: usize) -> Option<Score> {
        let line = self.positions.get(ply)?.as_ref()?.first()?;
        let white_turn = game.positions.get(ply)?.turn() == Color::White;
        Some(line.score.for_white(white_turn))
    }
}

fn combined_accuracy(items: &[(f64, f64)]) -> f64 {
    if items.is_empty() {
        return 0.0;
    }
    let mut w_sum = 0.0;
    let mut v_sum = 0.0;
    let mut h_denom = 0.0;
    for &(acc, w) in items {
        let clamped = acc.max(1.0);
        w_sum += w;
        v_sum += acc * w;
        h_denom += 1.0 / clamped;
    }
    let weighted = v_sum / w_sum.max(1e-6);
    let harmonic = (items.len() as f64) / h_denom.max(1e-6);
    (weighted * 0.75 + harmonic * 0.25).clamp(0.0, 100.0)
}

fn estimate_rating(accuracy: f64, acpl: f64) -> u32 {
    if accuracy <= 0.0 {
        return 0;
    }
    let r = (accuracy * 24.0) + (800.0 - acpl * 3.5).max(0.0) - 400.0;
    r.clamp(400.0, 2900.0).round() as u32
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
    pub has_sacrifice: bool,
    pub sacrifice_role: Option<Role>,
    pub is_piece_sac: bool,
    pub sac_has_payoff: bool,
    pub allows_mate: bool,
    pub missed_mate: bool,
    pub opp_favored_after: bool,
    pub prev_loss: f64,
    pub player_elo: u32,
}

/// Evaluates every MoveClass in strict priority order where all conditions of a class must hold.
pub fn classify_move(ctx: &MoveContext, best_san: &str) -> (MoveClass, String) {
    // 1. Forced (Only Move)
    if ctx.legal_count == 1 {
        return (MoveClass::Forced, "Only legal move available".to_string());
    }

    // 2. Book (Theory) - any move present in the opening database is Book regardless of engine loss.
    if ctx.is_book && !ctx.allows_mate {
        return (MoveClass::Book, "Standard opening book theory".to_string());
    }

    // 3. Brilliant (Sacrifice) - strict Chess.com-inspired rules:
    //    - Must be a true piece sacrifice (not a pawn, not a simple recapture/trade).
    //    - Must be the engine's best or near-best move (loss <= 0.5%).
    //    - Position must not already be completely winning (<= 85%) or lost (>= 35%).
    //    - Sacrifice must be clearly better than alternatives (sharpness >= 8%) and maintain payoff.
    let sac_allowed_for_elo = ctx.player_elo < 2000 || ctx.sharpness >= 14.0;
    if (ctx.is_best_move || ctx.loss <= 0.5)
        && ctx.is_piece_sac
        && ctx.sac_has_payoff
        && sac_allowed_for_elo
        && !ctx.is_simple_recapture
        && !ctx.allows_mate
        && !ctx.missed_mate
        && ctx.win_before >= 35.0
        && ctx.win_before <= 85.0
        && ctx.sharpness >= 8.0
    {
        let rname = ctx.sacrifice_role.map(role_label).unwrap_or("Piece");
        return (
            MoveClass::Brilliant,
            format!("{rname} sacrifice maintaining strong advantage"),
        );
    }

    // 4. Great (Critical)
    if (ctx.is_best_move || ctx.loss <= 0.3)
        && ctx.sharpness >= 14.0
        && ctx.win_before >= 30.0
        && ctx.win_before <= 90.0
        && !ctx.is_simple_recapture
        && !ctx.allows_mate
        && !ctx.missed_mate
    {
        return (
            MoveClass::Great,
            format!("Only move to keep control (alternatives drop {:.0}%)", ctx.sharpness),
        );
    }

    // 5. Best (Top Move)
    if (ctx.is_best_move || ctx.loss <= 0.25) && !ctx.allows_mate {
        return (MoveClass::Best, "Engine's top choice".to_string());
    }

    // 6. Excellent (Strong)
    if ctx.loss <= 1.2 && !ctx.allows_mate && !ctx.missed_mate {
        return (MoveClass::Excellent, format!("Strong move (loss {:.1}%)", ctx.loss));
    }

    // 7. Good (Solid)
    if ctx.loss <= 3.5 && !ctx.allows_mate && !ctx.missed_mate {
        return (MoveClass::Good, format!("Solid move (loss {:.1}%)", ctx.loss));
    }

    // 8. Blunder (Fatal) - never in the very first 2 moves (ply < 4)
    let lost_piece_unjustified = ctx.has_sacrifice && ctx.opp_favored_after && ctx.loss > 14.0;
    if ctx.ply >= 4 && (ctx.allows_mate || lost_piece_unjustified) {
        let msg = if ctx.allows_mate {
            format!("Allows forced mate; {best_san} was required")
        } else {
            format!("Blunder dropping {:.0}% win chance; best was {best_san}", ctx.loss)
        };
        return (MoveClass::Blunder, msg);
    }

    // 9. Miss (Missed opportunity after opponent error)
    if ctx.prev_loss >= 12.0 && ctx.win_before >= 65.0 && ctx.win_after >= 45.0 && ctx.loss > 3.5 {
        return (
            MoveClass::Miss,
            format!("Missed opponent error (win% drop {:.1}%); best was {best_san}", ctx.loss),
        );
    }

    // 10. Inaccuracy (Slip)
    if (ctx.ply < 4 && ctx.loss > 3.5) || (ctx.loss > 3.5 && ctx.loss <= 7.0 && !ctx.missed_mate) {
        return (
            MoveClass::Inaccuracy,
            format!("Slight inaccuracy; better was {best_san}"),
        );
    }

    // 11. Mistake (Error)
    let msg = if ctx.missed_mate {
        format!("Missed forced mate with {best_san}")
    } else {
        format!("Mistake; {best_san} was much stronger")
    };
    (MoveClass::Mistake, msg)
}

#[cfg(test)]
mod tests {
    use super::*;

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
            has_sacrifice: false,
            sacrifice_role: None,
            is_piece_sac: false,
            sac_has_payoff: false,
            allows_mate: false,
            missed_mate: false,
            opp_favored_after: false,
            prev_loss: 0.0,
            player_elo: 1400,
        }
    }

    #[test]
    fn classify_all_move_states() {
        let mut c = base_ctx();
        c.legal_count = 1;
        assert_eq!(classify_move(&c, "Kh1").0, MoveClass::Forced);

        let mut c = base_ctx();
        c.is_book = true;
        c.loss = 2.0;
        assert_eq!(classify_move(&c, "e4").0, MoveClass::Book);

        let mut c = base_ctx();
        c.is_book = true;
        c.loss = 10.0;
        assert_eq!(classify_move(&c, "f4").0, MoveClass::Book);

        let mut c = base_ctx();
        c.is_best_move = true;
        c.is_piece_sac = true;
        c.sacrifice_role = Some(Role::Knight);
        c.sac_has_payoff = true;
        c.sharpness = 16.0;
        assert_eq!(classify_move(&c, "Nxf7+").0, MoveClass::Brilliant);

        let mut c = base_ctx();
        c.is_best_move = true;
        c.sharpness = 18.0;
        assert_eq!(classify_move(&c, "Qd5").0, MoveClass::Great);

        let mut c = base_ctx();
        c.is_best_move = true;
        assert_eq!(classify_move(&c, "Nf3").0, MoveClass::Best);

        let mut c = base_ctx();
        c.loss = 0.8;
        assert_eq!(classify_move(&c, "Be2").0, MoveClass::Excellent);

        let mut c = base_ctx();
        c.loss = 2.5;
        assert_eq!(classify_move(&c, "O-O").0, MoveClass::Good);

        let mut c = base_ctx();
        c.loss = 22.0;
        c.allows_mate = true;
        assert_eq!(classify_move(&c, "h3").0, MoveClass::Blunder);

        let mut c = base_ctx();
        c.ply = 2;
        c.loss = 18.0;
        c.has_sacrifice = true;
        c.opp_favored_after = true;
        assert_eq!(classify_move(&c, "Nf3").0, MoveClass::Inaccuracy);

        let mut c = base_ctx();
        c.prev_loss = 16.0;
        c.win_before = 72.0;
        c.win_after = 55.0;
        c.loss = 17.0;
        assert_eq!(classify_move(&c, "Qxd7").0, MoveClass::Miss);

        let mut c = base_ctx();
        c.loss = 5.5;
        assert_eq!(classify_move(&c, "Re1").0, MoveClass::Inaccuracy);

        let mut c = base_ctx();
        c.loss = 10.0;
        assert_eq!(classify_move(&c, "Rad1").0, MoveClass::Mistake);
    }
}
