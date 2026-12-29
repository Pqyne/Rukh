//! Game model: mainline positions, SAN, clocks, and building from PGN.

use crate::engine::hash_position;
use crate::pgn::{escape, PgnGame};
use shakmaty::fen::Fen;
use shakmaty::san::{San, SanPlus};
use shakmaty::{CastlingMode, Chess, Color, EnPassantMode, Move, Position, Square};

#[derive(Clone, Debug, PartialEq)]
pub enum GameSource {
    Free,
    Lichess,
    ChessCom,
    Pgn,
}

#[derive(Clone, Debug)]
pub struct GameRecord {
    pub headers: Vec<(String, String)>,
    pub positions: Vec<Chess>,
    pub moves: Vec<Move>,
    pub sans: Vec<String>,
    /// Remaining clock (seconds) after each move.
    pub clocks: Vec<Option<f32>>,
    pub hashes: Vec<u64>,
    pub source: GameSource,
    pub castling_mode: CastlingMode,
}

impl Default for GameRecord {
    fn default() -> Self {
        Self::new_free(Chess::default())
    }
}

impl GameRecord {
    pub fn new_free(start: Chess) -> Self {
        let h = hash_position(&start);
        GameRecord {
            headers: vec![],
            positions: vec![start],
            moves: vec![],
            sans: vec![],
            clocks: vec![],
            hashes: vec![h],
            source: GameSource::Free,
            castling_mode: CastlingMode::Standard,
        }
    }

    pub fn from_fen(fen: &str) -> Result<Self, String> {
        let f = Fen::from_ascii(fen.trim().as_bytes()).map_err(|e| format!("Bad FEN: {e}"))?;
        let pos: Chess = f
            .into_position(CastlingMode::Standard)
            .map_err(|e| format!("Illegal position: {e}"))?;
        let mut g = Self::new_free(pos);
        g.headers.push(("FEN".into(), fen.trim().to_string()));
        g.headers.push(("SetUp".into(), "1".into()));
        Ok(g)
    }

    pub fn from_pgn(pgn: &PgnGame, source: GameSource) -> Result<Self, String> {
        let variant = pgn.header("Variant").unwrap_or("Standard").to_lowercase();
        let castling_mode = if variant.contains("960") { CastlingMode::Chess960 } else { CastlingMode::Standard };
        if !(variant.contains("standard")
            || variant.contains("960")
            || variant.contains("from position")
            || variant.is_empty()
            || variant == "chess")
        {
            return Err(format!("Variant not supported: {variant}"));
        }
        let start: Chess = match pgn.header("FEN") {
            Some(fen) if !fen.trim().is_empty() => Fen::from_ascii(fen.trim().as_bytes())
                .map_err(|e| format!("Bad FEN header: {e}"))?
                .into_position(castling_mode)
                .map_err(|e| format!("Illegal FEN position: {e}"))?,
            _ => Chess::default(),
        };
        let mut g = Self::new_free(start);
        g.headers = pgn.headers.clone();
        g.source = source;
        g.castling_mode = castling_mode;
        for (i, pm) in pgn.moves.iter().enumerate() {
            let Some(pos) = g.positions.last() else {
                return Err(format!("Missing board state at ply {}", i + 1));
            };
            let san = San::from_ascii(pm.san.as_bytes())
                .map_err(|_| format!("Bad SAN '{}' at ply {}", pm.san, i + 1))?;
            let m = san
                .to_move(pos)
                .map_err(|_| format!("Illegal move '{}' at ply {}", pm.san, i + 1))?;
            g.push_move(m);
            if let Some(clk) = g.clocks.last_mut() {
                *clk = pm.clock;
            }
        }
        Ok(g)
    }

    pub fn push_move(&mut self, m: Move) {
        let Some(last) = self.positions.last() else { return };
        if !last.is_legal(&m) {
            return;
        }
        let mut pos = last.clone();
        let san = SanPlus::from_move_and_play_unchecked(&mut pos, &m);
        self.hashes.push(hash_position(&pos));
        self.positions.push(pos);
        self.sans.push(san.to_string());
        self.moves.push(m);
        self.clocks.push(None);
    }

    /// Keep only the first `ply` moves.
    pub fn truncate(&mut self, ply: usize) {
        self.moves.truncate(ply);
        self.sans.truncate(ply);
        self.clocks.truncate(ply);
        self.positions.truncate(ply + 1);
        self.hashes.truncate(ply + 1);
    }

    pub fn len(&self) -> usize {
        self.moves.len()
    }

    pub fn is_empty(&self) -> bool {
        self.moves.is_empty()
    }

