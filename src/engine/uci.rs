//! UCI engine wrapper (Stockfish or any UCI compatible engine).

use super::{Analyzer, Limits, PvLine, Score, SearchInfo};
use shakmaty::fen::Fen;
use shakmaty::uci::UciMove;
use shakmaty::{CastlingMode, Chess, EnPassantMode, Move, Position};
use std::collections::HashSet;
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

#[derive(Clone, Debug)]
pub struct UciStartOptions {
    pub threads: usize,
    pub hash_mb: usize,
    pub contempt: Option<i32>,
    pub ponder: bool,
    pub syzygy_path: String,
    pub limit_strength: bool,
    pub uci_elo: Option<u32>,
    pub custom_options: Vec<(String, String)>,
}

impl Default for UciStartOptions {
    fn default() -> Self {
        UciStartOptions {
            threads: 1,
            hash_mb: 64,
            contempt: None,
            ponder: false,
            syzygy_path: String::new(),
            limit_strength: false,
            uci_elo: None,
            custom_options: Vec::new(),
        }
    }
}

pub struct UciEngine {
    child: Child,
    stdin: ChildStdin,
    lines: Receiver<String>,
    name: String,
    multipv_set: usize,
    pub supported_options: HashSet<String>,
}

impl UciEngine {
    pub fn start(path: &Path, threads: usize, hash_mb: usize) -> Result<Self, String> {
        Self::start_with_options(
            path,
            &UciStartOptions {
                threads,
                hash_mb,
                ..Default::default()
            },
        )
    }

    pub fn start_with_options(path: &Path, opts: &UciStartOptions) -> Result<Self, String> {
        let mut cmd = Command::new(path);
        cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
        if let Some(dir) = path.parent() {
            cmd.current_dir(dir);
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            cmd.creation_flags(CREATE_NO_WINDOW);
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
            supported_options: HashSet::new(),
        };
        eng.send("uci")?;
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            let line = eng.read_line(deadline)?;
            if let Some(n) = line.strip_prefix("id name ") {
                eng.name = n.trim().to_string();
            } else if let Some(rest) = line.strip_prefix("option name ") {
                if let Some((opt_name, _)) = rest.split_once(" type ") {
                    eng.supported_options.insert(opt_name.trim().to_lowercase());
                }
            }
            if line.trim() == "uciok" {
                break;
            }
        }
        eng.send(&format!("setoption name Threads value {}", opts.threads.max(1)))?;
        eng.send(&format!("setoption name Hash value {}", opts.hash_mb.max(1)))?;
        if eng.supported_options.contains("ponder") {
            let val = if opts.ponder { "true" } else { "false" };
            let _ = eng.send(&format!("setoption name Ponder value {val}"));
        }
        if let Some(c) = opts.contempt {
            if eng.supported_options.contains("contempt") {
                let _ = eng.send(&format!("setoption name Contempt value {c}"));
            }
        }
        if !opts.syzygy_path.trim().is_empty() && eng.supported_options.contains("syzygypath") {
            let _ = eng.send(&format!(
                "setoption name SyzygyPath value {}",
                opts.syzygy_path.trim()
            ));
        }
        if opts.limit_strength && eng.supported_options.contains("uci_limitstrength") {
            let _ = eng.send("setoption name UCI_LimitStrength value true");
            if let Some(elo) = opts.uci_elo {
                if eng.supported_options.contains("uci_elo") {
                    let _ = eng.send(&format!("setoption name UCI_Elo value {}", elo.clamp(400, 3200)));
                }
            }
        }
        if eng.supported_options.contains("uci_showwdl") {
            let _ = eng.send("setoption name UCI_ShowWDL value true");
        }
        for (k, v) in &opts.custom_options {
            let kt = k.trim();
            if !kt.is_empty() {
                let _ = eng.send(&format!("setoption name {kt} value {}", v.trim()));
            }
        }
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
        let _ = self.child.wait();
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
            "wdl" => {
                // Consume W/D/L values sent when UCI_ShowWDL is enabled.
                let _ = (it.next(), it.next(), it.next());
            }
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
        history: &[u64],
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
        let non_rep_moves: Vec<Move> = if history.len() >= 2 {
            legal
                .iter()
                .filter(|m| !super::would_cause_threefold(pos, history, m))
                .cloned()
                .collect()
        } else {
            Vec::new()
        };
        let use_searchmoves = !non_rep_moves.is_empty() && non_rep_moves.len() < legal.len();
        let max_pv = if use_searchmoves { non_rep_moves.len() } else { legal.len() };
        let multipv = multipv.clamp(1, max_pv);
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
        if use_searchmoves {
            go.push_str(" searchmoves");
            for m in &non_rep_moves {
                go.push(' ');
                go.push_str(&move_to_uci(m));
            }
        }
        self.send(&go)?;

