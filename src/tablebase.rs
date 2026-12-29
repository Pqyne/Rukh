//! Syzygy endgame tablebase probing via Lichess online tablebase API (<= 7 pieces).

use crate::net;
use shakmaty::fen::Fen;
use shakmaty::{Chess, EnPassantMode, Position};
use std::sync::mpsc::{self, Receiver};

#[derive(Clone, Debug)]
pub struct TablebaseMove {
    pub uci: String,
    pub san: String,
    pub category: String,
    pub dtz: Option<i32>,
    pub dtm: Option<i32>,
}

#[derive(Clone, Debug)]
pub struct TablebaseInfo {
    pub hash: u64,
    pub category: String,
    pub dtz: Option<i32>,
    pub dtm: Option<i32>,
    pub checkmate: bool,
    pub stalemate: bool,
    pub moves: Vec<TablebaseMove>,
}

pub fn can_probe(pos: &Chess) -> bool {
    pos.board().occupied().count() <= 7
}

pub fn probe_online(pos: &Chess, hash: u64) -> Result<TablebaseInfo, String> {
    if !can_probe(pos) {
        return Err("More than 7 pieces on board.".into());
    }
    let fen = Fen::from_position(pos.clone(), EnPassantMode::Legal).to_string();
    let encoded = fen.replace(' ', "_");
    let url = format!("https://tablebase.lichess.ovh/standard?fen={encoded}");
    let body = net::get_string(&url, Some("application/json"))?;
    let v: serde_json::Value =
        serde_json::from_str(&body).map_err(|e| format!("Bad tablebase JSON: {e}"))?;

    let category = v
        .get("category")
        .and_then(|x| x.as_str())
        .unwrap_or("unknown")
        .to_string();
    let dtz = v.get("dtz").and_then(|x| x.as_i64()).map(|n| n as i32);
    let dtm = v.get("dtm").and_then(|x| x.as_i64()).map(|n| n as i32);
    let checkmate = v.get("checkmate").and_then(|x| x.as_bool()).unwrap_or(false);
    let stalemate = v.get("stalemate").and_then(|x| x.as_bool()).unwrap_or(false);

    let mut moves = Vec::new();
    if let Some(arr) = v.get("moves").and_then(|x| x.as_array()) {
        for item in arr.iter().take(10) {
            let uci = item
                .get("uci")
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .to_string();
            let san = item
                .get("san")
                .and_then(|x| x.as_str())
                .unwrap_or(&uci)
                .to_string();
            let mcat = item
                .get("category")
                .and_then(|x| x.as_str())
                .unwrap_or("unknown")
                .to_string();
            let mdtz = item.get("dtz").and_then(|x| x.as_i64()).map(|n| n as i32);
            let mdtm = item.get("dtm").and_then(|x| x.as_i64()).map(|n| n as i32);
            if !uci.is_empty() {
                moves.push(TablebaseMove {
                    uci,
                    san,
                    category: mcat,
                    dtz: mdtz,
                    dtm: mdtm,
                });
            }
        }
    }

    Ok(TablebaseInfo {
        hash,
        category,
        dtz,
        dtm,
        checkmate,
        stalemate,
        moves,
    })
}

pub fn spawn_tablebase_probe(pos: Chess, hash: u64) -> Receiver<Result<TablebaseInfo, String>> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(probe_online(&pos, hash));
    });
    rx
}
