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

#[derive(Clone, Default)]
pub struct OpeningBook {
    pub map: HashMap<u64, OpeningInfo>,
    pub book_positions: HashSet<u64>,
}

const TSV_BASE: &str = "https://raw.githubusercontent.com/lichess-org/chess-openings/master";
const FILES: [&str; 5] = ["a.tsv", "b.tsv", "c.tsv", "d.tsv", "e.tsv"];

impl OpeningBook {
    /// Instant in-memory opening book built from embedded ECO lines (no disk I/O).
    pub fn builtin_only() -> Self {
        let mut book = OpeningBook::default();
        book.ingest_tsv(BUILTIN_FALLBACK);
        book
    }

    /// Load cached TSV files from `dir` if present (non-blocking, fast).
    pub fn load_local(dir: &Path) -> Self {
        let mut book = OpeningBook::default();
        for f in FILES {
            let p = dir.join(f);
            if let Ok(text) = std::fs::read_to_string(&p) {
                book.ingest_tsv(&text);
            }
        }
        // Always merge built-in popular ECO openings so common lines are never missing.
        book.ingest_tsv(BUILTIN_FALLBACK);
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
                if let Err(e) = std::fs::write(&p, &body) {
                    eprintln!("openings cache write error ({f}): {e}");
                }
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

    /// Length (in plies) of the continuous opening-book prefix from the standard
    /// starting position. Returns 0 for custom-FEN games or games that leave book
    /// on move 1. Once a game leaves book, later transpositions never retroactively
    /// mark earlier out-of-book moves as book.
    pub fn continuous_book_plies(&self, hashes: &[u64]) -> usize {
        let start_hash = hash_position(&Chess::default());
        if hashes.first() != Some(&start_hash) {
            return 0;
        }
        let mut plies = 0usize;
        for &h in hashes.iter().skip(1) {
            if self.book_positions.contains(&h) {
                plies += 1;
            } else {
                break;
            }
        }
        plies
    }

    /// Find the deepest known named opening in the first 30 plies and the length
    /// (in plies) of the continuous opening-book prefix.
    pub fn detect_game(&self, hashes: &[u64]) -> (Option<OpeningInfo>, usize) {
        let continuous = self.continuous_book_plies(hashes);
        let mut best: Option<OpeningInfo> = None;
        for &h in hashes.iter().take(31) {
            if let Some(info) = self.map.get(&h) {
                best = Some(info.clone());
            }
        }
        (best, continuous)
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
C42\tPetrov Defense\t1. e4 e5 2. Nf3 Nf6
C42\tPetrov Defense: Classical\t1. e4 e5 2. Nf3 Nf6 3. Nxe5 d6 4. Nf3 Nxe4 5. d4 d5 6. Bd3
C44\tScotch Game\t1. e4 e5 2. Nf3 Nc6 3. d4 exd4 4. Nxd4
C45\tScotch Game: Classical\t1. e4 e5 2. Nf3 Nc6 3. d4 exd4 4. Nxd4 Bc5 5. Be3 Qf6 6. c3 Nge7
C50\tItalian Game\t1. e4 e5 2. Nf3 Nc6 3. Bc4
C53\tItalian Game: Giuoco Piano\t1. e4 e5 2. Nf3 Nc6 3. Bc4 Bc5 4. c3 Nf6 5. d3 d6 6. O-O O-O
C54\tItalian Game: Giuoco Pianissimo\t1. e4 e5 2. Nf3 Nc6 3. Bc4 Bc5 4. c3 Nf6 5. d4 exd4 6. cxd4 Bb4+ 7. Bd2 Bxd2+ 8. Nbxd2 d5
C55\tItalian Game: Two Knights Defense\t1. e4 e5 2. Nf3 Nc6 3. Bc4 Nf6 4. d3 Bc5 5. O-O d6 6. c3 O-O
C51\tEvans Gambit\t1. e4 e5 2. Nf3 Nc6 3. Bc4 Bc5 4. b4 Bxb4 5. c3 Ba5 6. d4
C60\tRuy Lopez\t1. e4 e5 2. Nf3 Nc6 3. Bb5
C65\tRuy Lopez: Berlin Defense\t1. e4 e5 2. Nf3 Nc6 3. Bb5 Nf6 4. O-O Nxe4 5. d4 Nd6 6. Bxc6 dxc6 7. dxe5 Nf5 8. Qxd8+ Kxd8
C78\tRuy Lopez: Archangel Variation\t1. e4 e5 2. Nf3 Nc6 3. Bb5 a6 4. Ba4 Nf6 5. O-O b5 6. Bb3 Bb7
C88\tRuy Lopez: Closed Main Line\t1. e4 e5 2. Nf3 Nc6 3. Bb5 a6 4. Ba4 Nf6 5. O-O Be7 6. Re1 b5 7. Bb3 O-O 8. h3
C89\tRuy Lopez: Marshall Attack\t1. e4 e5 2. Nf3 Nc6 3. Bb5 a6 4. Ba4 Nf6 5. O-O Be7 6. Re1 b5 7. Bb3 O-O 8. c3 d5
C30\tKing's Gambit\t1. e4 e5 2. f4
C33\tKing's Gambit Accepted\t1. e4 e5 2. f4 exf4 3. Nf3 g5 4. h4 g4 5. Ne5
B20\tSicilian Defense\t1. e4 c5
B30\tSicilian Defense: Rossolimo\t1. e4 c5 2. Nf3 Nc6 3. Bb5 g6 4. O-O Bg7
B50\tSicilian Defense: Open\t1. e4 c5 2. Nf3 d6 3. d4 cxd4 4. Nxd4 Nf6 5. Nc3
B90\tSicilian Defense: Najdorf\t1. e4 c5 2. Nf3 d6 3. d4 cxd4 4. Nxd4 Nf6 5. Nc3 a6 6. Be3 e5 7. Nb3 Be6
B76\tSicilian Defense: Dragon Yugoslav Attack\t1. e4 c5 2. Nf3 d6 3. d4 cxd4 4. Nxd4 Nf6 5. Nc3 g6 6. Be3 Bg7 7. f3 O-O 8. Qd2 Nc6
B80\tSicilian Defense: Scheveningen\t1. e4 c5 2. Nf3 d6 3. d4 cxd4 4. Nxd4 Nf6 5. Nc3 e6 6. Be2 a6 7. O-O Be7
B33\tSicilian Defense: Sveshnikov\t1. e4 c5 2. Nf3 Nc6 3. d4 cxd4 4. Nxd4 Nf6 5. Nc3 e5 6. Ndb5 d6 7. Bg5 a6 8. Na3 b5
C00\tFrench Defense\t1. e4 e6
C02\tFrench Defense: Advance\t1. e4 e6 2. d4 d5 3. e5 c5 4. c3 Nc6 5. Nf3 Qb6
C11\tFrench Defense: Classical\t1. e4 e6 2. d4 d5 3. Nc3 Nf6 4. e5 Nfd7 5. f4 c5 6. Nf3 Nc6
C15\tFrench Defense: Winawer\t1. e4 e6 2. d4 d5 3. Nc3 Bb4 4. e5 c5 5. a3 Bxc3+ 6. bxc3 Ne7
B10\tCaro-Kann Defense\t1. e4 c6
B12\tCaro-Kann Defense: Advance\t1. e4 c6 2. d4 d5 3. e5 Bf5 4. Nf3 e6 5. Be2 c5
B18\tCaro-Kann Defense: Classical\t1. e4 c6 2. d4 d5 3. Nc3 dxe4 4. Nxe4 Bf5 5. Ng3 Bg6 6. h4 h6 7. Nf3 Nd7
B13\tCaro-Kann Defense: Panov-Botvinnik\t1. e4 c6 2. d4 d5 3. exd5 cxd5 4. c4 Nf6 5. Nc3 e6
D00\tQueen's Pawn Game\t1. d4
D02\tLondon System\t1. d4 d5 2. Bf4 Nf6 3. e3 c5 4. c3 Nc6 5. Nbd2
D06\tQueen's Gambit\t1. d4 d5 2. c4
D30\tQueen's Gambit Declined\t1. d4 d5 2. c4 e6
D37\tQueen's Gambit Declined: Classical\t1. d4 d5 2. c4 e6 3. Nc3 Nf6 4. Nf3 Be7 5. Bf4 O-O 6. e3
D58\tQueen's Gambit Declined: Tartakower\t1. d4 d5 2. c4 e6 3. Nc3 Nf6 4. Bg5 Be7 5. e3 O-O 6. Nf3 h6 7. Bh4 b6
D20\tQueen's Gambit Accepted\t1. d4 d5 2. c4 dxc4 3. Nf3 Nf6 4. e3 e6 5. Bxc4 c5
D10\tSlav Defense\t1. d4 d5 2. c4 c6
D17\tSlav Defense: Main Line\t1. d4 d5 2. c4 c6 3. Nf3 Nf6 4. Nc3 dxc4 5. a4 Bf5 6. Ne5 Nbd7
D45\tSemi-Slav Defense\t1. d4 d5 2. c4 c6 3. Nf3 Nf6 4. Nc3 e6 5. e3 Nbd7 6. Bd3 dxc4 7. Bxc4 b5
E06\tCatalan Opening\t1. d4 Nf6 2. c4 e6 3. g3 d5 4. Bg2 Be7 5. Nf3 O-O 6. O-O
E15\tQueen's Indian Defense\t1. d4 Nf6 2. c4 e6 3. Nf3 b6 4. g3 Ba6 5. b3 Bb4+
E32\tNimzo-Indian Defense: Classical\t1. d4 Nf6 2. c4 e6 3. Nc3 Bb4 4. Qc2 O-O 5. a3 Bxc3+ 6. Qxc3 b6
E46\tNimzo-Indian Defense: Rubinstein\t1. d4 Nf6 2. c4 e6 3. Nc3 Bb4 4. e3 O-O 5. Bd3 d5 6. Nf3 c5
D85\tGrunfeld Defense: Exchange\t1. d4 Nf6 2. c4 g6 3. Nc3 d5 4. cxd5 Nxd5 5. e4 Nxc3 6. bxc3 Bg7
E60\tKing's Indian Defense\t1. d4 Nf6 2. c4 g6
E97\tKing's Indian Defense: Mar del Plata\t1. d4 Nf6 2. c4 g6 3. Nc3 Bg7 4. e4 d6 5. Nf3 O-O 6. Be2 e5 7. O-O Nc6 8. d5 Ne7
A45\tIndian Defense\t1. d4 Nf6
A10\tEnglish Opening\t1. c4
A30\tEnglish Opening: Symmetrical\t1. c4 c5 2. Nf3 Nf6 3. Nc3 Nc6 4. g3 d5 5. cxd5 Nxd5 6. Bg2
A20\tEnglish Opening: King's English\t1. c4 e5 2. Nc3 Nf6 3. Nf3 Nc6 4. g3 d5 5. cxd5 Nxd5 6. Bg2
A04\tZukertort Opening\t1. Nf3
A00\tPolish Opening\t1. b4
A00\tGrob Opening\t1. g4
A00\tBird Opening\t1. f4
A00\tLarsen Opening\t1. b3
A01\tNimzo-Larsen Attack\t1. b3 e5 2. Bb2 Nc6 3. e3
A05\tReti Opening\t1. Nf3 Nf6 2. g3 d5 3. Bg2
A07\tKing's Indian Attack\t1. Nf3 d5 2. g3 c5 3. Bg2 Nc6 4. O-O e5 5. d3
A09\tReti Opening: Advance\t1. Nf3 d5 2. c4 d4 3. e3 Nc6
A13\tEnglish Opening: Agincourt\t1. c4 e6 2. Nf3 d5 3. g3 Nf6 4. Bg2
A15\tEnglish Opening: Anglo-Indian\t1. c4 Nf6 2. Nf3 g6 3. Nc3 Bg7 4. e4
A22\tEnglish Opening: Two Knights\t1. c4 e5 2. Nc3 Nf6 3. g3 d5 4. cxd5 Nxd5
A28\tEnglish Opening: Four Knights\t1. c4 e5 2. Nc3 Nf6 3. Nf3 Nc6 4. e4
A40\tModern Defense\t1. d4 g6 2. c4 Bg7 3. Nc3 d6 4. e4
A43\tOld Benoni Defense\t1. d4 c5 2. d5 e5 3. e4 d6
A45\tTrompowsky Attack\t1. d4 Nf6 2. Bg5
A46\tTorre Attack\t1. d4 Nf6 2. Nf3 e6 3. Bg5
A48\tLondon System: Indian Setup\t1. d4 Nf6 2. Bf4 g6 3. e3 Bg7 4. Nf3 O-O
A50\tBudapest Gambit\t1. d4 Nf6 2. c4 e5 3. dxe5 Ng4
A53\tOld Indian Defense\t1. d4 Nf6 2. c4 d6 3. Nc3 Nbd7 4. e4 e5
A57\tBenko Gambit\t1. d4 Nf6 2. c4 c5 3. d5 b5 4. cxb5 a6
A60\tBenoni Defense\t1. d4 Nf6 2. c4 c5 3. d5 e6 4. Nc3 exd5 5. cxd5 d6
A70\tBenoni Defense: Modern\t1. d4 Nf6 2. c4 c5 3. d5 e6 4. Nc3 exd5 5. cxd5 d6 6. e4 g6 7. Nf3 Bg7
A80\tDutch Defense\t1. d4 f5
A81\tDutch Defense: Leningrad\t1. d4 f5 2. g3 Nf6 3. Bg2 g6 4. Nf3 Bg7 5. O-O O-O
A85\tDutch Defense: Classical\t1. d4 f5 2. c4 Nf6 3. Nc3 e6 4. Nf3 Be7
A90\tDutch Defense: Stonewall\t1. d4 f5 2. c4 Nf6 3. g3 e6 4. Bg2 d5 5. Nf3 c6
B00\tOwen Defense\t1. e4 b6 2. d4 Bb7 3. Bd3
B00\tNimzowitsch Defense\t1. e4 Nc6 2. d4 d5
B01\tScandinavian Defense\t1. e4 d5
B01\tScandinavian Defense: Mieses-Kotrc\t1. e4 d5 2. exd5 Qxd5 3. Nc3 Qa5 4. d4 Nf6
B01\tScandinavian Defense: Modern\t1. e4 d5 2. exd5 Nf6 3. d4 Nxd5 4. Nf3
B02\tAlekhine Defense\t1. e4 Nf6 2. e5 Nd5
B03\tAlekhine Defense: Four Pawns\t1. e4 Nf6 2. e5 Nd5 3. d4 d6 4. c4 Nb6 5. f4
B06\tModern Defense: Robatsch\t1. e4 g6 2. d4 Bg7 3. Nc3 d6
B07\tPirc Defense\t1. e4 d6 2. d4 Nf6 3. Nc3 g6
B09\tPirc Defense: Austrian Attack\t1. e4 d6 2. d4 Nf6 3. Nc3 g6 4. f4 Bg7 5. Nf3
B10\tCaro-Kann Defense: Two Knights\t1. e4 c6 2. Nc3 d5 3. Nf3 Bg4
B13\tCaro-Kann Defense: Exchange\t1. e4 c6 2. d4 d5 3. exd5 cxd5 4. Bd3 Nc6
B15\tCaro-Kann Defense: Tartakower\t1. e4 c6 2. d4 d5 3. Nc3 dxe4 4. Nxe4 Nf6 5. Nxf6+ exf6
B17\tCaro-Kann Defense: Steinitz\t1. e4 c6 2. d4 d5 3. Nc3 dxe4 4. Nxe4 Nd7
B21\tSicilian Defense: Smith-Morra Gambit\t1. e4 c5 2. d4 cxd4 3. c3 dxc3 4. Nxc3
B22\tSicilian Defense: Alapin\t1. e4 c5 2. c3 d5 3. exd5 Qxd5 4. d4 Nf6
B23\tSicilian Defense: Closed\t1. e4 c5 2. Nc3 Nc6 3. g3 g6 4. Bg2 Bg7 5. d3 d6
B27\tSicilian Defense: Hyperaccelerated Dragon\t1. e4 c5 2. Nf3 g6 3. d4 cxd4 4. Nxd4 Bg7
B31\tSicilian Defense: Rossolimo Main\t1. e4 c5 2. Nf3 Nc6 3. Bb5 g6 4. Bxc6 dxc6
B32\tSicilian Defense: Kalashnikov\t1. e4 c5 2. Nf3 Nc6 3. d4 cxd4 4. Nxd4 e5 5. Nb5 d6
B40\tSicilian Defense: Kan\t1. e4 c5 2. Nf3 e6 3. d4 cxd4 4. Nxd4 a6
B44\tSicilian Defense: Taimanov\t1. e4 c5 2. Nf3 e6 3. d4 cxd4 4. Nxd4 Nc6
B51\tSicilian Defense: Moscow\t1. e4 c5 2. Nf3 d6 3. Bb5+ Bd7 4. Bxd7+ Qxd7
B60\tSicilian Defense: Richter-Rauzer\t1. e4 c5 2. Nf3 d6 3. d4 cxd4 4. Nxd4 Nf6 5. Nc3 Nc6 6. Bg5
B70\tSicilian Defense: Dragon\t1. e4 c5 2. Nf3 d6 3. d4 cxd4 4. Nxd4 Nf6 5. Nc3 g6
B84\tSicilian Defense: Classical\t1. e4 c5 2. Nf3 d6 3. d4 cxd4 4. Nxd4 Nf6 5. Nc3 e6 6. Be2 a6 7. O-O Be7 8. f4
B96\tSicilian Defense: Najdorf English Attack\t1. e4 c5 2. Nf3 d6 3. d4 cxd4 4. Nxd4 Nf6 5. Nc3 a6 6. Be3 e5 7. Nb3 Be6 8. f3
C01\tFrench Defense: Exchange\t1. e4 e6 2. d4 d5 3. exd5 exd5 4. Nf3 Bd6
C03\tFrench Defense: Tarrasch\t1. e4 e6 2. d4 d5 3. Nd2 Nf6 4. e5 Nfd7 5. Bd3 c5
C07\tFrench Defense: Tarrasch Open\t1. e4 e6 2. d4 d5 3. Nd2 c5 4. exd5 Qxd5
C10\tFrench Defense: Rubinstein\t1. e4 e6 2. d4 d5 3. Nc3 dxe4 4. Nxe4 Nd7
C11\tFrench Defense: Steinitz\t1. e4 e6 2. d4 d5 3. Nc3 Nf6 4. e5 Nfd7 5. f4 c5 6. Nf3 Nc6 7. Be3
C21\tDanish Gambit\t1. e4 e5 2. d4 exd4 3. c3 dxc3 4. Bc4
C23\tBishop's Opening\t1. e4 e5 2. Bc4 Nf6 3. d3
C25\tVienna Game\t1. e4 e5 2. Nc3
C26\tVienna Game: Falkbeer\t1. e4 e5 2. Nc3 Nf6 3. f4 d5 4. fxe5 Nxe4
C28\tVienna Game: Main Line\t1. e4 e5 2. Nc3 Nf6 3. Bc4 Nc6 4. d3 Bc5
C41\tPhilidor Defense\t1. e4 e5 2. Nf3 d6 3. d4 exd4 4. Nxd4 Nf6 5. Nc3
C42\tPetrov Defense: Stafford Gambit\t1. e4 e5 2. Nf3 Nf6 3. Nxe5 Nc6 4. Nxc6 dxc6
C44\tPonziani Opening\t1. e4 e5 2. Nf3 Nc6 3. c3 Nf6 4. d4
C46\tThree Knights Opening\t1. e4 e5 2. Nf3 Nc6 3. Nc3
C47\tFour Knights Game\t1. e4 e5 2. Nf3 Nc6 3. Nc3 Nf6
C48\tFour Knights Game: Spanish\t1. e4 e5 2. Nf3 Nc6 3. Nc3 Nf6 4. Bb5 Bb4
C49\tFour Knights Game: Scotch\t1. e4 e5 2. Nf3 Nc6 3. Nc3 Nf6 4. d4 exd4 5. Nxd4
C50\tItalian Game: Hungarian Defense\t1. e4 e5 2. Nf3 Nc6 3. Bc4 Be7
C50\tItalian Game: Jerome Gambit\t1. e4 e5 2. Nf3 Nc6 3. Bc4 Bc5 4. Bxf7+ Kxf7
C55\tItalian Game: Fried Liver Attack\t1. e4 e5 2. Nf3 Nc6 3. Bc4 Nf6 4. Ng5 d5 5. exd5 Nxd5 6. Nxf7
C57\tItalian Game: Traxler Counterattack\t1. e4 e5 2. Nf3 Nc6 3. Bc4 Nf6 4. Ng5 Bc5
C62\tRuy Lopez: Old Steinitz\t1. e4 e5 2. Nf3 Nc6 3. Bb5 d6
C63\tRuy Lopez: Schliemann Defense\t1. e4 e5 2. Nf3 Nc6 3. Bb5 f5
C68\tRuy Lopez: Exchange Variation\t1. e4 e5 2. Nf3 Nc6 3. Bb5 a6 4. Bxc6 dxc6
C70\tRuy Lopez: Cozio Defense\t1. e4 e5 2. Nf3 Nc6 3. Bb5 Nge7
C77\tRuy Lopez: Morphy Defense\t1. e4 e5 2. Nf3 Nc6 3. Bb5 a6 4. Ba4 Nf6
C80\tRuy Lopez: Open Variation\t1. e4 e5 2. Nf3 Nc6 3. Bb5 a6 4. Ba4 Nf6 5. O-O Nxe4
C84\tRuy Lopez: Closed Defense\t1. e4 e5 2. Nf3 Nc6 3. Bb5 a6 4. Ba4 Nf6 5. O-O Be7
D00\tBlackmar-Diemer Gambit\t1. d4 d5 2. e4 dxe4 3. Nc3 Nf6 4. f3
D01\tRapport-Jobava System\t1. d4 d5 2. Nc3 Nf6 3. Bf4
D02\tQueen's Pawn Game: Colle System\t1. d4 d5 2. Nf3 Nf6 3. e3 e6 4. Bd3
D08\tAlbin Countergambit\t1. d4 d5 2. c4 e5 3. dxe5 d4
D11\tSlav Defense: Modern\t1. d4 d5 2. c4 c6 3. Nf3 Nf6 4. e3 Bf5
D15\tSlav Defense: Three Knights\t1. d4 d5 2. c4 c6 3. Nf3 Nf6 4. Nc3
D26\tQueen's Gambit Accepted: Classical\t1. d4 d5 2. c4 dxc4 3. Nf3 Nf6 4. e3 e6 5. Bxc4 c5 6. O-O
D31\tQueen's Gambit Declined: Noteboom\t1. d4 d5 2. c4 e6 3. Nc3 c6 4. Nf3 dxc4
D35\tQueen's Gambit Declined: Exchange\t1. d4 d5 2. c4 e6 3. Nc3 Nf6 4. cxd5 exd5 5. Bg5
D38\tQueen's Gambit Declined: Ragozin\t1. d4 d5 2. c4 e6 3. Nc3 Nf6 4. Nf3 Bb4
D43\tSemi-Slav Defense: Moscow\t1. d4 d5 2. c4 c6 3. Nf3 Nf6 4. Nc3 e6 5. Bg5 h6
D53\tQueen's Gambit Declined: Lasker\t1. d4 d5 2. c4 e6 3. Nc3 Nf6 4. Bg5 Be7 5. e3 O-O 6. Nf3 h6 7. Bh4 Ne4
D70\tNeo-Grunfeld Defense\t1. d4 Nf6 2. c4 g6 3. g3 d5 4. Bg2 Bg7
E00\tCatalan Opening: Open\t1. d4 Nf6 2. c4 e6 3. g3 d5 4. Bg2 dxc4 5. Nf3
E12\tQueen's Indian Defense: Petrosian\t1. d4 Nf6 2. c4 e6 3. Nf3 b6 4. a3 Bb7 5. Nc3 d5
E20\tNimzo-Indian Defense\t1. d4 Nf6 2. c4 e6 3. Nc3 Bb4
E21\tNimzo-Indian Defense: Three Knights\t1. d4 Nf6 2. c4 e6 3. Nc3 Bb4 4. Nf3
E62\tKing's Indian Defense: Fianchetto\t1. d4 Nf6 2. c4 g6 3. Nc3 Bg7 4. Nf3 O-O 5. g3 d6 6. Bg2
E70\tKing's Indian Defense: Saemisch\t1. d4 Nf6 2. c4 g6 3. Nc3 Bg7 4. e4 d6 5. f3
E76\tKing's Indian Defense: Four Pawns\t1. d4 Nf6 2. c4 g6 3. Nc3 Bg7 4. e4 d6 5. f4
E90\tKing's Indian Defense: Classical\t1. d4 Nf6 2. c4 g6 3. Nc3 Bg7 4. e4 d6 5. Nf3 O-O 6. Be2 e5
";

/// Side associated with a forced opening line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ForcedOpeningSide {
    White,
    Black,
    Both,
}

#[derive(Clone, Copy, Debug)]
pub struct ForcedOpening {
    pub eco: &'static str,
    pub name: &'static str,
    pub side: ForcedOpeningSide,
    pub uci_moves: &'static [&'static str],
}

pub const FORCED_OPENINGS: &[ForcedOpening] = &[
    ForcedOpening { eco: "C30", name: "King's Gambit", side: ForcedOpeningSide::White, uci_moves: &["e2e4", "e7e5", "f2f4"] },
    ForcedOpening { eco: "C51", name: "Evans Gambit", side: ForcedOpeningSide::White, uci_moves: &["e2e4", "e7e5", "g1f3", "b8c6", "f1c4", "f8c5", "b2b4"] },
    ForcedOpening { eco: "C50", name: "Italian Game", side: ForcedOpeningSide::Both, uci_moves: &["e2e4", "e7e5", "g1f3", "b8c6", "f1c4"] },
    ForcedOpening { eco: "C60", name: "Ruy Lopez", side: ForcedOpeningSide::Both, uci_moves: &["e2e4", "e7e5", "g1f3", "b8c6", "f1b5"] },
    ForcedOpening { eco: "C45", name: "Scotch Game", side: ForcedOpeningSide::White, uci_moves: &["e2e4", "e7e5", "g1f3", "b8c6", "d2d4"] },
    ForcedOpening { eco: "C25", name: "Vienna Game", side: ForcedOpeningSide::White, uci_moves: &["e2e4", "e7e5", "b1c3"] },
    ForcedOpening { eco: "C42", name: "Petrov Defense", side: ForcedOpeningSide::Black, uci_moves: &["e2e4", "e7e5", "g1f3", "g8f6"] },
    ForcedOpening { eco: "B20", name: "Sicilian Defense", side: ForcedOpeningSide::Black, uci_moves: &["e2e4", "c7c5"] },
    ForcedOpening { eco: "C00", name: "French Defense", side: ForcedOpeningSide::Black, uci_moves: &["e2e4", "e7e6"] },
    ForcedOpening { eco: "B10", name: "Caro-Kann Defense", side: ForcedOpeningSide::Black, uci_moves: &["e2e4", "c7c6"] },
    ForcedOpening { eco: "B01", name: "Scandinavian Defense", side: ForcedOpeningSide::Black, uci_moves: &["e2e4", "d7d5"] },
    ForcedOpening { eco: "D06", name: "Queen's Gambit", side: ForcedOpeningSide::White, uci_moves: &["d2d4", "d7d5", "c2c4"] },
    ForcedOpening { eco: "D10", name: "Slav Defense", side: ForcedOpeningSide::Black, uci_moves: &["d2d4", "d7d5", "c2c4", "c7c6"] },
    ForcedOpening { eco: "D02", name: "London System", side: ForcedOpeningSide::White, uci_moves: &["d2d4", "d7d5", "c1f4"] },
    ForcedOpening { eco: "E60", name: "King's Indian Defense", side: ForcedOpeningSide::Black, uci_moves: &["d2d4", "g8f6", "c2c4", "g7g6"] },
    ForcedOpening { eco: "D80", name: "Grunfeld Defense", side: ForcedOpeningSide::Black, uci_moves: &["d2d4", "g8f6", "c2c4", "g7g6", "b1c3", "d7d5"] },
    ForcedOpening { eco: "E20", name: "Nimzo-Indian Defense", side: ForcedOpeningSide::Black, uci_moves: &["d2d4", "g8f6", "c2c4", "e7e6", "b1c3", "f8b4"] },
    ForcedOpening { eco: "A60", name: "Benoni Defense", side: ForcedOpeningSide::Black, uci_moves: &["d2d4", "g8f6", "c2c4", "c7c5", "d4d5"] },
    ForcedOpening { eco: "A10", name: "English Opening", side: ForcedOpeningSide::White, uci_moves: &["c2c4"] },
];

/// Builds a `GameRecord` from a sequence of UCI moves for forced opening training.
pub fn build_opening_game(uci_moves: &[&str]) -> crate::game::GameRecord {
    let mut g = crate::game::GameRecord::default();
    for s in uci_moves {
        if let Ok(u) = shakmaty::uci::UciMove::from_ascii(s.as_bytes()) {
            let pos = g.positions.last().cloned().unwrap_or_default();
            if let Ok(mv) = u.to_move(&pos) {
                g.push_move(mv);
            } else {
                break;
            }
        }
    }
    g
}

#[cfg(test)]
mod tests {
    use super::*;
    use shakmaty::fen::Fen;
    use shakmaty::CastlingMode;

