//! Background job runners: live analysis (one persistent engine) and the
//! parallel review pool (one engine instance per worker thread).

use super::{lite::LiteEngine, uci::UciStartOptions, EngineChoice, Limits, PvLine, Score, SearchInfo};
use shakmaty::{Chess, Move, Position};
use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};

// ---------------------------------------------------------------- live ----

enum LiveCmd {
    Analyze {
        job: u64,
        pos: Chess,
        history: Vec<u64>,
        limits: Limits,
        multipv: usize,
        stop: Arc<AtomicBool>,
    },
    Release,
}

pub enum LiveEvent {
    Info { job: u64, info: SearchInfo },
    Done { job: u64, lines: Vec<PvLine> },
    Error { job: u64, msg: String },
    EngineName(String),
}

pub struct LiveWorker {
    tx: Option<Sender<LiveCmd>>,
    pub rx: Receiver<LiveEvent>,
    current_stop: Option<Arc<AtomicBool>>,
    next_job: u64,
    pub current_job: u64,
    pub choice: EngineChoice,
}

impl LiveWorker {
    pub fn spawn(choice: EngineChoice, threads: usize, hash_mb: usize) -> Self {
        Self::spawn_with_options(
            choice,
            UciStartOptions {
                threads,
                hash_mb,
                ..Default::default()
            },
        )
    }

    pub fn spawn_with_options(choice: EngineChoice, opts: UciStartOptions) -> Self {
        let (tx, cmd_rx) = mpsc::channel::<LiveCmd>();
        let (ev_tx, rx) = mpsc::channel::<LiveEvent>();
        let c2 = choice.clone();
        let ev_tx_err = ev_tx.clone();
        let spawned = std::thread::Builder::new()
            .name("live-analysis".into())
            .spawn(move || live_thread(c2, opts, cmd_rx, ev_tx));
        let tx = match spawned {
            Ok(_) => Some(tx),
            Err(e) => {
                let _ = ev_tx_err.send(LiveEvent::Error {
                    job: 0,
                    msg: format!("Failed to spawn live analysis thread: {e}"),
                });
                None
            }
        };
        LiveWorker { tx, rx, current_stop: None, next_job: 1, current_job: 0, choice }
    }

    pub fn analyze(&mut self, pos: &Chess, history: Vec<u64>, limits: Limits, multipv: usize) -> u64 {
        self.stop();
        let job = self.next_job;
        self.next_job += 1;
        self.current_job = job;
        let stop = Arc::new(AtomicBool::new(false));
        self.current_stop = Some(stop.clone());
        if let Some(tx) = &self.tx {
            let _ = tx.send(LiveCmd::Analyze { job, pos: pos.clone(), history, limits, multipv, stop });
        }
        job
    }

    pub fn stop(&mut self) {
        if let Some(s) = self.current_stop.take() {
            s.store(true, Ordering::Relaxed);
        }
    }

    /// Stop any active search and shut down the underlying engine process immediately.
    pub fn release(&mut self) {
        self.stop();
        if let Some(tx) = &self.tx {
            let _ = tx.send(LiveCmd::Release);
        }
    }
}

impl Drop for LiveWorker {
    fn drop(&mut self) {
        self.stop();
        self.tx.take();
    }
}