    pub fn header(&self, key: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(key))
            .map(|(_, v)| v.as_str())
    }

    pub fn player(&self, color: Color) -> String {
        let key = if color == Color::White { "White" } else { "Black" };
        self.header(key)
            .filter(|s| !s.is_empty() && *s != "?")
            .unwrap_or(if color == Color::White { "White" } else { "Black" })
            .to_string()
    }

    pub fn elo(&self, color: Color) -> Option<String> {
        let key = if color == Color::White { "WhiteElo" } else { "BlackElo" };
        self.header(key).filter(|s| !s.is_empty() && *s != "?").map(|s| s.to_string())
    }

    pub fn result(&self) -> String {
        self.header("Result").unwrap_or("*").to_string()
    }

    /// Initial clock in seconds from the TimeControl header ("300+2").
    pub fn initial_clock(&self) -> Option<f32> {
        let tc = self.header("TimeControl")?;
        let base = tc.split('+').next()?;
        base.parse::<f32>().ok()
    }

    pub fn increment(&self) -> f32 {
        self.header("TimeControl")
            .and_then(|tc| tc.split('+').nth(1))
            .and_then(|s| s.parse::<f32>().ok())
            .unwrap_or(0.0)
    }

    /// Seconds spent on move `i` (needs clocks of the same player's previous move).
    pub fn time_spent(&self, i: usize) -> Option<f32> {
        let after = self.clocks.get(i).copied().flatten()?;
        let before = if i >= 2 {
            self.clocks.get(i - 2).copied().flatten()?
        } else {
            self.initial_clock()?
        };
        Some((before - after + self.increment()).max(0.0))
    }

    /// Hash history for repetition detection when analysing position `ply`.
    pub fn history_before(&self, ply: usize) -> Vec<u64> {
        self.hashes[..ply].to_vec()
    }

    pub fn to_pgn(&self) -> String {
        let mut out = String::new();
        let mut headers = self.headers.clone();
        if headers.is_empty() {
            headers = vec![
                ("Event".into(), "Rukh analysis".into()),
                ("White".into(), "?".into()),
                ("Black".into(), "?".into()),
                ("Result".into(), "*".into()),
            ];
        }
        for (k, v) in &headers {
            out.push_str(&format!("[{} \"{}\"]\n", k, escape(v)));
        }
        out.push('\n');
        let start = &self.positions[0];
        let mut fullmove = u32::from(start.fullmoves());
        let mut white = start.turn() == Color::White;
        let mut line = String::new();
        for (i, san) in self.sans.iter().enumerate() {
            if white {
                line.push_str(&format!("{fullmove}. "));
            } else if i == 0 {
                line.push_str(&format!("{fullmove}... "));
            }
            line.push_str(san);
            line.push(' ');
            if !white {
                fullmove += 1;
            }
            white = !white;
        }
        line.push_str(&self.result());
        out.push_str(&line);
        out.push('\n');
        out
    }

    pub fn fen_at(&self, ply: usize) -> String {
        Fen::from_position(self.positions[ply].clone(), EnPassantMode::Legal).to_string()
    }
}

/// Display squares for a move (castling shown as king from -> king destination).
pub fn move_squares(m: &Move) -> (Square, Square) {
    match m {
        Move::Castle { king, rook } => {
            let file = if rook.file() > king.file() { shakmaty::File::G } else { shakmaty::File::C };
            (*king, Square::from_coords(file, king.rank()))
        }
        _ => (m.from().unwrap_or(m.to()), m.to()),
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CapturedMaterial {
    /// Black pieces captured by White, sorted Q -> R -> B -> N -> P.
    pub white_captured_black: Vec<shakmaty::Role>,
    /// White pieces captured by Black, sorted Q -> R -> B -> N -> P.
    pub black_captured_white: Vec<shakmaty::Role>,
    /// Remaining White material minus remaining Black material (in pawn units).
    pub white_advantage: i32,
}

pub fn compute_captured_material(pos: &Chess) -> CapturedMaterial {
    use shakmaty::Role;
    let board = pos.board();
    let specs: [(Role, usize, i32); 5] = [
        (Role::Queen, 1, 9),
        (Role::Rook, 2, 5),
        (Role::Bishop, 2, 3),
        (Role::Knight, 2, 3),
        (Role::Pawn, 8, 1),
    ];
    let mut white_captured_black = Vec::new();
    let mut black_captured_white = Vec::new();
    let mut w_pts = 0i32;
    let mut b_pts = 0i32;

    for (role, start_cnt, val) in specs {
        let w_rem = board.by_piece(shakmaty::Piece { color: Color::White, role }).count();
        let b_rem = board.by_piece(shakmaty::Piece { color: Color::Black, role }).count();
        w_pts += (w_rem as i32) * val;
        b_pts += (b_rem as i32) * val;
        for _ in 0..start_cnt.saturating_sub(b_rem) {
            white_captured_black.push(role);
        }
        for _ in 0..start_cnt.saturating_sub(w_rem) {
            black_captured_white.push(role);
        }
    }
    CapturedMaterial {
        white_captured_black,
        black_captured_white,
        white_advantage: w_pts - b_pts,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use shakmaty::Role;

    #[test]
    fn captured_material_start_and_captures() {
        let start = Chess::default();
        let m0 = compute_captured_material(&start);
        assert!(m0.white_captured_black.is_empty());
        assert!(m0.black_captured_white.is_empty());
        assert_eq!(m0.white_advantage, 0);

        let g = GameRecord::from_fen("rnb1kbnr/pppp1ppp/8/4p3/4P3/5N2/PPPP1PPP/RNBQKB1R w KQkq - 0 3").unwrap();
        let m1 = compute_captured_material(&g.positions[0]);
        assert_eq!(m1.white_captured_black, vec![Role::Queen]);
        assert_eq!(m1.black_captured_white, vec![]);
        assert_eq!(m1.white_advantage, 9);
    }
}