    fn hashes_for_moves(start: Chess, sans: &[&str]) -> Vec<u64> {
        let mut pos = start;
        let mut out = vec![hash_position(&pos)];
        for s in sans {
            let mv = San::from_ascii(s.as_bytes()).unwrap().to_move(&pos).unwrap();
            pos.play_unchecked(&mv);
            out.push(hash_position(&pos));
        }
        out
    }

    #[test]
    fn continuous_book_prefix_stops_on_deviation_even_after_transposition() {
        let mut book = OpeningBook::default();
        book.ingest_tsv(BUILTIN_FALLBACK);

        // Standard Italian: 1. e4 e5 2. Nf3 Nc6 3. Bc4 -> all 5 plies in book.
        let italian = hashes_for_moves(Chess::default(), &["e4", "e5", "Nf3", "Nc6", "Bc4"]);
        let (op, plies) = book.detect_game(&italian);
        assert_eq!(plies, 5);
        assert_eq!(op.unwrap().name, "Italian Game");

        // Transposition via out-of-book move order: 1. Nf3 Nc6 (not in fallback) 2. e4 e5 3. Bc4
        // Reaches the Italian Game position at ply 5, yet left book at ply 2!
        let transposed = hashes_for_moves(Chess::default(), &["Nf3", "Nc6", "e4", "e5", "Bc4"]);
        let (op_t, plies_t) = book.detect_game(&transposed);
        assert_eq!(plies_t, 1, "Leaving book on ply 2 must NOT retroactively mark later moves as book");
        assert_eq!(
            op_t.unwrap().name,
            "Italian Game",
            "Deepest named opening should still identify the transposed opening"
        );
    }

    #[test]
    fn custom_fen_never_starts_in_book() {
        let mut book = OpeningBook::default();
        book.ingest_tsv(BUILTIN_FALLBACK);

        // Position after 1. e4 (not the standard initial position).
        let fen = "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1";
        let start: Chess = Fen::from_ascii(fen.as_bytes())
            .unwrap()
            .into_position(CastlingMode::Standard)
            .unwrap();
        let hashes = hashes_for_moves(start, &["e5", "Nf3"]);
        assert_eq!(book.continuous_book_plies(&hashes), 0);
        let (_, plies) = book.detect_game(&hashes);
        assert_eq!(plies, 0);
    }
}
