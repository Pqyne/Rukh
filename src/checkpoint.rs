//! Persistent pause/resume checkpoint for interrupted game reviews.

use crate::engine::{PvLine, Score};
use crate::game::GameRecord;
use serde::{Deserialize, Serialize};
use shakmaty::uci::UciMove;
use shakmaty::Position;
use std::path::PathBuf;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SavedPvLine {
    pub cp: Option<i32>,
    pub mate: Option<i32>,
    pub depth: u32,
    pub pv_uci: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ReviewCheckpoint {
    pub pgn: String,
    pub engine_label: String,
    pub depth: u32,
    pub movetime_ms: u64,
    pub multipv: usize,
    pub total_positions: usize,
    pub completed: Vec<(usize, Vec<SavedPvLine>)>,
}

impl ReviewCheckpoint {
    pub fn done_count(&self) -> usize {
        self.completed.len()
    }
}

fn path() -> PathBuf {
    PathBuf::from("assets/review_checkpoint.json")
}

pub fn save_checkpoint(cp: &ReviewCheckpoint) {
    if let Ok(json) = serde_json::to_string(cp) {
        let _ = crate::fs_atomic::write_atomic(&path(), json.as_bytes());
    }
}

pub fn load_checkpoint() -> Option<ReviewCheckpoint> {
    let raw = std::fs::read_to_string(path()).ok()?;
    serde_json::from_str(&raw).ok()
}

pub fn clear_checkpoint() {
    let _ = std::fs::remove_file(path());
}

pub fn positions_to_saved(positions: &[Option<Vec<PvLine>>]) -> Vec<(usize, Vec<SavedPvLine>)> {
    let mut out = Vec::new();
    for (idx, opt) in positions.iter().enumerate() {
        let Some(lines) = opt else { continue };
        let saved: Vec<SavedPvLine> = lines
            .iter()
            .map(|l| {
                let (cp, mate) = match l.score {
                    Score::Cp(c) => (Some(c), None),
                    Score::Mate(m) => (None, Some(m)),
                };
                let pv_uci = l
                    .pv
                    .iter()
                    .map(crate::engine::uci::move_to_uci)
                    .collect();
                SavedPvLine {
                    cp,
                    mate,
                    depth: l.depth,
                    pv_uci,
                }
            })
            .collect();
        out.push((idx, saved));
    }
    out
}

pub fn saved_to_positions(
    game: &GameRecord,
    completed: &[(usize, Vec<SavedPvLine>)],
) -> Vec<Option<Vec<PvLine>>> {
    let mut out = vec![None; game.len() + 1];
    for (idx, lines) in completed {
        if *idx >= out.len() || *idx >= game.positions.len() {
            continue;
        }
        let base_pos = &game.positions[*idx];
        let mut parsed = Vec::with_capacity(lines.len());
        for sl in lines {
            let score = if let Some(m) = sl.mate {
                Score::Mate(m)
            } else {
                Score::Cp(sl.cp.unwrap_or(0))
            };
            let mut p = base_pos.clone();
            let mut pv = Vec::new();
            for s in &sl.pv_uci {
                let Ok(u) = UciMove::from_ascii(s.as_bytes()) else { break };
                let Ok(m) = u.to_move(&p) else { break };
                p.play_unchecked(&m);
                pv.push(m);
            }
            parsed.push(PvLine {
                score,
                depth: sl.depth,
                pv,
            });
        }
        out[*idx] = Some(parsed);
    }
    out
}
