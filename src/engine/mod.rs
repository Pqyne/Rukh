//! Engine layer: common types, the built-in Rukh Lite engine, UCI engines
//! (Stockfish or any other) and background job runners.

pub mod board;
pub mod eval;
pub mod jobs;
pub mod lite;
pub mod nnue;
pub mod pro;
pub mod see;
pub mod stockfish_dl;
pub mod uci;

use shakmaty::{Chess, Move};
use std::sync::atomic::AtomicBool;

/// Score from the side-to-move point of view.
/// `Mate(n)`: n > 0 side to move mates in n, n < 0 side to move is mated in -n,
/// n == 0 side to move is already checkmated.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Score {
    Cp(i32),
    Mate(i32),
}

impl Score {
    pub fn negate(self) -> Score {
        match self {
            Score::Cp(c) => Score::Cp(c.saturating_neg()),
            Score::Mate(0) => Score::Mate(0),
            Score::Mate(n) => Score::Mate(n.saturating_neg()),
        }
    }

    /// Centipawns with mates mapped to very large values (for sorting/graphs).
    pub fn to_cp(self) -> i32 {
        match self {
            Score::Cp(c) => c,
            Score::Mate(n) if n > 0 => 100_000 - n * 100,
            Score::Mate(n) => -100_000 - n * 100,
        }
    }

    /// Expected win percentage 0..100 for the side to move (Lichess model).
    pub fn win_percent(self) -> f64 {
        match self {
            Score::Mate(n) if n > 0 => 100.0,
            Score::Mate(_) => 0.0,
            Score::Cp(c) => {
                let cp = c.clamp(-1000, 1000) as f64;
                50.0 + 50.0 * (2.0 / (1.0 + (-0.003_682_08 * cp).exp()) - 1.0)
            }
        }
    }

    /// Human readable, e.g. "+1.25", "-0.40", "M3", "-M2".
    pub fn display(self) -> String {
        match self {
            Score::Cp(c) => format!("{:+.2}", c as f64 / 100.0),
            Score::Mate(0) => "#".to_string(),
            Score::Mate(n) if n > 0 => format!("M{n}"),
            Score::Mate(n) => format!("-M{}", -n),
        }
    }

    /// Convert to White's point of view given whose turn it is.
    pub fn for_white(self, white_to_move: bool) -> Score {
        if white_to_move {
            self
        } else {
            self.negate()
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Limits {
    pub depth: Option<u32>,
    pub movetime_ms: Option<u64>,
    pub nodes: Option<u64>,
    pub infinite: bool,
}

impl Limits {
    pub fn depth(d: u32) -> Self {
        Limits { depth: Some(d), ..Default::default() }
    }
    pub fn infinite() -> Self {
        Limits { infinite: true, ..Default::default() }
    }
    pub fn with_movetime(mut self, ms: u64) -> Self {
        self.movetime_ms = Some(ms);
        self
    }
}

#[derive(Clone, Debug)]
pub struct PvLine {
    pub score: Score,
    pub depth: u32,
    pub pv: Vec<Move>,
}

#[derive(Clone, Debug)]
pub struct SearchInfo {
    pub depth: u32,
    pub multipv: usize,
    pub score: Score,
    pub pv: Vec<Move>,
    pub nodes: u64,
    pub nps: u64,
    pub time_ms: u64,
}

/// Anything that can analyse a position: the built-in engine or a UCI process.
pub trait Analyzer: Send {
    fn name(&self) -> String;
    fn analyze(
        &mut self,
        pos: &Chess,
        history: &[u64],
        limits: &Limits,
        multipv: usize,
        stop: &AtomicBool,
        on_info: &mut dyn FnMut(&SearchInfo),
    ) -> Result<Vec<PvLine>, String>;
}

#[derive(Clone, Debug, PartialEq)]
pub enum EngineChoice {
    Lite,
    Pro,
    Uci(std::path::PathBuf),
}

impl EngineChoice {
    pub fn label(&self) -> String {
        match self {
            EngineChoice::Lite => "Rukh Lite (built-in)".to_string(),
            EngineChoice::Pro => "Rukh Pro (built-in)".to_string(),
            EngineChoice::Uci(p) => p
                .file_stem()
                .map(|f| f.to_string_lossy().to_string())
                .unwrap_or_else(|| "UCI engine".into()),
        }
    }

    /// Create an analyzer instance. `threads`/`hash_mb` only apply to UCI/Pro engines.
    pub fn create(&self, threads: usize, hash_mb: usize) -> Result<Box<dyn Analyzer>, String> {
        self.create_with_options(&uci::UciStartOptions {
            threads,
            hash_mb,
            ..Default::default()
        })
    }

    pub fn create_with_options(&self, opts: &uci::UciStartOptions) -> Result<Box<dyn Analyzer>, String> {
        match self {
            EngineChoice::Lite => Ok(Box::new(lite::LiteEngine::new(opts.hash_mb.clamp(1, 256)))),
            EngineChoice::Pro => Ok(Box::new(pro::ProEngine::new(
                opts.threads,
                opts.hash_mb.clamp(8, 512),
            ))),
            EngineChoice::Uci(path) => Ok(Box::new(uci::UciEngine::start_with_options(path, opts)?)),
        }
    }
}

/// Zobrist hash used everywhere (repetition detection, opening book, caches).
pub fn hash_position(pos: &Chess) -> u64 {
    use shakmaty::zobrist::{Zobrist64, ZobristHash};
    use shakmaty::EnPassantMode;
    pos.zobrist_hash::<Zobrist64>(EnPassantMode::Legal).0
}

/// Returns `true` if playing `mv` from `pos` creates a 3rd occurrence (threefold repetition)
/// of a position already present at least twice in `history` (including `pos`).
pub fn would_cause_threefold(pos: &Chess, history: &[u64], mv: &Move) -> bool {
    use shakmaty::Position;
    let mut after = pos.clone();
    after.play_unchecked(mv);
    let after_key = hash_position(&after);
    let cur_key = hash_position(pos);
    let mut count = history.iter().filter(|&&h| h == after_key).count();
    if history.last() != Some(&cur_key) && cur_key == after_key {
        count += 1;
    }
    count >= 2
}

/// Moves any PV line whose first move causes a threefold repetition after all
/// non-repeating lines, keeping the engine's score order within each group.
pub fn filter_threefold_lines(pos: &Chess, history: &[u64], lines: Vec<PvLine>) -> Vec<PvLine> {
    if history.len() < 2 || lines.is_empty() {
        return lines;
    }
    let mut ok = Vec::with_capacity(lines.len());
    let mut rep = Vec::new();
    for line in lines {
        if line.pv.first().is_some_and(|m| would_cause_threefold(pos, history, m)) {
            rep.push(line);
        } else {
            ok.push(line);
        }
    }
    if ok.is_empty() {
        rep
    } else {
        ok.extend(rep);
        ok
    }
}