fn live_thread(choice: EngineChoice, opts: UciStartOptions, cmd_rx: Receiver<LiveCmd>, ev: Sender<LiveEvent>) {
    let mut engine: Option<Box<dyn super::Analyzer>> = None;
    let idle_timeout = std::time::Duration::from_secs(10);
    loop {
        let mut cmd = match cmd_rx.recv_timeout(idle_timeout) {
            Ok(c) => c,
            Err(mpsc::RecvTimeoutError::Timeout) => {
                // Release idle engine process (e.g. stockfish.exe) to free CPU/RAM.
                engine = None;
                continue;
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        };
        // Skip stale requests: only the newest one matters.
        while let Ok(newer) = cmd_rx.try_recv() {
            cmd = newer;
        }
        let LiveCmd::Analyze { job, pos, history, limits, multipv, stop } = cmd else {
            engine = None;
            continue;
        };
        if stop.load(Ordering::Relaxed) {
            continue;
        }
        if engine.is_none() {
            match choice.create_with_options(&opts) {
                Ok(e) => {
                    let _ = ev.send(LiveEvent::EngineName(e.name()));
                    engine = Some(e);
                }
                Err(msg) => {
                    let _ = ev.send(LiveEvent::Error { job, msg });
                    continue;
                }
            }
        }
        let Some(eng) = engine.as_mut() else {
            continue;
        };
        let ev2 = ev.clone();
        let mut on_info = |info: &SearchInfo| {
            let _ = ev2.send(LiveEvent::Info { job, info: info.clone() });
        };
        match eng.analyze(&pos, &history, &limits, multipv, &stop, &mut on_info) {
            Ok(lines) => {
                let _ = ev.send(LiveEvent::Done { job, lines });
            }
            Err(msg) => {
                let _ = ev.send(LiveEvent::Error { job, msg });
                engine = None; // restart engine next time
            }
        }
    }
}

// -------------------------------------------------------------- review ----

#[derive(Clone)]
pub struct ReviewTask {
    pub index: usize,
    pub pos: Chess,
    pub history: Vec<u64>,
}

pub enum ReviewEvent {
    Result { index: usize, lines: Vec<PvLine> },
    Error(String),
    Finished,
}

pub struct ReviewRunner {
    pub rx: Receiver<ReviewEvent>,
    cancel: Arc<AtomicBool>,
    pub total: usize,
    pub done: usize,
    pub workers: usize,
    pub started: std::time::Instant,
}

impl ReviewRunner {
    /// Splits the game into small contiguous chunks; each worker analyses a chunk
    /// backwards (later positions first) so its hash table helps earlier positions.
    pub fn start(
        choice: EngineChoice,
        workers: usize,
        hash_mb: usize,
        tasks: Vec<ReviewTask>,
        limits: Limits,
        multipv: usize,
    ) -> Self {
        Self::start_with_options(
            choice,
            workers,
            UciStartOptions {
                threads: 1,
                hash_mb,
                ..Default::default()
            },
            tasks,
            limits,
            multipv,
        )
    }

    pub fn start_with_options(
        choice: EngineChoice,
        workers: usize,
        opts: UciStartOptions,
        tasks: Vec<ReviewTask>,
        limits: Limits,
        multipv: usize,
    ) -> Self {
        let total = tasks.len();
        let workers = workers.clamp(1, total.max(1));
        let chunk = 4usize;
        let mut queue: VecDeque<Vec<ReviewTask>> = VecDeque::new();
        for c in tasks.chunks(chunk) {
            let mut v = c.to_vec();
            v.reverse();
            queue.push_back(v);
        }
        let queue = Arc::new(Mutex::new(queue));
        let pos_cache: Arc<Mutex<HashMap<(u64, u8), Vec<PvLine>>>> =
            Arc::new(Mutex::new(HashMap::new()));
        let cancel = Arc::new(AtomicBool::new(false));
        let alive = Arc::new(AtomicUsize::new(workers));
        let (tx, rx) = mpsc::channel();
        for w in 0..workers {
            let queue = queue.clone();
            let pos_cache = pos_cache.clone();
            let cancel = cancel.clone();
            let alive = alive.clone();
            let tx = tx.clone();
            let choice = choice.clone();
            let limits = limits.clone();
            let mut w_opts = opts.clone();
            w_opts.threads = 1;
            let alive_spawn = alive.clone();
            let tx_spawn = tx.clone();
            let spawned = std::thread::Builder::new()
                .name(format!("review-{w}"))
                .spawn(move || {
                    struct FinishGuard {
                        alive: Arc<AtomicUsize>,
                        tx: Sender<ReviewEvent>,
                    }
                    impl Drop for FinishGuard {
                        fn drop(&mut self) {
                            if self.alive.fetch_sub(1, Ordering::SeqCst) == 1 {
                                let _ = self.tx.send(ReviewEvent::Finished);
                            }
                        }
                    }
                    let _guard = FinishGuard {
                        alive: alive.clone(),
                        tx: tx.clone(),
                    };
                    match choice.create_with_options(&w_opts) {
                        Ok(mut eng) => {
                            let mut sink = |_: &SearchInfo| {};
                            'outer: loop {
                                let next = queue.lock().unwrap_or_else(|e| e.into_inner()).pop_front();
                                let Some(chunk) = next else { break };
                                for t in chunk {
                                    if cancel.load(Ordering::Relaxed) {
                                        break 'outer;
                                    }
                                    let h = super::hash_position(&t.pos);
                                    let rep_count = t
                                        .history
                                        .iter()
                                        .filter(|&&x| x == h)
                                        .count()
                                        .min(255) as u8;
                                    let cache_key = (h, rep_count);
                                    let cached = pos_cache
                                        .lock()
                                        .ok()
                                        .and_then(|c| c.get(&cache_key).cloned());
                                    let lines = if t.pos.is_game_over() {
                                        Ok(vec![terminal_line(&t.pos)])
                                    } else if let Some(hit) = cached {
                                        Ok(hit)
                                    } else {
                                        let res = eng.analyze(&t.pos, &t.history, &limits, multipv, &cancel, &mut sink);
                                        if let Ok(ref ls) = res {
                                            if let Ok(mut c) = pos_cache.lock() {
                                                c.insert(cache_key, ls.clone());
                                            }
                                        }
                                        res
                                    };
                                    match lines {
                                        Ok(lines) => {
                                            let _ = tx.send(ReviewEvent::Result { index: t.index, lines });
                                        }
                                        Err(e) => {
                                            let _ = tx.send(ReviewEvent::Error(e));
                                            break 'outer;
                                        }
                                    }
                                }
                            }
                        }
                        Err(e) => {
                            let _ = tx.send(ReviewEvent::Error(e));
                        }
                    }
                });
            if let Err(e) = spawned {
                let _ = tx_spawn.send(ReviewEvent::Error(format!("Failed to spawn review worker {w}: {e}")));
                if alive_spawn.fetch_sub(1, Ordering::SeqCst) == 1 {
                    let _ = tx_spawn.send(ReviewEvent::Finished);
                }
            }
        }
        ReviewRunner { rx, cancel, total, done: 0, workers, started: std::time::Instant::now() }
    }

    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

impl Drop for ReviewRunner {
    fn drop(&mut self) {
        self.cancel();
    }
}

pub fn terminal_line(pos: &Chess) -> PvLine {
    let score = if pos.is_checkmate() { Score::Mate(0) } else { Score::Cp(0) };
    PvLine { score, depth: 0, pv: vec![] }
}

// -------------------------------------------------------------- threat ----

pub struct ThreatResult {
    pub key: u64,
    pub mv: Option<Move>,
    pub score: Option<Score>,
}

/// "What does the opponent threaten?" - search the position with the turn
/// passed to the opponent, using the built-in engine on a short time budget.
pub fn spawn_threat(pos: Chess, key: u64) -> Receiver<ThreatResult> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let res = match pos.clone().swap_turn() {
            Ok(swapped) => {
                let mut eng = LiteEngine::new(8);
                let stop = AtomicBool::new(false);
                let lines = eng.search(&swapped, &[], &Limits::depth(8).with_movetime(250), 1, &stop, &mut |_| {});
                let first = lines.into_iter().next();
                ThreatResult {
                    key,
                    mv: first.as_ref().and_then(|l| l.pv.first().cloned()),
                    score: first.map(|l| l.score),
                }
            }
            Err(_) => ThreatResult { key, mv: None, score: None },
        };
        let _ = tx.send(res);
    });
    rx
}
