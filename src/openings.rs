//! Opening book / ECO detection using Lichess chess-openings TSV files (CC0).
//! Downloads a.tsv .. e.tsv once into `assets/openings/` and caches Zobrist hashes in memory.

use crate::engine::hash_position;
use crate::net;
use shakmaty::san::San;
use shakmaty::{Chess, Position};
use std::collections::{HashMap, HashSet};
use std::path::Path;

#[derive(Clone, Debug)]
pub struct OpeningInfo {
    pub eco: String,
    pub name: String,
}

#[derive(Default)]
pub struct OpeningBook {
    pub map: HashMap<u64, OpeningInfo>,
    pub book_positions: HashSet<u64>,
}

const TSV_BASE: &str = "https://raw.githubusercontent.com/lichess-org/chess-openings/master";
const FILES: [&str; 5] = ["a.tsv", "b.tsv", "c.tsv", "d.tsv", "e.tsv"];

impl OpeningBook {
    /// Load cached TSV files from `dir` if present (non-blocking, fast).
    pub fn load_local(dir: &Path) -> Self {
        let mut book = OpeningBook::default();
        for f in FILES {
            let p = dir.join(f);
            if let Ok(text) = std::fs::read_to_string(&p) {
                book.ingest_tsv(&text);
            }
        }
        // Fallback minimal built-in openings if nothing was downloaded yet.
        if book.map.is_empty() {
            book.ingest_tsv(BUILTIN_FALLBACK);
        }
        book
    }

    /// Download all 5 ECO TSV files into `dir` and return the populated book.
    pub fn download_and_load(dir: &Path) -> Result<Self, String> {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        let mut book = OpeningBook::default();
        for f in FILES {
            let p = dir.join(f);
            let text = if p.exists() {
                std::fs::read_to_string(&p).map_err(|e| e.to_string())?
            } else {
                let url = format!("{TSV_BASE}/{f}");
                let body = net::get_string(&url, None)?;
                let _ = std::fs::write(&p, &body);
                body
            };
            book.ingest_tsv(&text);
        }
        Ok(book)
    }

    fn ingest_tsv(&mut self, tsv: &str) {
        for (i, line) in tsv.lines().enumerate() {
            if i == 0 && line.starts_with("eco\t") {
                continue;
            }
            let mut cols = line.split('\t');
            let Some(eco) = cols.next() else { continue };
            let Some(name) = cols.next() else { continue };
            let Some(pgn) = cols.next() else { continue };
            if let Some(hashes) = play_pgn_line(pgn) {
                for &h in &hashes {
                    self.book_positions.insert(h);
                }
                if let Some(&last_hash) = hashes.last() {
                    self.map.entry(last_hash).or_insert_with(|| OpeningInfo {
                        eco: eco.trim().to_string(),
                        name: name.trim().to_string(),
                    });
                }
            }
        }
    }

    pub fn lookup(&self, hash: u64) -> Option<&OpeningInfo> {
        self.map.get(&hash)
    }

    pub fn is_book_position(&self, hash: u64) -> bool {
        self.book_positions.contains(&hash)
    }

    /// Find the deepest known opening along a sequence of position hashes.
    pub fn detect_game(&self, hashes: &[u64]) -> (Option<OpeningInfo>, usize) {
        let mut best: Option<OpeningInfo> = None;
        let mut last_book_ply = 0usize;
        for (ply, &h) in hashes.iter().enumerate() {
            if let Some(info) = self.map.get(&h) {
                best = Some(info.clone());
                last_book_ply = ply;
            }
        }
        (best, last_book_ply)
    }
}

fn play_pgn_line(pgn: &str) -> Option<Vec<u64>> {
    let mut pos = Chess::default();
    let mut hashes = Vec::new();
    for tok in pgn.split_whitespace() {
        let mut t = tok;
        let digits = t.chars().take_while(|c| c.is_ascii_digit()).count();
        if digits > 0 && t[digits..].starts_with('.') {
            t = t[digits..].trim_start_matches('.');
        }
        if t.is_empty() {
            continue;
        }
        let san = San::from_ascii(t.as_bytes()).ok()?;
        let m = san.to_move(&pos).ok()?;
        pos.play_unchecked(&m);
        hashes.push(hash_position(&pos));
    }
    if hashes.is_empty() { None } else { Some(hashes) }
}

const BUILTIN_FALLBACK: &str = "\
eco\tname\tpgn
C20\tKing's Pawn Game\t1. e4
B00\tKing's Pawn Opening\t1. e4
C40\tKing's Knight Opening\t1. e4 e5 2. Nf3
C50\tItalian Game\t1. e4 e5 2. Nf3 Nc6 3. Bc4
C60\tRuy Lopez\t1. e4 e5 2. Nf3 Nc6 3. Bb5
B20\tSicilian Defense\t1. e4 c5
C00\tFrench Defense\t1. e4 e6
B10\tCaro-Kann Defense\t1. e4 c6
D00\tQueen's Pawn Game\t1. d4
D06\tQueen's Gambit\t1. d4 d5 2. c4
D30\tQueen's Gambit Declined\t1. d4 d5 2. c4 e6
D20\tQueen's Gambit Accepted\t1. d4 d5 2. c4 dxc4
D10\tSlav Defense\t1. d4 d5 2. c4 c6
E60\tKing's Indian Defense\t1. d4 Nf6 2. c4 g6
A45\tIndian Defense\t1. d4 Nf6
A10\tEnglish Opening\t1. c4
A04\tZukertort Opening\t1. Nf3
";
