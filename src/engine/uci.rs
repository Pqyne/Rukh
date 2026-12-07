//! UCI engine wrapper (Stockfish or any UCI compatible engine).

use super::{Analyzer, Limits, PvLine, Score, SearchInfo};
use shakmaty::fen::Fen;
use shakmaty::uci::UciMove;
use shakmaty::{CastlingMode, Chess, EnPassantMode, Move, Position};
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

pub struct UciEngine {
    child: Child,
    stdin: ChildStdin,
    lines: Receiver<String>,
    name: String,
    multipv_set: usize,
}

impl UciEngine {
    pub fn start(path: &Path, threads: usize, hash_mb: usize) -> Result<Self, String> {
        let mut cmd = Command::new(path);
        cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
        if let Some(dir) = path.parent() {
            cmd.current_dir(dir);
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            const BELOW_NORMAL_PRIORITY_CLASS: u32 = 0x0000_4000;
            cmd.creation_flags(CREATE_NO_WINDOW | BELOW_NORMAL_PRIORITY_CLASS);
        }
        let mut child = cmd
            .spawn()
            .map_err(|e| format!("Cannot start engine {}: {e}", path.display()))?;
        let stdin = child.stdin.take().ok_or("no stdin")?;
        let stdout = child.stdout.take().ok_or("no stdout")?;
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let reader = BufReader::new(stdout);
            for line in reader.lines() {
                match line {
                    Ok(l) => {
                        if tx.send(l).is_err() {
                            break;
                        }
                    }
                    Err(_) => break,
                }
            }
        });
        let mut eng = UciEngine {
            child,
            stdin,
            lines: rx,
            name: path
                .file_stem()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_else(|| "UCI".into()),
            multipv_set: 0,
        };
        eng.send("uci")?;
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            let line = eng.read_line(deadline)?;
            if let Some(n) = line.strip_prefix("id name ") {
                eng.name = n.trim().to_string();
            }
            if line.trim() == "uciok" {
                break;
            }
        }
        eng.send(&format!("setoption name Threads value {}", threads.max(1)))?;
        eng.send(&format!("setoption name Hash value {}", hash_mb.max(1)))?;
        eng.sync()?;
        Ok(eng)
    }

    fn send(&mut self, cmd: &str) -> Result<(), String> {
        writeln!(self.stdin, "{cmd}").map_err(|e| format!("engine write failed: {e}"))?;
        self.stdin.flush().map_err(|e| format!("engine flush failed: {e}"))
    }

    fn read_line(&self, deadline: Instant) -> Result<String, String> {
        let now = Instant::now();
        if now >= deadline {
            return Err("engine timeout".into());
        }
        match self.lines.recv_timeout(deadline - now) {
            Ok(l) => Ok(l),
            Err(RecvTimeoutError::Timeout) => Err("engine timeout".into()),
            Err(RecvTimeoutError::Disconnected) => Err("engine process exited".into()),
        }
    }

    fn sync(&mut self) -> Result<(), String> {
        self.send("isready")?;
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            if self.read_line(deadline)?.trim() == "readyok" {
                return Ok(());
            }
        }
    }

    pub fn new_game(&mut self) -> Result<(), String> {
        self.send("ucinewgame")?;
        self.sync()
    }
}

