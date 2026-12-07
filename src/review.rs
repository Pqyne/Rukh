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
                .map(|s| s.role != Role::Pawn || sharpness >= 12.0)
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

            // Opponent has the advantage after our move (score from mover's POV < -120 cp or win% < 40%).
            let score_after_mover = after_line.score.negate().to_cp();
            let opp_favored_after = allows_mate || score_after_mover <= -120 || win_after < 40.0;
            // Sacrifice must lead to a concrete payoff (mate threat, check, or clear advantage >= 55%).
            let sac_has_payoff = matches!(after_line.score, Score::Mate(n) if n < 0)
                || win_after >= 55.0
                || (pos_after.is_check() && win_after >= 48.0);

            let player_elo = if mover == Color::White { white_elo } else { black_elo };
            let sac_allowed_for_elo = player_elo < 2000 || sharpness >= 14.0;

            // Fatal (Blunder) only when:
            // 1. Not in the very first 2 moves (ply < 4), AND
            // 2. Allows forced mate, OR hangs/loses a piece without compensation (and opponent is favored).
            let lost_piece_unjustified = sacrifice.is_some() && opp_favored_after && loss > 14.0;
            let is_fatal = i >= 4 && (allows_mate || lost_piece_unjustified);

            let is_book = book.is_book_position(game.hashes[i + 1]) || i < last_book;
            let class = if legal_count == 1 {
                MoveClass::Forced
            } else if is_book && loss <= 4.0 {
                MoveClass::Book
            } else if (is_best_move || loss <= 1.0)
                && is_piece_sac
                && sac_has_payoff
                && sac_allowed_for_elo
                && win_before >= 35.0
                && win_before <= 88.0
                && (sharpness >= 8.0 || pos_after.is_check())
            {
                MoveClass::Brilliant
            } else if (is_best_move || loss <= 0.3)
                && sharpness >= 14.0
                && win_before >= 30.0
                && win_before <= 90.0
                && !is_simple_recapture
            {
                MoveClass::Great
            } else if is_best_move || loss <= 0.2 {
                MoveClass::Best
            } else if loss <= 1.2 {
                MoveClass::Excellent
            } else if loss <= 3.5 && !missed_mate {
                MoveClass::Good
            } else if is_fatal {
                MoveClass::Blunder
            } else if i < 4 || (loss <= 7.0 && !missed_mate) {
                MoveClass::Inaccuracy
            } else if prev_loss >= 12.0 && win_before >= 65.0 && win_after >= 45.0 {
                MoveClass::Miss
            } else {
                MoveClass::Mistake
            };

            let cpl = (best_line.score.to_cp() - (-after_line.score.to_cp())).clamp(0, 1000) as f64;
            let acc = if is_best_move {
                100.0
            } else {
                (103.1668 * (-0.04354 * loss).exp() - 3.1669).clamp(0.0, 100.0)
            };
            let best_move = best_line.pv.first().cloned();
            let best_san = best_move
                .as_ref()
                .map(|m| shakmaty::san::San::from_move(pos_before, m).to_string())
                .unwrap_or_default();

            let reason = match class {
                MoveClass::Forced => "Only legal move available".to_string(),
                MoveClass::Book => "Standard opening book theory".to_string(),
                MoveClass::Brilliant => {
                    let rname = sacrifice.as_ref().map(|s| role_label(s.role)).unwrap_or("Piece");
                    format!("{rname} sacrifice maintaining strong advantage")
                }
                MoveClass::Great => format!("Only move to keep control (alternatives drop {sharpness:.0}%)"),
                MoveClass::Best => "Engine's top choice".to_string(),
                MoveClass::Excellent | MoveClass::Good => format!("Solid move (loss {loss:.1}%)"),
                MoveClass::Inaccuracy => format!("Slight inaccuracy; better was {best_san}"),
                MoveClass::Mistake | MoveClass::Miss => {
                    if missed_mate {
                        format!("Missed forced mate with {best_san}")
                    } else {
                        format!("Mistake; {best_san} was much stronger")
                    }
                }
                MoveClass::Blunder => {
                    if allows_mate {
                        format!("Allows forced mate; {best_san} was required")
                    } else {
                        format!("Blunder dropping {loss:.0}% win chance; best was {best_san}")
                    }
                }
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