        let mut committed: Vec<PvLine> = Vec::new();
        let mut fallback_bound: Option<PvLine> = None;
        let mut cur_depth: u32 = 0;
        let mut cur_lines: Vec<Option<PvLine>> = vec![None; multipv];
        let mut stop_sent = false;
        let mut stop_sent_at: Option<Instant> = None;
        let mut last_output_at = Instant::now();
        let bestmove_uci: Option<String> = loop {
            if stop.load(Ordering::Relaxed) && !stop_sent {
                self.send("stop")?;
                stop_sent = true;
                stop_sent_at = Some(Instant::now());
            }
            if let Some(st) = stop_sent_at {
                if st.elapsed() > Duration::from_secs(3) {
                    break None;
                }
            } else if !limits.infinite && last_output_at.elapsed() > Duration::from_secs(45) {
                let _ = self.send("stop");
                stop_sent = true;
                stop_sent_at = Some(Instant::now());
            }
            let line = match self.lines.recv_timeout(Duration::from_millis(30)) {
                Ok(l) => {
                    last_output_at = Instant::now();
                    l
                }
                Err(RecvTimeoutError::Timeout) => continue,
                Err(RecvTimeoutError::Disconnected) => return Err("engine process exited".into()),
            };
            if line.starts_with("bestmove") {
                break line.split_whitespace().nth(1).map(|s| s.to_string());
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
                if depth > cur_depth {
                    if cur_lines.iter().all(|x| x.is_some()) {
                        committed = cur_lines.iter().filter_map(|x| x.clone()).collect();
                    }
                    cur_depth = depth;
                    cur_lines = vec![None; multipv];
                }
                if depth == cur_depth {
                    cur_lines[mpv - 1] = Some(PvLine { score, depth, pv: moves });
                    if cur_lines.iter().all(|x| x.is_some()) {
                        committed = cur_lines.iter().filter_map(|x| x.clone()).collect();
                    }
                }
            } else if line.contains(" pv ") && (line.contains("lowerbound") || line.contains("upperbound")) {
                // Keep a fallback bound line in case bestmove arrives with no non-bound info pv.
                let mut it = line.split_whitespace();
                let mut b_depth = 0u32;
                let mut b_score = None;
                let mut b_pv = Vec::new();
                while let Some(tok) = it.next() {
                    match tok {
                        "depth" => b_depth = it.next().and_then(|v| v.parse().ok()).unwrap_or(0),
                        "score" => {
                            if let (Some(kind), Some(vs)) = (it.next(), it.next()) {
                                if let Ok(v) = vs.parse::<i32>() {
                                    b_score = Some(if kind == "mate" { Score::Mate(v) } else { Score::Cp(v) });
                                }
                            }
                        }
                        "pv" => {
                            b_pv = it.by_ref().map(|s| s.to_string()).collect();
                            break;
                        }
                        _ => {}
                    }
                }
                if let Some(sc) = b_score {
                    let moves = uci_pv_to_moves(pos, &b_pv);
                    if !moves.is_empty() {
                        fallback_bound = Some(PvLine { score: sc, depth: b_depth, pv: moves });
                    }
                }
            }
        };
        let mut raw_out: Vec<PvLine> = if cur_lines.iter().all(|x| x.is_some()) {
            let mut v: Vec<PvLine> = cur_lines.into_iter().flatten().collect();
            v.sort_by(|a, b| b.score.to_cp().cmp(&a.score.to_cp()));
            v
        } else if !committed.is_empty() {
            if let Some(l0) = cur_lines[0].clone().filter(|l| l.depth > committed[0].depth) {
                let first_mv = l0.pv.first().cloned();
                let mut v = Vec::with_capacity(multipv);
                v.push(l0);
                for item in committed {
                    if v.len() >= multipv {
                        break;
                    }
                    if item.pv.first() != first_mv.as_ref() {
                        v.push(item);
                    }
                }
                v
            } else {
                committed.sort_by(|a, b| b.score.to_cp().cmp(&a.score.to_cp()));
                committed
            }
        } else {
            let mut v: Vec<PvLine> = cur_lines.into_iter().flatten().collect();
            v.sort_by(|a, b| b.score.to_cp().cmp(&a.score.to_cp()));
            v
        };
        let mut out: Vec<PvLine> = Vec::with_capacity(raw_out.len());
        for line in raw_out.drain(..) {
            let first = line.pv.first();
            if !out.iter().any(|existing| existing.pv.first() == first) {
                out.push(line);
            }
        }
        if out.is_empty() {
            if let Some(fb) = fallback_bound {
                out.push(fb);
            } else if let Some(bm) = bestmove_uci {
                if let Ok(u) = UciMove::from_ascii(bm.as_bytes()) {
                    if let Ok(m) = u.to_move(pos) {
                        out.push(PvLine { score: Score::Cp(0), depth: 0, pv: vec![m] });
                    }
                }
            }
        }
        if out.is_empty() {
            return Err("engine returned no analysis".into());
        }
        Ok(super::filter_threefold_lines(pos, history, out))
    }
}

/// Map a castling move to UCI respecting standard castling notation.
pub fn move_to_uci(m: &Move) -> String {
    UciMove::from_move(m, CastlingMode::Standard).to_string()
}
