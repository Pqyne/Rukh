//! Batch game review runner, rich aggregate summary, and creative behavioral
//! & strategic analytics (Playstyle DNA, Legend Comparison, Courage vs Timidity,
//! Blindspot Profiler, Peak Mental Hour, Premature Move Radar, Opponent Scout,
//! Quick-Kill vs Slow-Squeeze).

use crate::engine::jobs::{terminal_line, ReviewEvent, ReviewRunner, ReviewTask};
use crate::engine::uci::UciStartOptions;
use crate::engine::{EngineChoice, Limits};
use crate::game::{move_squares, GameRecord, GameSource};
use crate::history::ReviewHistory;
use crate::openings::OpeningBook;
use crate::pgn::parse_pgn;
use crate::review::{ClassificationConfig, GameReview, MoveClass};
use crate::training::{extract_puzzles_from_review, ChessPuzzle, PuzzleCategory};
use serde::{Deserialize, Serialize};
use shakmaty::{Color, Position, Role};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct HighlightMoment {
    pub label: String,
    pub game_title: String,
    pub opponent: String,
    pub move_no: usize,
    pub san: String,
    pub best_san: String,
    pub reason: String,
    pub pgn: String,
    pub ply: usize,
    pub sharpness: f64,
    pub win_loss: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct OpeningStat {
    pub opening: String,
    pub games: usize,
    pub wins: usize,
    pub draws: usize,
    pub losses: usize,
    pub avg_accuracy: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TimeControlStat {
    pub category: String,
    pub games: usize,
    pub wins: usize,
    pub draws: usize,
    pub losses: usize,
    pub avg_accuracy: f64,
    pub avg_acpl: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TrendPoint {
    pub label: String,
    pub accuracy: f64,
    pub est_rating: u32,
    pub acpl: f64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct PlaystyleDna {
    pub aggressive: f64,
    pub positional: f64,
    pub tactical: f64,
    pub defensive: f64,
    pub risk_taker: f64,
    pub patient: f64,
}

impl PlaystyleDna {
    pub fn as_array(&self) -> [f64; 6] {
        [
            self.aggressive,
            self.positional,
            self.tactical,
            self.defensive,
            self.risk_taker,
            self.patient,
        ]
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LegendMatch {
    pub name: String,
    pub similarity: f64,
    pub note: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct CourageProfile {
    pub sacrifices_played: usize,
    pub brilliant_sacs: usize,
    pub missed_chances: usize,
    pub draws_total: usize,
    pub courage_score: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct BlindspotStat {
    pub category: String,
    pub count: usize,
    pub avg_loss: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PeakHourBucket {
    pub label: String,
    pub games: usize,
    pub avg_accuracy: f64,
    pub blunder_rate: f64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct PrematureMoveReport {
    pub count: usize,
    pub examples: Vec<HighlightMoment>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct KillStyleReport {
    pub quick_kills: usize,
    pub slow_squeezes: usize,
    pub medium_wins: usize,
    pub avg_win_moves: f64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct OpponentScoutReport {
    pub opponent: String,
    pub games: usize,
    pub wins: usize,
    pub draws: usize,
    pub losses: usize,
    pub white_openings: Vec<OpeningStat>,
    pub black_openings: Vec<OpeningStat>,
    pub opening_errors: usize,
    pub middlegame_errors: usize,
    pub endgame_errors: usize,
    pub recommendations: Vec<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct BatchSummary {
    pub player_name: String,
    pub games_count: usize,
    pub wins: usize,
    pub draws: usize,
    pub losses: usize,
    pub avg_accuracy: f64,
    pub avg_acpl: f64,
    pub avg_est_rating: u32,
    pub total_brilliant: usize,
    pub total_great: usize,
    pub total_blunders: usize,
    pub total_mistakes: usize,
    pub missed_wins: usize,
    pub missed_mates: usize,
    pub only_move_total: usize,
    pub only_move_found: usize,
    pub best_sacrifice: Option<HighlightMoment>,
    #[serde(default)]
    pub brilliants: Vec<HighlightMoment>,
    pub best_move: Option<HighlightMoment>,
    pub missed_examples: Vec<HighlightMoment>,
    pub generated_puzzles: Vec<ChessPuzzle>,
    pub openings: Vec<OpeningStat>,
    pub time_controls: Vec<TimeControlStat>,
    pub trend: Vec<TrendPoint>,
    pub dna: PlaystyleDna,
    pub legend_matches: Vec<LegendMatch>,
    pub courage: CourageProfile,
    pub blindspots: Vec<BlindspotStat>,
    pub peak_hours: Vec<PeakHourBucket>,
    pub premature: PrematureMoveReport,
    pub kill_style: KillStyleReport,
}

impl BatchSummary {
    fn path() -> PathBuf {
        PathBuf::from("assets/last_batch_summary.json")
    }

    pub fn load() -> Option<Self> {
        let raw = std::fs::read_to_string(Self::path()).ok()?;
        serde_json::from_str(&raw).ok()
    }

    pub fn try_save(&self) -> Result<(), String> {
        let json = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        crate::fs_atomic::write_atomic_with_backup(&Self::path(), json.as_bytes(), true)
            .map_err(|e| e.to_string())
    }

    pub fn save(&self) {
        if let Err(e) = self.try_save() {
            eprintln!("batch summary save error: {e}");
        }
    }
}

pub enum BatchEvent {
    Progress {
        game_idx: usize,
        total_games: usize,
        move_done: usize,
        move_total: usize,
        game_label: String,
    },
    GameReviewed {
        game: Box<GameRecord>,
        review: Box<GameReview>,
    },
    Finished(BatchSummary),
    Error(String),
}

pub struct BatchReviewRunner {
    pub rx: Receiver<BatchEvent>,
    cancel: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

impl BatchReviewRunner {
    #[allow(clippy::too_many_arguments)]
    pub fn start(
        games: Vec<GameRecord>,
        target_player: String,
        puzzle_limit: usize,
        choice: EngineChoice,
        uci_opts: UciStartOptions,
        limits: Limits,
        workers: usize,
        book: OpeningBook,
        cls_cfg: ClassificationConfig,
    ) -> Self {
        let (tx, rx) = mpsc::channel();
        let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let cancel_bg = cancel.clone();
        let tx_err = tx.clone();
        let spawned = std::thread::Builder::new()
            .name("batch-review".into())
            .spawn(move || {
                let total_games = games.len();
                let mut pairs: Vec<(GameRecord, GameReview)> = Vec::with_capacity(total_games);
                for (gi, g) in games.into_iter().enumerate() {
                    if cancel_bg.load(std::sync::atomic::Ordering::Relaxed) {
                        return;
                    }
                    let label = format!("{} vs {}", g.player(Color::White), g.player(Color::Black));
                    let mut tasks = Vec::with_capacity(g.len() + 1);
                    for i in 0..=g.len() {
                        tasks.push(ReviewTask {
                            index: i,
                            pos: g.positions[i].clone(),
                            history: g.history_before(i),
                        });
                    }
                    let total_pos = tasks.len();
                    let runner = ReviewRunner::start_with_options(
                        choice.clone(),
                        workers,
                        uci_opts.clone(),
                        tasks,
                        limits.clone(),
                        2,
                    );
                    let mut rev = GameReview::empty(g.len());
                    let mut done = 0usize;
                    loop {
                        if cancel_bg.load(std::sync::atomic::Ordering::Relaxed) {
                            runner.cancel();
                            return;
                        }
                        let ev = match runner.rx.recv_timeout(std::time::Duration::from_millis(80)) {
                            Ok(ev) => ev,
                            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => continue,
                            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
                        };
                        match ev {
                            ReviewEvent::Result { index, lines } => {
                                if index < rev.positions.len() {
                                    rev.positions[index] = Some(lines);
                                }
                                done += 1;
                                let _ = tx.send(BatchEvent::Progress {
                                    game_idx: gi + 1,
                                    total_games,
                                    move_done: done,
                                    move_total: total_pos,
                                    game_label: label.clone(),
                                });
                            }
                            ReviewEvent::Error(e) => {
                                let _ = tx.send(BatchEvent::Error(e));
                            }
                            ReviewEvent::Finished => break,
                        }
                    }
                    let _ = terminal_line(g.positions.first().unwrap_or(&shakmaty::Chess::default()));
                    rev.recompute_with_config(&g, &book, &cls_cfg);
                    let _ = tx.send(BatchEvent::GameReviewed {
                        game: Box::new(g.clone()),
                        review: Box::new(rev.clone()),
                    });
                    pairs.push((g, rev));
                }
                let summary = compute_batch_summary(&pairs, &target_player, puzzle_limit);
                summary.save();
                let _ = tx.send(BatchEvent::Finished(summary));
            });
        if let Err(e) = spawned {
            let _ = tx_err.send(BatchEvent::Error(format!("Failed to spawn batch review thread: {e}")));
        }
        BatchReviewRunner { rx, cancel }
    }

    pub fn cancel(&self) {
        self.cancel.store(true, std::sync::atomic::Ordering::Relaxed);
    }
}

pub fn classify_time_control(tc: &str) -> &'static str {
    let base: u32 = tc
        .split('+')
        .next()
        .and_then(|s| s.trim().parse().ok())
        .unwrap_or(0);
    let inc: u32 = tc
        .split('+')
        .nth(1)
        .and_then(|s| s.trim().parse().ok())
        .unwrap_or(0);
    if base == 0 {
        return "Unknown";
    }
    let est = base + inc * 40;
    if est < 180 {
        "Bullet"
    } else if est < 600 {
        "Blitz"
    } else if est < 1500 {
        "Rapid"
    } else {
        "Classical"
    }
}

fn hour_bucket(utc_time: &str) -> Option<usize> {
    let h: u32 = utc_time.trim().split(':').next()?.parse().ok()?;
    if h >= 6 && h < 12 {
        Some(0)
    } else if h >= 12 && h < 18 {
        Some(1)
    } else if h >= 18 {
        Some(2)
    } else {
        Some(3)
    }
}

fn classify_blindspot(pos_before: &shakmaty::Chess, best_move: &shakmaty::Move) -> &'static str {
    let role = best_move.role();
    let (from, to) = move_squares(best_move);
    let df = (u32::from(to.file()) as i32 - u32::from(from.file()) as i32).abs();
    let dr_signed = u32::from(to.rank()) as i32 - u32::from(from.rank()) as i32;
    let dr = dr_signed.abs();
    let forward = if pos_before.turn() == Color::White {
        dr_signed
    } else {
        -dr_signed
    };

    if matches!(best_move, shakmaty::Move::Castle { .. }) || role == Role::King {
        "King Safety / Castling"
    } else if matches!(role, Role::Queen | Role::Rook) && forward < 0 {
        "Backward Heavy-Piece Retreat"
    } else if role == Role::Bishop && df >= 4 && dr >= 4 {
        "Long Diagonal Bishop"
    } else if role == Role::Knight {
        "Knight Jump / Fork"
    } else if role == Role::Pawn {
        "Pawn Break / Push"
    } else {
        "Quiet Tactical Move"
    }
}

fn compute_legend_matches(dna: &PlaystyleDna) -> Vec<LegendMatch> {
    let legends: &[(&str, [f64; 6], &str)] = &[
        ("Mikhail Tal", [98.0, 48.0, 96.0, 42.0, 99.0, 35.0], "Relentless attacker & fearless sacrificer."),
        ("Anatoly Karpov", [42.0, 98.0, 66.0, 94.0, 28.0, 96.0], "Patient positional squeeze & prophylactic defense."),
        ("Bobby Fischer", [82.0, 88.0, 92.0, 80.0, 62.0, 74.0], "Direct, razor-sharp precision and fighting spirit."),
        ("Magnus Carlsen", [66.0, 96.0, 86.0, 92.0, 50.0, 94.0], "Universal master who grinds small advantages."),
        ("Garry Kasparov", [94.0, 84.0, 95.0, 72.0, 80.0, 60.0], "Dynamic initiative and deep tactical calculation."),
        ("Tigran Petrosian", [34.0, 90.0, 62.0, 99.0, 22.0, 95.0], "Iron defense and neutralization of counterplay."),
    ];
    let v = dna.as_array();
    let v_norm = v.iter().map(|x| x * x).sum::<f64>().sqrt().max(1e-6);
    let mut matches: Vec<LegendMatch> = legends
        .iter()
        .map(|(name, lv, note)| {
            let dot: f64 = v.iter().zip(lv.iter()).map(|(a, b)| a * b).sum();
            let l_norm = lv.iter().map(|x| x * x).sum::<f64>().sqrt().max(1e-6);
            let cos = (dot / (v_norm * l_norm)).clamp(0.0, 1.0);
            let dist = v
                .iter()
                .zip(lv.iter())
                .map(|(a, b)| (a - b).powi(2))
                .sum::<f64>()
                .sqrt()
                / (100.0 * 6.0_f64.sqrt());
            let sim = ((cos * 0.6 + (1.0 - dist) * 0.4) * 100.0).clamp(0.0, 99.9);
            LegendMatch {
                name: (*name).to_string(),
                similarity: sim,
                note: (*note).to_string(),
            }
        })
        .collect();
    matches.sort_by(|a, b| b.similarity.partial_cmp(&a.similarity).unwrap_or(std::cmp::Ordering::Equal));
    matches
}

fn sacrifice_highlight_score(sharpness: f64, accuracy: f64, reason: &str) -> f64 {
    let mate_bonus = if reason.to_lowercase().contains("forced mate") {
        15.0
    } else {
        0.0
    };
    sharpness + 30.0 + accuracy * 0.2 + mate_bonus
}

fn is_missed_mate_reason(reason: &str) -> bool {
    reason.to_lowercase().contains("missed forced mate")
}

pub fn compute_batch_summary(
    pairs: &[(GameRecord, GameReview)],
    target_player: &str,
    puzzle_limit: usize,
) -> BatchSummary {
    let target_clean = target_player.trim();
    let target_lower = target_clean.to_lowercase();
    let mut s = BatchSummary {
        player_name: if target_clean.is_empty() {
            "All Players".into()
        } else {
            target_clean.to_string()
        },
        games_count: pairs.len(),
        ..Default::default()
    };
    if pairs.is_empty() {
        return s;
    }

    let mut acc_sum = 0.0;
    let mut acpl_sum = 0.0;
    let mut est_sum = 0u64;
    let mut est_cnt = 0u64;
    let mut total_moves = 0usize;
    let mut captures = 0usize;
    let mut checks = 0usize;
    let mut pawn_pushes = 0usize;
    let mut total_win_moves = 0usize;
    let mut win_games_for_avg = 0usize;

    let mut opening_map: HashMap<String, (usize, usize, usize, usize, f64)> = HashMap::new();
    let mut tc_map: HashMap<String, (usize, usize, usize, usize, f64, f64)> = HashMap::new();
    let mut blind_map: HashMap<String, (usize, f64)> = HashMap::new();
    let mut hour_acc: [(usize, f64, usize, usize); 4] = [(0, 0.0, 0, 0); 4];
    let mut all_puzzles: Vec<ChessPuzzle> = Vec::new();
    let mut best_sac_score = -1.0_f64;
    let mut best_mv_score = -1.0_f64;

    for (gi, (game, rev)) in pairs.iter().enumerate() {
        let w = game.player(Color::White);
        let b = game.player(Color::Black);
        let is_white = !target_lower.is_empty() && w.trim().to_lowercase() == target_lower;
        let is_black = !target_lower.is_empty() && b.trim().to_lowercase() == target_lower;
        if !target_lower.is_empty() && !is_white && !is_black {
            continue;
        }
        let my_color = if is_black { Color::Black } else { Color::White };
        let opp_name = if my_color == Color::White { b.clone() } else { w.clone() };
        let side_stats = if my_color == Color::White { &rev.white } else { &rev.black };
        let res = game.result();
        let outcome = if res == "1/2-1/2" {
            Some(0)
        } else if (my_color == Color::White && res == "1-0") || (my_color == Color::Black && res == "0-1") {
            Some(1)
        } else if (my_color == Color::White && res == "0-1") || (my_color == Color::Black && res == "1-0") {
            Some(-1)
        } else {
            None
        };
        match outcome {
            Some(1) => s.wins += 1,
            Some(-1) => s.losses += 1,
            Some(0) => {
                s.draws += 1;
                s.courage.draws_total += 1;
            }
            _ => {}
        }
        acc_sum += side_stats.accuracy;
        acpl_sum += side_stats.acpl;
        if side_stats.est_rating > 0 {
            est_sum += side_stats.est_rating as u64;
            est_cnt += 1;
        }
        s.total_brilliant += side_stats.brilliant;
        s.total_great += side_stats.great;
        s.total_blunders += side_stats.blunder;
        s.total_mistakes += side_stats.mistake + side_stats.miss;

        let full_moves = (game.len() + 1) / 2;
        if outcome == Some(1) {
            total_win_moves += full_moves;
            win_games_for_avg += 1;
            if full_moves < 30 {
                s.kill_style.quick_kills += 1;
            } else if full_moves >= 40 {
                s.kill_style.slow_squeezes += 1;
            } else {
                s.kill_style.medium_wins += 1;
            }
        }

        let op_name = rev
            .opening_name
            .clone()
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| "Unknown Opening".into());
        let oe = opening_map.entry(op_name).or_insert((0, 0, 0, 0, 0.0));
        oe.0 += 1;
        match outcome {
            Some(1) => oe.1 += 1,
            Some(0) => oe.2 += 1,
            Some(-1) => oe.3 += 1,
            _ => {}
        }
        oe.4 += side_stats.accuracy;

        let tc_cat = classify_time_control(game.header("TimeControl").unwrap_or("")).to_string();
        let tce = tc_map.entry(tc_cat).or_insert((0, 0, 0, 0, 0.0, 0.0));
        tce.0 += 1;
        match outcome {
            Some(1) => tce.1 += 1,
            Some(0) => tce.2 += 1,
            Some(-1) => tce.3 += 1,
            _ => {}
        }
        tce.4 += side_stats.accuracy;
        tce.5 += side_stats.acpl;

        if let Some(hb) = game
            .header("UTCTime")
            .or_else(|| game.header("StartTime"))
            .and_then(hour_bucket)
        {
            hour_acc[hb].0 += 1;
            hour_acc[hb].1 += side_stats.accuracy;
            hour_acc[hb].2 += side_stats.blunder;
            hour_acc[hb].3 += game.len().max(1) / 2;
        }

        s.trend.push(TrendPoint {
            label: format!("G{}", gi + 1),
            accuracy: side_stats.accuracy,
            est_rating: side_stats.est_rating,
            acpl: side_stats.acpl,
        });

        let game_title = format!("{w} vs {b}");
        let pgn = game.to_pgn();
        for i in 0..game.len().min(rev.moves.len()) {
            if game.positions[i].turn() != my_color {
                continue;
            }
            total_moves += 1;
            let mv = &game.moves[i];
            if mv.capture().is_some() {
                captures += 1;
            }
            if game.positions[i + 1].is_check() {
                checks += 1;
            }
            if mv.role() == Role::Pawn {
                pawn_pushes += 1;
            }
            let Some(ev) = rev.moves[i].as_ref() else { continue };
            let move_no = i / 2 + 1;
            let san = game.sans.get(i).cloned().unwrap_or_default();

            if ev.class == MoveClass::Brilliant {
                s.courage.sacrifices_played += 1;
                s.courage.brilliant_sacs += 1;
                let sc = sacrifice_highlight_score(ev.sharpness, ev.accuracy, &ev.reason);
                let moment = HighlightMoment {
                    label: "Brilliant".into(),
                    game_title: game_title.clone(),
                    opponent: opp_name.clone(),
                    move_no,
                    san: san.clone(),
                    best_san: ev.best_san.clone(),
                    reason: ev.reason.clone(),
                    pgn: pgn.clone(),
                    ply: i + 1,
                    sharpness: ev.sharpness,
                    win_loss: ev.win_loss,
                };
                s.brilliants.push(moment.clone());
                if sc > best_sac_score {
                    best_sac_score = sc;
                    s.best_sacrifice = Some(HighlightMoment {
                        label: "Best Sacrifice".into(),
                        ..moment
                    });
                }
            }
            if matches!(ev.class, MoveClass::Brilliant | MoveClass::Great | MoveClass::Best) {
                let sc = ev.sharpness
                    + if ev.class == MoveClass::Brilliant {
                        25.0
                    } else if ev.class == MoveClass::Great {
                        15.0
                    } else {
                        0.0
                    };
                if sc > best_mv_score {
                    best_mv_score = sc;
                    s.best_move = Some(HighlightMoment {
                        label: "Best Move".into(),
                        game_title: game_title.clone(),
                        opponent: opp_name.clone(),
                        move_no,
                        san: san.clone(),
                        best_san: ev.best_san.clone(),
                        reason: ev.reason.clone(),
                        pgn: pgn.clone(),
                        ply: i + 1,
                        sharpness: ev.sharpness,
                        win_loss: ev.win_loss,
                    });
                }
            }
            if !matches!(ev.class, MoveClass::Book | MoveClass::Forced)
                && (ev.sharpness >= 14.0 || ev.class == MoveClass::Great)
            {
                s.only_move_total += 1;
                if matches!(ev.class, MoveClass::Brilliant | MoveClass::Great | MoveClass::Best) {
                    s.only_move_found += 1;
                }
            }
            let is_missed_mate = is_missed_mate_reason(&ev.reason);
            if ev.class == MoveClass::Miss && !is_missed_mate {
                s.missed_wins += 1;
                s.courage.missed_chances += 1;
            }
            if is_missed_mate {
                s.missed_mates += 1;
                s.courage.missed_chances += 1;
                if s.missed_examples.len() < 12 {
                    s.missed_examples.push(HighlightMoment {
                        label: "Missed Mate".into(),
                        game_title: game_title.clone(),
                        opponent: opp_name.clone(),
                        move_no,
                        san: san.clone(),
                        best_san: ev.best_san.clone(),
                        reason: ev.reason.clone(),
                        pgn: pgn.clone(),
                        ply: i + 1,
                        sharpness: ev.sharpness,
                        win_loss: ev.win_loss,
                    });
                }
            }
            if ev.class.is_bad() {
                if let Some(bm) = ev.best_move.as_ref() {
                    let cat = classify_blindspot(&game.positions[i], bm).to_string();
                    let be = blind_map.entry(cat).or_insert((0, 0.0));
                    be.0 += 1;
                    be.1 += ev.win_loss;
                }
                if ev.time_spent.map(|t| t < 2.0).unwrap_or(false) && ev.win_loss >= 8.0 {
                    s.premature.count += 1;
                    if s.premature.examples.len() < 12 {
                        s.premature.examples.push(HighlightMoment {
                            label: "Premature (<2s)".into(),
                            game_title: game_title.clone(),
                            opponent: opp_name.clone(),
                            move_no,
                            san,
                            best_san: ev.best_san.clone(),
                            reason: ev.reason.clone(),
                            pgn: pgn.clone(),
                            ply: i + 1,
                            sharpness: ev.sharpness,
                            win_loss: ev.win_loss,
                        });
                    }
                }
            }
        }

        let target_opt = (!target_clean.is_empty()).then_some(target_clean);
        all_puzzles.extend(extract_puzzles_from_review(game, rev, target_opt, 6));
    }

    let n = pairs.len() as f64;
    s.avg_accuracy = acc_sum / n;
    s.avg_acpl = acpl_sum / n;
    s.avg_est_rating = if est_cnt > 0 { (est_sum / est_cnt) as u32 } else { 0 };
    if win_games_for_avg > 0 {
        s.kill_style.avg_win_moves = total_win_moves as f64 / win_games_for_avg as f64;
    }

    all_puzzles.sort_by(|a, b| {
        let pa = if a.category == PuzzleCategory::MissedMate { 2 } else if a.category == PuzzleCategory::OnlyMove { 1 } else { 0 };
        let pb = if b.category == PuzzleCategory::MissedMate { 2 } else if b.category == PuzzleCategory::OnlyMove { 1 } else { 0 };
        pb.cmp(&pa).then_with(|| b.rating_est.cmp(&a.rating_est))
    });
    all_puzzles.truncate(puzzle_limit.max(1));
    s.generated_puzzles = all_puzzles;

    s.openings = opening_map
        .into_iter()
        .map(|(opening, (games, wins, draws, losses, acc))| OpeningStat {
            opening,
            games,
            wins,
            draws,
            losses,
            avg_accuracy: acc / games.max(1) as f64,
        })
        .collect();
    s.openings.sort_by(|a, b| b.games.cmp(&a.games));

    s.time_controls = tc_map
        .into_iter()
        .map(|(category, (games, wins, draws, losses, acc, acpl))| TimeControlStat {
            category,
            games,
            wins,
            draws,
            losses,
            avg_accuracy: acc / games.max(1) as f64,
            avg_acpl: acpl / games.max(1) as f64,
        })
        .collect();
    s.time_controls.sort_by(|a, b| b.games.cmp(&a.games));

    s.blindspots = blind_map
        .into_iter()
        .map(|(category, (count, loss))| BlindspotStat {
            category,
            count,
            avg_loss: loss / count.max(1) as f64,
        })
        .collect();
    s.blindspots.sort_by(|a, b| b.count.cmp(&a.count));

    let bucket_labels = ["Morning (06-12)", "Afternoon (12-18)", "Evening (18-24)", "Night (00-06)"];
    s.peak_hours = hour_acc
        .iter()
        .enumerate()
        .map(|(i, &(g, acc, bl, mv))| PeakHourBucket {
            label: bucket_labels[i].into(),
            games: g,
            avg_accuracy: if g > 0 { acc / g as f64 } else { 0.0 },
            blunder_rate: if mv > 0 { bl as f64 * 100.0 / mv as f64 } else { 0.0 },
        })
        .collect();

    let tm = total_moves.max(1) as f64;
    let cap_rate = captures as f64 / tm;
    let chk_rate = checks as f64 / tm;
    let pawn_rate = pawn_pushes as f64 / tm;
    let sac_rate = s.total_brilliant as f64 / n;
    let bl_rate = s.total_blunders as f64 / n;

    s.dna = PlaystyleDna {
        aggressive: ((cap_rate * 120.0) + (chk_rate * 320.0) + sac_rate * 25.0).clamp(15.0, 99.0),
        positional: (s.avg_accuracy * 0.85 + (1.0 - cap_rate) * 20.0).clamp(15.0, 99.0),
        tactical: (s.avg_accuracy * 0.55 + sac_rate * 22.0 + (s.only_move_found as f64 / s.only_move_total.max(1) as f64) * 35.0).clamp(15.0, 99.0),
        defensive: (100.0 - bl_rate * 18.0 - (s.avg_acpl * 0.25)).clamp(15.0, 99.0),
        risk_taker: (35.0 + sac_rate * 30.0 + bl_rate * 10.0 + chk_rate * 140.0).clamp(15.0, 99.0),
        patient: (30.0 + pawn_rate * 85.0 + (s.kill_style.slow_squeezes as f64 / n) * 40.0 + (100.0 - chk_rate * 280.0) * 0.25).clamp(15.0, 99.0),
    };
    s.courage.courage_score = (50.0 + s.courage.sacrifices_played as f64 * 12.0 - s.courage.missed_chances as f64 * 3.0).clamp(0.0, 100.0);
    s.legend_matches = compute_legend_matches(&s.dna);
    s
}

/// Instant rich summary built from already-saved `review_history.json` entries.
pub fn summarize_from_history(history: &ReviewHistory, target_player: &str, _book: &OpeningBook) -> BatchSummary {
    let target_clean = target_player.trim();
    let target_lower = target_clean.to_lowercase();
    let filtered: Vec<_> = history
        .entries
        .iter()
        .filter(|e| {
            target_lower.is_empty()
                || e.white.trim().to_lowercase() == target_lower
                || e.black.trim().to_lowercase() == target_lower
        })
        .collect();

    let mut s = BatchSummary {
        player_name: if target_clean.is_empty() {
            "All Reviewed Games".into()
        } else {
            target_clean.to_string()
        },
        games_count: filtered.len(),
        ..Default::default()
    };
    if filtered.is_empty() {
        return s;
    }

    let mut acc_sum = 0.0;
    let mut acpl_sum = 0.0;
    let mut est_sum = 0u64;
    let mut est_cnt = 0u64;
    let mut total_win_moves = 0usize;
    let mut win_cnt = 0usize;
    let mut opening_map: HashMap<String, (usize, usize, usize, usize, f64)> = HashMap::new();
    let mut tc_map: HashMap<String, (usize, usize, usize, usize, f64, f64)> = HashMap::new();
    let mut hour_acc: [(usize, f64, usize, usize); 4] = [(0, 0.0, 0, 0); 4];
    let mut best_sac_score = -1.0_f64;
    let mut best_mv_score = -1.0_f64;
    let mut blind_map: HashMap<String, (usize, f64)> = HashMap::new();

    for (idx, e) in filtered.iter().rev().enumerate() {
        let is_black = !target_lower.is_empty() && e.black.trim().to_lowercase() == target_lower;
        let my_color = if is_black { Color::Black } else { Color::White };
        let opp_name = if is_black { e.white.clone() } else { e.black.clone() };
        let st = if is_black { &e.black_stats } else { &e.white_stats };
        let outcome = if e.result == "1/2-1/2" {
            0
        } else if (!is_black && e.result == "1-0") || (is_black && e.result == "0-1") {
            1
        } else if (!is_black && e.result == "0-1") || (is_black && e.result == "1-0") {
            -1
        } else {
            0
        };
        match outcome {
            1 => s.wins += 1,
            -1 => s.losses += 1,
            _ => {
                s.draws += 1;
                s.courage.draws_total += 1;
            }
        }
        acc_sum += st.accuracy;
        acpl_sum += st.acpl;
        if st.est_rating > 0 {
            est_sum += st.est_rating as u64;
            est_cnt += 1;
        }
        s.total_brilliant += st.brilliant;
        s.total_great += st.great;
        s.total_blunders += st.blunder;
        s.total_mistakes += st.mistake + st.miss;
        s.courage.sacrifices_played += st.brilliant;
        s.courage.brilliant_sacs += st.brilliant;
        if e.moves.is_empty() {
            s.missed_wins += st.miss;
            s.courage.missed_chances += st.miss;
        }

        let full_moves = (e.moves.len() + 1) / 2;
        if outcome == 1 {
            total_win_moves += full_moves;
            win_cnt += 1;
            if full_moves < 30 {
                s.kill_style.quick_kills += 1;
            } else if full_moves >= 40 {
                s.kill_style.slow_squeezes += 1;
            } else {
                s.kill_style.medium_wins += 1;
            }
        }

        let op_name = if e.opening.trim().is_empty() {
            "Unknown Opening".into()
        } else {
            e.opening.clone()
        };
        let oe = opening_map.entry(op_name).or_insert((0, 0, 0, 0, 0.0));
        oe.0 += 1;
        match outcome {
            1 => oe.1 += 1,
            0 => oe.2 += 1,
            _ => oe.3 += 1,
        }
        oe.4 += st.accuracy;

        let tc_raw = if !e.time_control.is_empty() {
            e.time_control.clone()
        } else {
            parse_pgn(&e.pgn)
                .first()
                .and_then(|g| g.header("TimeControl").map(|x| x.to_string()))
                .unwrap_or_default()
        };
        let tc_cat = classify_time_control(&tc_raw).to_string();
        let tce = tc_map.entry(tc_cat).or_insert((0, 0, 0, 0, 0.0, 0.0));
        tce.0 += 1;
        match outcome {
            1 => tce.1 += 1,
            0 => tce.2 += 1,
            _ => tce.3 += 1,
        }
        tce.4 += st.accuracy;
        tce.5 += st.acpl;

        let utc = if !e.utc_time.is_empty() {
            e.utc_time.clone()
        } else {
            parse_pgn(&e.pgn)
                .first()
                .and_then(|g| {
                    g.header("UTCTime")
                        .or_else(|| g.header("StartTime"))
                        .map(|x| x.to_string())
                })
                .unwrap_or_default()
        };
        if let Some(hb) = hour_bucket(&utc) {
            hour_acc[hb].0 += 1;
            hour_acc[hb].1 += st.accuracy;
            hour_acc[hb].2 += st.blunder;
            hour_acc[hb].3 += e.moves.len().max(1) / 2;
        }

        s.trend.push(TrendPoint {
            label: format!("G{}", idx + 1),
            accuracy: st.accuracy,
            est_rating: st.est_rating,
            acpl: st.acpl,
        });

        let game_opt = parse_pgn(&e.pgn)
            .first()
            .and_then(|pg| GameRecord::from_pgn(pg, GameSource::Pgn).ok());
        let game_title = format!("{} vs {}", e.white, e.black);

        for (mi, mv) in e.moves.iter().enumerate() {
            let white_moved = game_opt
                .as_ref()
                .and_then(|g| g.positions.get(mi))
                .map(|p| p.turn() == Color::White)
                .unwrap_or(mi % 2 == 0);
            if (my_color == Color::White) != white_moved {
                continue;
            }
            let move_no = mi / 2 + 1;
            let cls = MoveClass::from_label(&mv.class_label);
            if cls == MoveClass::Brilliant {
                let sc = sacrifice_highlight_score(mv.sharpness, mv.accuracy, &mv.reason);
                let moment = HighlightMoment {
                    label: "Brilliant".into(),
                    game_title: game_title.clone(),
                    opponent: opp_name.clone(),
                    move_no,
                    san: mv.san.clone(),
                    best_san: mv.best_san.clone(),
                    reason: mv.reason.clone(),
                    pgn: e.pgn.clone(),
                    ply: mi + 1,
                    sharpness: mv.sharpness,
                    win_loss: mv.win_loss,
                };
                s.brilliants.push(moment.clone());
                if sc > best_sac_score {
                    best_sac_score = sc;
                    s.best_sacrifice = Some(HighlightMoment {
                        label: "Best Sacrifice".into(),
                        ..moment
                    });
                }
            }
            if matches!(cls, MoveClass::Brilliant | MoveClass::Great | MoveClass::Best) {
                let sc = mv.sharpness
                    + if cls == MoveClass::Brilliant {
                        25.0
                    } else if cls == MoveClass::Great {
                        15.0
                    } else {
                        0.0
                    };
                if sc > best_mv_score {
                    best_mv_score = sc;
                    s.best_move = Some(HighlightMoment {
                        label: "Best Move".into(),
                        game_title: game_title.clone(),
                        opponent: opp_name.clone(),
                        move_no,
                        san: mv.san.clone(),
                        best_san: mv.best_san.clone(),
                        reason: mv.reason.clone(),
                        pgn: e.pgn.clone(),
                        ply: mi + 1,
                        sharpness: mv.sharpness,
                        win_loss: mv.win_loss,
                    });
                }
            }
            if !matches!(cls, MoveClass::Book | MoveClass::Forced) && (mv.sharpness >= 14.0 || cls == MoveClass::Great) {
                s.only_move_total += 1;
                if matches!(cls, MoveClass::Brilliant | MoveClass::Great | MoveClass::Best) {
                    s.only_move_found += 1;
                }
            }
            let is_missed_mate = is_missed_mate_reason(&mv.reason);
            if cls == MoveClass::Miss && !is_missed_mate {
                s.missed_wins += 1;
                s.courage.missed_chances += 1;
            }
            if is_missed_mate {
                s.missed_mates += 1;
                s.courage.missed_chances += 1;
                if s.missed_examples.len() < 12 {
                    s.missed_examples.push(HighlightMoment {
                        label: "Missed Mate".into(),
                        game_title: game_title.clone(),
                        opponent: opp_name.clone(),
                        move_no,
                        san: mv.san.clone(),
                        best_san: mv.best_san.clone(),
                        reason: mv.reason.clone(),
                        pgn: e.pgn.clone(),
                        ply: mi + 1,
                        sharpness: mv.sharpness,
                        win_loss: mv.win_loss,
                    });
                }
            }
            if cls.is_bad() {
                if mv.time_spent.map(|t| t < 2.0).unwrap_or(false) && mv.win_loss >= 8.0 {
                    s.premature.count += 1;
                    if s.premature.examples.len() < 12 {
                        s.premature.examples.push(HighlightMoment {
                            label: "Premature (<2s)".into(),
                            game_title: game_title.clone(),
                            opponent: opp_name.clone(),
                            move_no,
                            san: mv.san.clone(),
                            best_san: mv.best_san.clone(),
                            reason: mv.reason.clone(),
                            pgn: e.pgn.clone(),
                            ply: mi + 1,
                            sharpness: mv.sharpness,
                            win_loss: mv.win_loss,
                        });
                    }
                }
                if let Some(g) = &game_opt {
                    if mi < g.positions.len() && !mv.best_san.is_empty() {
                        if let Ok(san) = shakmaty::san::San::from_ascii(mv.best_san.as_bytes()) {
                            if let Ok(bm) = san.to_move(&g.positions[mi]) {
                                let cat = classify_blindspot(&g.positions[mi], &bm).to_string();
                                let be = blind_map.entry(cat).or_insert((0, 0.0));
                                be.0 += 1;
                                be.1 += mv.win_loss;
                            }
                        }
                    }
                }
            }
        }
    }

    let n = filtered.len().max(1) as f64;
    if !filtered.is_empty() {
        s.avg_accuracy = acc_sum / n;
        s.avg_acpl = acpl_sum / n;
    } else {
        s.avg_accuracy = 0.0;
        s.avg_acpl = 0.0;
    }
    s.avg_est_rating = if est_cnt > 0 { (est_sum / est_cnt) as u32 } else { 0 };
    if win_cnt > 0 {
        s.kill_style.avg_win_moves = total_win_moves as f64 / win_cnt as f64;
    }

    s.openings = opening_map
        .into_iter()
        .map(|(opening, (games, wins, draws, losses, acc))| OpeningStat {
            opening,
            games,
            wins,
            draws,
            losses,
            avg_accuracy: acc / games.max(1) as f64,
        })
        .collect();
    s.openings.sort_by(|a, b| b.games.cmp(&a.games));

    s.time_controls = tc_map
        .into_iter()
        .map(|(category, (games, wins, draws, losses, acc, acpl))| TimeControlStat {
            category,
            games,
            wins,
            draws,
            losses,
            avg_accuracy: acc / games.max(1) as f64,
            avg_acpl: acpl / games.max(1) as f64,
        })
        .collect();
    s.time_controls.sort_by(|a, b| b.games.cmp(&a.games));

    s.blindspots = blind_map
        .into_iter()
        .map(|(category, (count, loss))| BlindspotStat {
            category,
            count,
            avg_loss: loss / count.max(1) as f64,
        })
        .collect();
    s.blindspots.sort_by(|a, b| b.count.cmp(&a.count));

    let bucket_labels = ["Morning (06-12)", "Afternoon (12-18)", "Evening (18-24)", "Night (00-06)"];
    s.peak_hours = hour_acc
        .iter()
        .enumerate()
        .map(|(i, &(g, acc, bl, mv))| PeakHourBucket {
            label: bucket_labels[i].into(),
            games: g,
            avg_accuracy: if g > 0 { acc / g as f64 } else { 0.0 },
            blunder_rate: if mv > 0 { bl as f64 * 100.0 / mv as f64 } else { 0.0 },
        })
        .collect();

    let sac_rate = s.total_brilliant as f64 / n;
    let bl_rate = s.total_blunders as f64 / n;
    s.dna = PlaystyleDna {
        aggressive: (52.0 + sac_rate * 26.0 + (s.kill_style.quick_kills as f64 / n) * 35.0).clamp(15.0, 99.0),
        positional: (s.avg_accuracy * 0.88).clamp(15.0, 99.0),
        tactical: (s.avg_accuracy * 0.65 + sac_rate * 24.0 + (s.total_great as f64 / n) * 8.0).clamp(15.0, 99.0),
        defensive: (100.0 - bl_rate * 16.0 - s.avg_acpl * 0.22).clamp(15.0, 99.0),
        risk_taker: (42.0 + sac_rate * 28.0 + bl_rate * 9.0).clamp(15.0, 99.0),
        patient: (45.0 + (s.kill_style.slow_squeezes as f64 / n) * 38.0 + (s.draws as f64 / n) * 20.0).clamp(15.0, 99.0),
    };
    s.courage.courage_score = (50.0 + s.courage.sacrifices_played as f64 * 12.0 - s.courage.missed_chances as f64 * 3.0).clamp(0.0, 100.0);
    s.legend_matches = compute_legend_matches(&s.dna);
    s
}

/// Analyze an opponent's recent games into a compact scouting report.
pub fn compute_opponent_scout(opponent: &str, games: &[GameRecord], book: &OpeningBook) -> OpponentScoutReport {
    let target = opponent.trim().to_lowercase();
    let mut rep = OpponentScoutReport {
        opponent: opponent.trim().to_string(),
        games: games.len(),
        ..Default::default()
    };
    let mut w_map: HashMap<String, (usize, usize, usize, usize)> = HashMap::new();
    let mut b_map: HashMap<String, (usize, usize, usize, usize)> = HashMap::new();

    for g in games {
        let is_black = g.player(Color::Black).trim().to_lowercase() == target;
        let res = g.result();
        let outcome = if res == "1/2-1/2" {
            0
        } else if (!is_black && res == "1-0") || (is_black && res == "0-1") {
            1
        } else if (!is_black && res == "0-1") || (is_black && res == "1-0") {
            -1
        } else {
            0
        };
        match outcome {
            1 => rep.wins += 1,
            -1 => rep.losses += 1,
            _ => rep.draws += 1,
        }
        let (op, _) = book.detect_game(&g.hashes);
        let op_name = op
            .map(|o| o.name)
            .or_else(|| g.header("ECO").map(|e| format!("ECO {e}")))
            .unwrap_or_else(|| "Unknown".into());
        let map = if is_black { &mut b_map } else { &mut w_map };
        let entry = map.entry(op_name).or_insert((0, 0, 0, 0));
        entry.0 += 1;
        match outcome {
            1 => entry.1 += 1,
            0 => entry.2 += 1,
            _ => entry.3 += 1,
        }
        if g.len() < 30 && outcome == -1 {
            rep.opening_errors += 1;
        } else if g.len() < 70 && outcome == -1 {
            rep.middlegame_errors += 1;
        } else if outcome == -1 {
            rep.endgame_errors += 1;
        }
    }

    let to_stats = |m: HashMap<String, (usize, usize, usize, usize)>| {
        let mut v: Vec<OpeningStat> = m
            .into_iter()
            .map(|(opening, (games, wins, draws, losses))| OpeningStat {
                opening,
                games,
                wins,
                draws,
                losses,
                avg_accuracy: 0.0,
            })
            .collect();
        v.sort_by(|a, b| b.games.cmp(&a.games));
        v
    };
    rep.white_openings = to_stats(w_map);
    rep.black_openings = to_stats(b_map);

    if let Some(top_w) = rep.white_openings.first() {
        rep.recommendations.push(format!(
            "As Black, prepare against {} ({} games, {}W-{}L).",
            top_w.opening, top_w.games, top_w.wins, top_w.losses
        ));
    }
    if let Some(top_b) = rep.black_openings.first() {
        rep.recommendations.push(format!(
            "As White, expect {} ({} games, {}W-{}L).",
            top_b.opening, top_b.games, top_b.wins, top_b.losses
        ));
    }
    if rep.opening_errors > rep.middlegame_errors && rep.opening_errors > rep.endgame_errors {
        rep.recommendations.push("Opponent often collapses early (<15 moves). Play sharp opening lines.".into());
    } else if rep.endgame_errors >= rep.middlegame_errors && rep.endgame_errors > 0 {
        rep.recommendations.push("Opponent struggles in long endgames. Aim for solid simplification.".into());
    } else if rep.middlegame_errors > 0 {
        rep.recommendations.push("Opponent tends to slip in complex middlegames. Keep tension high.".into());
    }
    rep
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::history::{ReviewedGameEntry, SavedMoveEval, SavedSideStats};

    #[test]
    fn summarize_history_computes_dna_legends_and_openings() {
        let mut h = ReviewHistory::default();
        h.entries.push(ReviewedGameEntry {
            id: 1,
            date: "2026.01.01".into(),
            white: "Alice".into(),
            black: "Bob".into(),
            result: "1-0".into(),
            engine: "Stockfish".into(),
            opening: "Italian Game".into(),
            white_stats: SavedSideStats {
                accuracy: 88.5,
                acpl: 24.0,
                est_rating: 1950,
                brilliant: 1,
                great: 2,
                ..Default::default()
            },
            black_stats: SavedSideStats::default(),
            pgn: "[Event \"Test\"]\n[TimeControl \"180+0\"]\n[UTCTime \"19:30:00\"]\n\n1. e4 e5 2. Nf3 Nc6 3. Bc4 Bc5 1-0\n".into(),
            moves: vec![SavedMoveEval {
                san: "e4".into(),
                class_label: "Sacrifice".into(),
                accuracy: 100.0,
                win_loss: 0.0,
                best_san: "e4".into(),
                reason: "Test sac".into(),
                sharpness: 18.0,
                time_spent: None,
            }],
            time_control: "180+0".into(),
            utc_time: "19:30:00".into(),
            depth: 14,
        });
        let s = summarize_from_history(&h, "Alice", &OpeningBook::default());
        assert_eq!(s.games_count, 1);
        assert_eq!(s.wins, 1);
        assert_eq!(s.openings[0].opening, "Italian Game");
        assert!(!s.legend_matches.is_empty());
        assert!(s.dna.aggressive > 0.0 && s.dna.positional > 0.0);
        assert!(s.best_sacrifice.is_some());
    }

    #[test]
    fn live_and_history_summaries_match_on_highlights_missed_mates_courage_and_only_moves() {
        use crate::engine::{PvLine, Score};
        use crate::review::MoveEval;

        let pgn = "[Event \"Parity\"]\n[White \"Alice\"]\n[Black \"Bob\"]\n[Result \"1-0\"]\n\n1. e4 e5 2. Nf3 Nc6 3. Bc4 Bc5 4. d3 Nf6 5. O-O O-O 1-0";
        let parsed = parse_pgn(pgn);
        let game = GameRecord::from_pgn(&parsed[0], GameSource::Pgn).unwrap();
        let mut rev = GameReview::empty(game.len());

        // Synthetic reviewed moves covering:
        // ply 0 (White): Book move with high sharpness (must NOT be counted as missed only-move!)
        // ply 2 (White): Brilliant mating sacrifice
        // ply 4 (White): Great only-move at sharpness 14.5
        // ply 6 (White): Missed forced mate classified as Miss (must count as missed_mates=1, missed_wins=0, courage.missed_chances=1)
        // ply 8 (White): Missed forced mate classified as Blunder (must count as missed_mates+=1, courage.missed_chances+=1)
        for i in 0..=game.len() {
            rev.positions[i] = Some(vec![PvLine {
                score: Score::Cp(20),
                depth: 12,
                pv: game.moves.get(i).cloned().into_iter().collect(),
            }]);
        }
        let mk = |class: MoveClass, sharpness: f64, win_loss: f64, reason: &str, san: &str| {
            Some(MoveEval {
                class,
                accuracy: if class.is_bad() { 40.0 } else { 100.0 },
                win_loss,
                ep_before: 0.5,
                ep_after: (0.5 - win_loss / 100.0).clamp(0.0, 1.0),
                ep_loss: (win_loss / 100.0).clamp(0.0, 1.0),
                sharpness,
                best_move: None,
                best_san: san.into(),
                reason: reason.into(),
                time_spent: None,
                under_time_pressure: false,
            })
        };
        rev.moves[0] = mk(MoveClass::Book, 18.0, 0.0, "Standard opening book theory", "e4");
        rev.moves[2] = mk(MoveClass::Brilliant, 12.0, 0.0, "Queen sacrifice leading to forced mate", "Nf3");
        rev.moves[4] = mk(MoveClass::Great, 14.5, 0.0, "Only move to keep control (alternatives drop 15%)", "Bc4");
        rev.moves[6] = mk(MoveClass::Miss, 20.0, 35.0, "Missed forced mate with Qh7#", "Qh7#");
        rev.moves[8] = mk(MoveClass::Blunder, 25.0, 70.0, "Blunder: missed forced mate with Rg8#", "Rg8#");
        rev.white.brilliant = 1;
        rev.white.great = 1;
        rev.white.book = 1;
        rev.white.miss = 1;
        rev.white.blunder = 1;
        rev.white.accuracy = 75.0;

        let live = compute_batch_summary(&[(game.clone(), rev.clone())], "Alice", 5);

        let mut hist = ReviewHistory::default();
        // Build history entry matching ReviewHistory::record without touching disk.
        let saved_moves: Vec<SavedMoveEval> = game
            .sans
            .iter()
            .enumerate()
            .map(|(i, san)| {
                if let Some(ev) = rev.moves[i].as_ref() {
                    SavedMoveEval {
                        san: san.clone(),
                        class_label: ev.class.label().to_string(),
                        accuracy: ev.accuracy,
                        win_loss: ev.win_loss,
                        best_san: ev.best_san.clone(),
                        reason: ev.reason.clone(),
                        sharpness: ev.sharpness,
                        time_spent: ev.time_spent,
                    }
                } else {
                    SavedMoveEval {
                        san: san.clone(),
                        class_label: "Top Move".into(),
                        accuracy: 100.0,
                        win_loss: 0.0,
                        best_san: san.clone(),
                        reason: "Engine's top choice".into(),
                        sharpness: 0.0,
                        time_spent: None,
                    }
                }
            })
            .collect();
        hist.entries.push(ReviewedGameEntry {
            id: 42,
            date: "2026.12.25".into(),
            white: "Alice".into(),
            black: "Bob".into(),
            result: "1-0".into(),
            engine: "Stockfish".into(),
            opening: "Italian Game".into(),
            white_stats: SavedSideStats {
                accuracy: rev.white.accuracy,
                brilliant: rev.white.brilliant,
                great: rev.white.great,
                book: rev.white.book,
                miss: rev.white.miss,
                blunder: rev.white.blunder,
                ..Default::default()
            },
            black_stats: SavedSideStats::default(),
            pgn: game.to_pgn(),
            moves: saved_moves,
            time_control: "300+0".into(),
            utc_time: "12:00:00".into(),
            depth: 14,
        });
        let from_hist = summarize_from_history(&hist, "Alice", &OpeningBook::default());

        for (tag, s) in [("live", &live), ("history", &from_hist)] {
            assert_eq!(s.best_sacrifice.as_ref().map(|m| m.san.as_str()), Some("Nf3"), "{tag}");
            assert_eq!(s.missed_mates, 2, "{tag}: both Miss and Blunder missed-mates must count");
            assert_eq!(s.missed_wins, 0, "{tag}: missed forced mate should not double-count as missed_wins");
            assert_eq!(s.missed_examples.len(), 2, "{tag}");
            assert_eq!(s.courage.sacrifices_played, 1, "{tag}");
            assert_eq!(s.courage.brilliant_sacs, 1, "{tag}");
            assert_eq!(s.courage.missed_chances, 2, "{tag}");
            // Sharp Book move (ply 0) excluded; ply 4 (Great, 14.5) found; ply 6 (20.0) & ply 8 (25.0) missed -> 1/3
            assert_eq!(s.only_move_total, 3, "{tag}: sharp book move excluded, 14.5 Great included");
            assert_eq!(s.only_move_found, 1, "{tag}");
        }
    }
}