impl Drop for UciEngine {
    fn drop(&mut self) {
        let _ = self.send("stop");
        let _ = self.send("quit");
        let start = Instant::now();
        while start.elapsed() < Duration::from_millis(300) {
            if let Ok(Some(_)) = self.child.try_wait() {
                return;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        let _ = self.child.kill();
    }
}

/// Parse "info ..." line into (depth, multipv, score, nodes, nps, time, pv tokens).
fn parse_info(line: &str) -> Option<(u32, usize, Score, u64, u64, u64, Vec<String>)> {
    let mut it = line.split_whitespace();
    if it.next()? != "info" {
        return None;
    }
    let mut depth = None;
    let mut multipv = 1usize;
    let mut score = None;
    let mut nodes = 0u64;
    let mut nps = 0u64;
    let mut time = 0u64;
    let mut pv = Vec::new();
    let mut bound = false;
    while let Some(tok) = it.next() {
        match tok {
            "depth" => depth = it.next().and_then(|v| v.parse().ok()),
            "multipv" => multipv = it.next().and_then(|v| v.parse().ok()).unwrap_or(1),
            "nodes" => nodes = it.next().and_then(|v| v.parse().ok()).unwrap_or(0),
            "nps" => nps = it.next().and_then(|v| v.parse().ok()).unwrap_or(0),
            "time" => time = it.next().and_then(|v| v.parse().ok()).unwrap_or(0),
            "score" => {
                let kind = it.next()?;
                let v: i32 = it.next()?.parse().ok()?;
                score = Some(if kind == "mate" { Score::Mate(v) } else { Score::Cp(v) });
            }
            "lowerbound" | "upperbound" => bound = true,
            "pv" => {
                pv = it.by_ref().map(|s| s.to_string()).collect();
                break;
            }
            "string" => return None,
            _ => {}
        }
    }
    if bound || pv.is_empty() {
        return None;
    }
    Some((depth?, multipv, score?, nodes, nps, time, pv))
}

fn uci_pv_to_moves(pos: &Chess, pv: &[String]) -> Vec<Move> {
    let mut p = pos.clone();
    let mut out = Vec::new();
    for s in pv {
        let Ok(u) = UciMove::from_ascii(s.as_bytes()) else { break };
        let Ok(m) = u.to_move(&p) else { break };
        p.play_unchecked(&m);
        out.push(m);
    }
    out
}

impl Analyzer for UciEngine {
    fn name(&self) -> String {
        self.name.clone()
    }

    fn analyze(
        &mut self,
        pos: &Chess,
        _history: &[u64],
        limits: &Limits,
        multipv: usize,
        stop: &AtomicBool,
        on_info: &mut dyn FnMut(&SearchInfo),
    ) -> Result<Vec<PvLine>, String> {
        let legal = pos.legal_moves();
        if legal.is_empty() {
            let score = if pos.is_check() { Score::Mate(0) } else { Score::Cp(0) };
            return Ok(vec![PvLine { score, depth: 0, pv: vec![] }]);
        }
        let multipv = multipv.clamp(1, legal.len());
        if self.multipv_set != multipv {
            self.send(&format!("setoption name MultiPV value {multipv}"))?;
            self.multipv_set = multipv;
        }
        let fen = Fen::from_position(pos.clone(), EnPassantMode::Legal);
        self.send(&format!("position fen {fen}"))?;
        let mut go = String::from("go");
        if limits.infinite {
            go.push_str(" infinite");
        } else {
            if let Some(d) = limits.depth {
                go.push_str(&format!(" depth {d}"));
            }
            if let Some(t) = limits.movetime_ms {
                go.push_str(&format!(" movetime {t}"));
            }
            if let Some(n) = limits.nodes {
                go.push_str(&format!(" nodes {n}"));
            }
            if go == "go" {
                go.push_str(" depth 18");
            }
        }
        self.send(&go)?;

        let mut lines: Vec<Option<PvLine>> = vec![None; multipv];
        let mut stop_sent = false;
        loop {
            if stop.load(Ordering::Relaxed) && !stop_sent {
                self.send("stop")?;
                stop_sent = true;
            }
            let line = match self.lines.recv_timeout(Duration::from_millis(30)) {
                Ok(l) => l,
                Err(RecvTimeoutError::Timeout) => continue,
                Err(RecvTimeoutError::Disconnected) => return Err("engine process exited".into()),
            };
            if line.starts_with("bestmove") {
                break;
            }
            if let Some((depth, mpv, score, nodes, nps, time, pv)) = parse_info(&line) {
                let moves = uci_pv_to_moves(pos, &pv);
                if moves.is_empty() || mpv == 0 || mpv > multipv {
                    continue;
                }
                on_info(&SearchInfo {
                    depth,
                    multipv: mpv,
                    score,
                    pv: moves.clone(),
                    nodes,
                    nps,
                    time_ms: time,
                });
                lines[mpv - 1] = Some(PvLine { score, depth, pv: moves });
            }
        }
        let mut out: Vec<PvLine> = lines.into_iter().flatten().collect();
        out.sort_by(|a, b| b.score.to_cp().cmp(&a.score.to_cp()));
        if out.is_empty() {
            return Err("engine returned no analysis".into());
        }
        Ok(out)
    }
}

/// Map a castling move to UCI respecting standard castling notation.
pub fn move_to_uci(m: &Move) -> String {
    UciMove::from_move(m, CastlingMode::Standard).to_string()
}
