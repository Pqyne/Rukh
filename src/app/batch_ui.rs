//! Batch Review Summary & Creative Behavioral Analytics screen:
//! Features #11 (Batch Summary + Best Sacrifice + Extracted Puzzles),
//! #15 (Opening Stats), #17 (Missed Wins/Mates), #18 (Est. Rating Trend),
//! #19 (Time Control Breakdown), #20 (Dashboard), #28 (Only-Move Stats),
//! Creative #2 (Playstyle DNA Radar), #3 (Legend Comparison), #4 (Courage),
//! #5 (Blindspot Profiler), #6 (Peak Mental Hour), #7 (Premature Move Radar),
//! #9 (Opponent Scout), #10 (Quick-Kill vs Slow-Squeeze).

use super::training_ui::{PuzzleFilter, TrainingTab};
use super::{RukhApp, Screen};
use eframe::egui::{self, Color32, CornerRadius, Pos2, RichText, ScrollArea, Stroke, Vec2};
use rukh::batch::{
    compute_opponent_scout, summarize_from_history, BatchEvent, BatchReviewRunner,
    OpponentScoutReport,
};
use rukh::game::{GameRecord, GameSource};
use rukh::import::{chesscom, lichess};
use rukh::pgn::parse_pgn;
use rukh::i18n::{shape_if_ar, tr};
use rukh::theme::{
    page_frame, ACCENT, PANEL_BG, PANEL_BG_DARK, RADIUS_LG, RADIUS_MD, RADIUS_SM, SPACE_2XL,
    SPACE_LG, SPACE_MD, SPACE_SM, SPACE_XS, TEXT_DIM,
};
use std::f32::consts::PI;
use std::sync::mpsc::{self, Receiver};

#[derive(Clone, Copy, PartialEq, Eq)]
#[allow(dead_code)]
pub enum BatchTab {
    Overview,
    Playstyle,
    Openings,
    Scout,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum BatchSource {
    History,
    Lichess,
    ChessCom,
    Pgn,
}

pub struct BatchUiState {
    pub tab: BatchTab,
    pub source: BatchSource,
    pub player_name: String,
    pub max_games: usize,
    pub puzzle_limit: usize,
    pub pgn_text: String,
    pub runner: Option<BatchReviewRunner>,
    pub fetch_rx: Option<Receiver<Result<Vec<rukh::import::ImportedSummary>, String>>>,
    pub progress_text: String,
    pub progress_frac: f32,
    pub scout_user: String,
    pub scout_is_lichess: bool,
    pub scout_rx: Option<Receiver<Result<OpponentScoutReport, String>>>,
    pub scout_report: Option<OpponentScoutReport>,
    pub scout_err: Option<String>,
    pub engine_label: String,
    pub depth: u32,
}

impl Default for BatchUiState {
    fn default() -> Self {
        BatchUiState {
            tab: BatchTab::Overview,
            source: BatchSource::History,
            player_name: String::new(),
            max_games: 10,
            puzzle_limit: 12,
            pgn_text: String::new(),
            runner: None,
            fetch_rx: None,
            progress_text: String::new(),
            progress_frac: 0.0,
            scout_user: String::new(),
            scout_is_lichess: false,
            scout_rx: None,
            scout_report: None,
            scout_err: None,
            engine_label: String::new(),
            depth: 0,
        }
    }
}

impl RukhApp {
    pub(super) fn poll_batch(&mut self, ctx: &egui::Context) {
        if let Some(rx) = &self.batch_ui.fetch_rx {
            match rx.try_recv() {
                Ok(res) => {
                    self.batch_ui.fetch_rx = None;
                    match res {
                        Ok(list) => {
                            let games: Vec<GameRecord> = list.into_iter().map(|i| i.game).collect();
                            if !games.is_empty() {
                                self.launch_batch_runner(games);
                            } else {
                                self.batch_ui.progress_text = "No games returned.".into();
                            }
                        }
                        Err(e) => {
                            self.batch_ui.progress_text = format!("Fetch error: {e}");
                        }
                    }
                    ctx.request_repaint();
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.batch_ui.fetch_rx = None;
                    self.batch_ui.progress_text = "Fetch thread disconnected unexpectedly.".into();
                    ctx.request_repaint();
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
            }
        }
        if let Some(runner) = &self.batch_ui.runner {
            let mut finished_summary = None;
            let mut disconnected = false;
            loop {
                match runner.rx.try_recv() {
                    Ok(ev) => match ev {
                        BatchEvent::Progress {
                            game_idx,
                            total_games,
                            move_done,
                            move_total,
                            game_label,
                        } => {
                            let base = (game_idx.saturating_sub(1) as f32) / total_games.max(1) as f32;
                            let part = (move_done as f32 / move_total.max(1) as f32) / total_games.max(1) as f32;
                            self.batch_ui.progress_frac = (base + part).clamp(0.0, 1.0);
                            self.batch_ui.progress_text = format!(
                                "Game {game_idx}/{total_games} — {game_label} ({move_done}/{move_total})"
                            );
                            ctx.request_repaint();
                        }
                        BatchEvent::GameReviewed { game, review } => {
                            let eng_label = if self.batch_ui.engine_label.is_empty() {
                                self.engine_choice.label()
                            } else {
                                self.batch_ui.engine_label.clone()
                            };
                            self.review_history.record_with_depth(
                                &game,
                                &review,
                                &eng_label,
                                self.batch_ui.depth,
                            );
                        }
                        BatchEvent::Finished(sum) => {
                            finished_summary = Some(sum);
                        }
                        BatchEvent::Error(e) => {
                            self.batch_ui.progress_text = format!("Batch error: {e}");
                        }
                    },
                    Err(std::sync::mpsc::TryRecvError::Empty) => break,
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                        disconnected = true;
                        break;
                    }
                }
            }
            if let Some(sum) = finished_summary {
                self.batch_ui.runner = None;
                self.batch_ui.progress_frac = 1.0;
                let _added = self.puzzle_bank.add_unique(sum.generated_puzzles.clone());
                let q_idx = (std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.subsec_nanos() as usize)
                    .unwrap_or(0)
                    .wrapping_add(sum.games_count))
                    % DARK_CHESS_QUOTES.len();
                self.batch_ui.progress_text = format!(
                    "{} — {}",
                    sum.games_count,
                    DARK_CHESS_QUOTES[q_idx]
                );
                if let Err(e) = sum.try_save() {
                    eprintln!("batch summary save error: {e}");
                }
                self.last_batch_summary = Some(sum);
                ctx.request_repaint();
            } else if disconnected {
                self.batch_ui.runner = None;
                self.batch_ui.progress_text = "Batch review worker disconnected unexpectedly.".into();
                ctx.request_repaint();
            } else {
                ctx.request_repaint_after(std::time::Duration::from_millis(120));
            }
        }
        if let Some(rx) = &self.batch_ui.scout_rx {
            match rx.try_recv() {
                Ok(res) => {
                    self.batch_ui.scout_rx = None;
                    match res {
                        Ok(rep) => {
                            self.batch_ui.scout_report = Some(rep);
                            self.batch_ui.scout_err = None;
                        }
                        Err(e) => {
                            self.batch_ui.scout_err = Some(e);
                        }
                    }
                    ctx.request_repaint();
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.batch_ui.scout_rx = None;
                    self.batch_ui.scout_err = Some("Scout thread disconnected unexpectedly.".into());
                    ctx.request_repaint();
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
            }
        }
    }

    pub(super) fn launch_batch_runner(&mut self, games: Vec<GameRecord>) {
        self.stop_background_engines();
        let total_incoming = games.len();
        let mut pending_games: Vec<GameRecord> = games
            .into_iter()
            .filter(|g| !self.review_history.is_game_reviewed(g))
            .collect();
        pending_games.truncate(40);
        let skipped = total_incoming.saturating_sub(pending_games.len());
        if pending_games.is_empty() {
            let sum = summarize_from_history(&self.review_history, &self.batch_ui.player_name, &self.book);
            self.batch_ui.progress_frac = 1.0;
            self.batch_ui.progress_text = format!(
                "{} — {}",
                total_incoming,
                DARK_CHESS_QUOTES[(std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.subsec_nanos() as usize)
                    .unwrap_or(0))
                    % DARK_CHESS_QUOTES.len()]
            );
            self.last_batch_summary = Some(sum);
            return;
        }
        // Use real engine review depth & movetime so every move evaluation and Brilliant
        // check matches the full single-game review standards.
        let (preset_depth, preset_ms, _preset_mpv) =
            self.settings.review_preset.params(self.review_depth);
        let base_depth = if self.settings.review_preset == rukh::settings::ReviewPreset::Custom {
            self.review_depth
        } else {
            preset_depth
        };
        let eff_depth = match self.engine_choice {
            rukh::engine::EngineChoice::Lite => base_depth.clamp(10, 12),
            rukh::engine::EngineChoice::Pro => base_depth.clamp(12, 14),
            rukh::engine::EngineChoice::Uci(_) => base_depth.max(12),
        };
        let eff_ms = preset_ms.clamp(250, 1000);
        let hash_mb = if self.hw.is_low_end() { 32 } else { 64 };
        let opts = self.uci_opts_for(&self.engine_choice.clone(), 1, hash_mb);
        let limits = rukh::engine::Limits::depth(eff_depth).with_movetime(eff_ms);
        self.batch_ui.engine_label = self.engine_choice.label();
        self.batch_ui.depth = eff_depth;
        self.batch_ui.progress_frac = 0.0;
        self.batch_ui.progress_text = if skipped > 0 {
            format!(
                "Starting batch review of {} new games ({skipped} already reviewed skipped)...",
                pending_games.len()
            )
        } else {
            format!("Starting batch review of {} games...", pending_games.len())
        };
        self.batch_ui.runner = Some(BatchReviewRunner::start(
            pending_games,
            self.batch_ui.player_name.clone(),
            self.batch_ui.puzzle_limit,
            self.engine_choice.clone(),
            opts,
            limits,
            self.review_workers,
            self.book.clone(),
            self.settings.classification.clone(),
        ));
    }

    pub(super) fn draw_batch_screen(&mut self, ctx: &egui::Context) {
        let lang = self.settings.language;
        let mut open_moment: Option<(String, usize)> = None;
        let mut clip_moment: Option<(String, usize)> = None;

        let title = tr(lang, "batch_summary");
        self.batch_ui.tab = BatchTab::Overview;
        self.draw_screen_topbar(ctx, "batch_top", &title, |_app, _ui| {});

        egui::CentralPanel::default()
            .frame(page_frame())
            .show(ctx, |ui| {
                if self.batch_ui.tab == BatchTab::Scout {
                    ScrollArea::vertical()
                        .id_salt("batch_scout_scroll")
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            self.draw_opponent_scout_tab(ui);
                        });
                    return;
                }

                // Show only the progress bar while a batch review is actively running.
                let busy = self.batch_ui.runner.is_some() || self.batch_ui.fetch_rx.is_some();
                if busy {
                    egui::Frame::new()
                        .fill(PANEL_BG)
                        .corner_radius(CornerRadius::same(RADIUS_MD))
                        .inner_margin(SPACE_MD)
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                let bar_w = (ui.available_width() - 120.0).max(120.0);
                                ui.add_sized(
                                    [bar_w, 22.0],
                                    egui::ProgressBar::new(self.batch_ui.progress_frac)
                                        .fill(ACCENT)
                                        .animate(true)
                                        .text(&self.batch_ui.progress_text),
                                );
                                if ui.button("Cancel Batch").clicked() {
                                    if let Some(r) = self.batch_ui.runner.take() {
                                        r.cancel();
                                    }
                                    self.batch_ui.fetch_rx = None;
                                    self.batch_ui.progress_text = "Cancelled.".into();
                                }
                            });
                        });
                    ui.add_space(SPACE_MD);
                }

                let Some(sum) = self.last_batch_summary.clone() else {
                    ui.vertical_centered(|ui| {
                        ui.add_space(SPACE_2XL);
                        ui.label(
                            RichText::new(shape_if_ar(
                                lang,
                                if lang.is_ar() {
                                    "اضغط على تلخيص السجل الحالي أو ابدأ مراجعة جماعية لمبارياتك."
                                } else {
                                    "Click 'Summarize History' for instant analytics, or run a fresh Batch Review above!"
                                },
                            ))
                            .size(15.0)
                            .color(TEXT_DIM),
                        );
                    });
                    return;
                };

                ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| match self.batch_ui.tab {
                    BatchTab::Overview => {
                        // KPI cards: Wins, Draws, Losses in separate cards; no Avg ACPL; Elo rounded to nearest 50; Brilliants badge card.
                        self.badges.prepare(ctx, (24.0 * ctx.pixels_per_point()).max(24.0));
                        let rounded_elo = ((sum.avg_est_rating + 25) / 50) * 50;
                        let brilliants_total: usize = sum.total_brilliant;
                        let kpi_items = [
                            ("Wins", sum.wins.to_string(), ACCENT),
                            ("Draws", sum.draws.to_string(), Color32::from_rgb(180, 185, 192)),
                            ("Losses", sum.losses.to_string(), Color32::from_rgb(220, 82, 74)),
                            ("Avg Accuracy", format!("{:.1}%", sum.avg_accuracy), Color32::from_rgb(92, 168, 120)),
                            ("Est. Rating", rounded_elo.to_string(), Color32::from_rgb(245, 205, 80)),
                            ("Brilliants", brilliants_total.to_string(), Color32::from_rgb(27, 172, 166)),
                        ];
                        let draw_kpi_card = |ui: &mut egui::Ui, idx: usize, k: &str, v: &str, c: Color32| {
                            let is_brilliant = idx == 5;
                            let hid = egui::Id::new(("batch_kpi_hov", idx));
                            let was_hov = ctx.data(|d| d.get_temp::<bool>(hid).unwrap_or(false));
                            let ht = ctx.animate_bool_with_time(hid.with("t"), was_hov, 0.18);
                            let fill = if ht > 0.01 {
                                Color32::from_rgb(
                                    (36.0 + 10.0 * ht) as u8,
                                    (34.0 + if is_brilliant { 22.0 } else { 8.0 } * ht) as u8,
                                    (31.0 + if is_brilliant { 20.0 } else { 6.0 } * ht) as u8,
                                )
                            } else {
                                PANEL_BG
                            };
                            let stroke = if ht > 0.01 {
                                Stroke::new(1.5_f32, c.gamma_multiply(0.85 * ht))
                            } else {
                                Stroke::NONE
                            };
                            let resp = egui::Frame::new()
                                .fill(fill)
                                .stroke(stroke)
                                .corner_radius(CornerRadius::same(RADIUS_MD))
                                .inner_margin(SPACE_MD)
                                .show(ui, |ui| {
                                    ui.set_min_width(ui.available_width());
                                    ui.label(RichText::new(k).small().color(TEXT_DIM));
                                    ui.horizontal(|ui| {
                                        if is_brilliant {
                                            if let Some(tex) = self.badges.texture(rukh::review::MoveClass::Brilliant) {
                                                ui.image((tex.id(), Vec2::splat(20.0)));
                                            }
                                        }
                                        ui.label(RichText::new(v).strong().size(18.0).color(c));
                                    });
                                })
                                .response
                                .interact(egui::Sense::hover());
                            ctx.data_mut(|d| d.insert_temp(hid, resp.hovered()));
                        };
                        if ui.available_width() >= 900.0 {
                            ui.columns(6, |cols| {
                                for (i, (k, v, c)) in kpi_items.iter().enumerate() {
                                    draw_kpi_card(&mut cols[i], i, k, v, *c);
                                }
                            });
                        } else {
                            let avail_w = ui.available_width();
                            let card_w = ((avail_w - 16.0) / 3.0).max(160.0);
                            ui.horizontal_wrapped(|ui| {
                                for (i, (k, v, c)) in kpi_items.iter().enumerate() {
                                    ui.allocate_ui(Vec2::new(card_w, 0.0), |ui| {
                                        draw_kpi_card(ui, i, k, v, *c);
                                    });
                                }
                            });
                        }
                        ui.add_space(SPACE_MD);

                        // Browsable Highlights Carousel (Best Sacrifice, Best Move, Missed Mates).
                        struct HlCard {
                            kind: String,
                            title: String,
                            subtitle: String,
                            accent: Color32,
                            pgn: String,
                            ply: usize,
                            allow_clip: bool,
                        }
                        let mut cards: Vec<HlCard> = Vec::new();
                        if let Some(m) = &sum.best_sacrifice {
                            cards.push(HlCard {
                                kind: tr(lang, "best_sacrifice"),
                                title: format!("{} — Move {}: {}", m.game_title, m.move_no, m.san),
                                subtitle: m.reason.clone(),
                                accent: Color32::from_rgb(27, 172, 166),
                                pgn: m.pgn.clone(),
                                ply: m.ply,
                                allow_clip: true,
                            });
                        }
                        if let Some(m) = &sum.best_move {
                            cards.push(HlCard {
                                kind: tr(lang, "best_move"),
                                title: format!("{} — Move {}: {}", m.game_title, m.move_no, m.san),
                                subtitle: m.reason.clone(),
                                accent: ACCENT,
                                pgn: m.pgn.clone(),
                                ply: m.ply,
                                allow_clip: true,
                            });
                        }
                        for m in &sum.missed_examples {
                            cards.push(HlCard {
                                kind: "Missed Mate".to_string(),
                                title: format!("{} — Move {} (best {})", m.game_title, m.move_no, m.best_san),
                                subtitle: "Missed forced checkmate opportunity — click Open to review.".to_string(),
                                accent: Color32::from_rgb(235, 110, 80),
                                pgn: m.pgn.clone(),
                                ply: m.ply,
                                allow_clip: false,
                            });
                        }

                        egui::Frame::new()
                            .fill(PANEL_BG)
                            .corner_radius(CornerRadius::same(RADIUS_LG))
                            .inner_margin(SPACE_LG)
                            .show(ui, |ui| {
                                let hl_id = egui::Id::new("batch_highlight_idx");
                                let mut idx = ui.ctx().data_mut(|d| d.get_temp::<usize>(hl_id).unwrap_or(0));
                                if !cards.is_empty() {
                                    idx = idx.min(cards.len() - 1);
                                } else {
                                    idx = 0;
                                }

                                ui.horizontal(|ui| {
                                    ui.label(RichText::new("Highlights").strong().size(15.5).color(Color32::WHITE));
                                    if !cards.is_empty() {
                                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                            if ui.small_button("Next >").clicked() {
                                                idx = (idx + 1) % cards.len();
                                            }
                                            ui.label(RichText::new(format!("{} / {}", idx + 1, cards.len())).small().color(TEXT_DIM));
                                            if ui.small_button("< Prev").clicked() {
                                                idx = if idx == 0 { cards.len() - 1 } else { idx - 1 };
                                            }
                                        });
                                    }
                                });
                                ui.ctx().data_mut(|d| d.insert_temp(hl_id, idx));
                                ui.add_space(SPACE_SM);

                                if let Some(card) = cards.get(idx) {
                                    let card_resp = egui::Frame::new()
                                        .fill(PANEL_BG_DARK)
                                        .stroke(Stroke::new(1.2_f32, card.accent.gamma_multiply(0.75)))
                                        .corner_radius(CornerRadius::same(RADIUS_MD))
                                        .inner_margin(SPACE_MD)
                                        .show(ui, |ui| {
                                            ui.set_min_width(ui.available_width());
                                            ui.label(RichText::new(&card.kind).strong().size(14.0).color(card.accent));
                                            ui.add_space(SPACE_XS);
                                            ui.label(RichText::new(&card.title).strong().size(15.5).color(Color32::WHITE));
                                            if !card.subtitle.is_empty() {
                                                ui.add_space(2.0);
                                                ui.label(RichText::new(&card.subtitle).small().color(TEXT_DIM));
                                            }
                                        })
                                        .response
                                        .interact(egui::Sense::click());
                                    if card_resp.hovered() {
                                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                                    }
                                    if card_resp.clicked() {
                                        open_moment = Some((card.pgn.clone(), card.ply));
                                    }
                                } else {
                                    ui.label(RichText::new("No highlights recorded yet.").small().color(TEXT_DIM));
                                }
                            });
                    }
                    BatchTab::Playstyle => {
                        let draw_radar_card = |ui: &mut egui::Ui| {
                            egui::Frame::new().fill(PANEL_BG).corner_radius(CornerRadius::same(RADIUS_MD)).inner_margin(SPACE_MD).show(ui, |ui| {
                                ui.label(RichText::new("Playstyle DNA Radar").strong().size(15.0).color(ACCENT));
                                draw_dna_radar(ui, &sum.dna);
                            });
                        };
                        let draw_legends_card = |ui: &mut egui::Ui| {
                            egui::Frame::new().fill(PANEL_BG).corner_radius(CornerRadius::same(RADIUS_MD)).inner_margin(SPACE_MD).show(ui, |ui| {
                                ui.label(RichText::new("Closest World Champions").strong().size(15.0).color(ACCENT));
                                ui.add_space(SPACE_SM);
                                for lm in &sum.legend_matches {
                                    ui.horizontal_wrapped(|ui| {
                                        ui.label(RichText::new(&lm.name).strong().color(Color32::WHITE));
                                        ui.label(RichText::new(format!("{:.1}%", lm.similarity)).strong().color(ACCENT));
                                    });
                                    ui.add(egui::ProgressBar::new((lm.similarity / 100.0) as f32).fill(ACCENT));
                                    ui.label(RichText::new(&lm.note).small().color(TEXT_DIM));
                                    ui.add_space(SPACE_XS);
                                }
                            });
                        };
                        let wide_ps = ui.available_width() >= 780.0;
                        if wide_ps {
                            ui.columns(2, |cols| {
                                draw_radar_card(&mut cols[0]);
                                draw_legends_card(&mut cols[1]);
                            });
                        } else {
                            draw_radar_card(ui);
                            ui.add_space(SPACE_SM);
                            draw_legends_card(ui);
                        }
                        ui.add_space(SPACE_MD);
                        let draw_courage = |ui: &mut egui::Ui| {
                            egui::Frame::new().fill(PANEL_BG).corner_radius(CornerRadius::same(RADIUS_MD)).inner_margin(SPACE_MD).show(ui, |ui| {
                                ui.label(RichText::new("Courage vs Timidity").strong().color(ACCENT));
                                ui.label(RichText::new(format!("{:.0}/100", sum.courage.courage_score)).strong().size(24.0));
                                ui.label(RichText::new(format!("Sacrifices: {} | Brilliant: {} | Missed: {} | Draws: {}", sum.courage.sacrifices_played, sum.courage.brilliant_sacs, sum.courage.missed_chances, sum.courage.draws_total)).small().color(TEXT_DIM));
                            });
                        };
                        let draw_kill = |ui: &mut egui::Ui| {
                            egui::Frame::new().fill(PANEL_BG).corner_radius(CornerRadius::same(RADIUS_MD)).inner_margin(SPACE_MD).show(ui, |ui| {
                                ui.label(RichText::new("Quick-Kill vs Slow-Squeeze").strong().color(ACCENT));
                                ui.label(RichText::new(format!("Avg win: {:.0} moves", sum.kill_style.avg_win_moves)).strong().size(20.0));
                                ui.label(RichText::new(format!("Quick (<30): {} | Mid: {} | Squeeze (40+): {}", sum.kill_style.quick_kills, sum.kill_style.medium_wins, sum.kill_style.slow_squeezes)).small().color(TEXT_DIM));
                            });
                        };
                        let draw_premature = |ui: &mut egui::Ui| {
                            egui::Frame::new().fill(PANEL_BG).corner_radius(CornerRadius::same(RADIUS_MD)).inner_margin(SPACE_MD).show(ui, |ui| {
                                ui.label(RichText::new("Premature Moves (<2s)").strong().color(Color32::from_rgb(235, 115, 95)));
                                ui.label(RichText::new(format!("{}", sum.premature.count)).strong().size(24.0));
                                ui.label(RichText::new("Moves under 2s losing >= 8% win chance").small().color(TEXT_DIM));
                            });
                        };
                        if wide_ps {
                            ui.columns(3, |cols| {
                                draw_courage(&mut cols[0]);
                                draw_kill(&mut cols[1]);
                                draw_premature(&mut cols[2]);
                            });
                        } else {
                            draw_courage(ui);
                            ui.add_space(SPACE_SM);
                            draw_kill(ui);
                            ui.add_space(SPACE_SM);
                            draw_premature(ui);
                        }
                        ui.add_space(SPACE_MD);
                        let draw_blindspots = |ui: &mut egui::Ui| {
                            egui::Frame::new().fill(PANEL_BG).corner_radius(CornerRadius::same(RADIUS_MD)).inner_margin(SPACE_MD).show(ui, |ui| {
                                ui.label(RichText::new("Blindspot Profiler").strong().color(ACCENT));
                                for b in &sum.blindspots {
                                    ui.label(RichText::new(format!("• {} — {} misses (avg -{:.1}%)", b.category, b.count, b.avg_loss)).small());
                                }
                                if sum.blindspots.is_empty() {
                                    ui.label(RichText::new("No blindspot data yet.").small().color(TEXT_DIM));
                                }
                            });
                        };
                        let draw_peak = |ui: &mut egui::Ui| {
                            egui::Frame::new().fill(PANEL_BG).corner_radius(CornerRadius::same(RADIUS_MD)).inner_margin(SPACE_MD).show(ui, |ui| {
                                ui.label(RichText::new("Peak Mental Hour").strong().color(ACCENT));
                                for h in &sum.peak_hours {
                                    if h.games > 0 {
                                        ui.label(RichText::new(format!("{} — {} games | {:.1}% acc | {:.1}% blunder/move", h.label, h.games, h.avg_accuracy, h.blunder_rate)).small());
                                    } else {
                                        ui.label(RichText::new(format!("{} — no games", h.label)).small().color(TEXT_DIM));
                                    }
                                }
                            });
                        };
                        if wide_ps {
                            ui.columns(2, |cols| {
                                draw_blindspots(&mut cols[0]);
                                draw_peak(&mut cols[1]);
                            });
                        } else {
                            draw_blindspots(ui);
                            ui.add_space(SPACE_SM);
                            draw_peak(ui);
                        }
                    }
                    BatchTab::Openings => {
                        let draw_op_card = |ui: &mut egui::Ui| {
                            egui::Frame::new().fill(PANEL_BG).corner_radius(CornerRadius::same(RADIUS_MD)).inner_margin(SPACE_MD).show(ui, |ui| {
                                ui.label(RichText::new("Opening Stats (#15)").strong().size(15.0).color(ACCENT));
                                ScrollArea::horizontal().id_salt("op_stats_scroll").show(ui, |ui| {
                                    egui::Grid::new("op_stats_grid").striped(true).spacing([SPACE_MD, SPACE_XS]).show(ui, |ui| {
                                        ui.label(RichText::new("Opening").strong());
                                        ui.label(RichText::new("G").strong());
                                        ui.label(RichText::new("W/D/L").strong());
                                        ui.label(RichText::new("Acc").strong());
                                        ui.end_row();
                                        for o in sum.openings.iter().take(20) {
                                            ui.add(egui::Label::new(&o.opening).truncate());
                                            ui.label(o.games.to_string());
                                            ui.label(format!("{}/{}/{}", o.wins, o.draws, o.losses));
                                            ui.label(format!("{:.1}%", o.avg_accuracy));
                                            ui.end_row();
                                        }
                                    });
                                });
                            });
                        };
                        let draw_tc_card = |ui: &mut egui::Ui| {
                            egui::Frame::new().fill(PANEL_BG).corner_radius(CornerRadius::same(RADIUS_MD)).inner_margin(SPACE_MD).show(ui, |ui| {
                                ui.label(RichText::new("Time Control Performance (#19)").strong().size(15.0).color(ACCENT));
                                ScrollArea::horizontal().id_salt("tc_stats_scroll").show(ui, |ui| {
                                    egui::Grid::new("tc_stats_grid").striped(true).spacing([SPACE_MD, SPACE_XS]).show(ui, |ui| {
                                        ui.label(RichText::new("Format").strong());
                                        ui.label(RichText::new("G").strong());
                                        ui.label(RichText::new("W/D/L").strong());
                                        ui.label(RichText::new("Acc").strong());
                                        ui.label(RichText::new("ACPL").strong());
                                        ui.end_row();
                                        for t in &sum.time_controls {
                                            ui.label(&t.category);
                                            ui.label(t.games.to_string());
                                            ui.label(format!("{}/{}/{}", t.wins, t.draws, t.losses));
                                            ui.label(format!("{:.1}%", t.avg_accuracy));
                                            ui.label(format!("{:.1}", t.avg_acpl));
                                            ui.end_row();
                                        }
                                    });
                                });
                            });
                        };
                        if ui.available_width() >= 780.0 {
                            ui.columns(2, |cols| {
                                draw_op_card(&mut cols[0]);
                                draw_tc_card(&mut cols[1]);
                            });
                        } else {
                            draw_op_card(ui);
                            ui.add_space(SPACE_MD);
                            draw_tc_card(ui);
                        }
                    }
                    BatchTab::Scout => {}
                });
            });

        if let Some((pgn, ply)) = open_moment {
            if let Some(first) = parse_pgn(&pgn).first() {
                if let Ok(g) = GameRecord::from_pgn(first, GameSource::Pgn) {
                    let searched_player = self
                        .last_batch_summary
                        .as_ref()
                        .map(|s| s.player_name.trim())
                        .filter(|s| !s.is_empty())
                        .unwrap_or_else(|| self.batch_ui.player_name.trim());
                    let flip_to_black = !searched_player.is_empty()
                        && g.player(shakmaty::Color::Black)
                            .eq_ignore_ascii_case(searched_player);
                    let saved_review = self
                        .review_history
                        .find_reviewed_game(&g)
                        .map(|(_, e)| e.clone());
                    self.reset_workspace_modes();
                    self.set_analysis_mode(true);
                    self.load_game(g);
                    self.flipped = flip_to_black;
                    if let Some(entry) = saved_review {
                        self.review = entry.to_game_review(&self.game, &self.book);
                        self.review_engine_label = Some(entry.engine.clone());
                        if !self.reviewed_engines.contains(&entry.engine) {
                            self.reviewed_engines.push(entry.engine);
                        }
                        self.right_tab = super::RightTab::Review;
                    }
                    self.goto_ply(ply);
                    self.go_to_screen(Screen::Workspace);
                }
            }
        }
        if let Some((pgn, ply)) = clip_moment {
            self.clip_pgn = pgn;
            self.clip_source_is_current = false;
            self.clip_history_idx = None;
            self.clip_focus_ply = ply;
            self.go_to_screen(Screen::ClipStudio);
        }
    }

    fn draw_opponent_scout_tab(&mut self, ui: &mut egui::Ui) {
        let lang = self.settings.language;
        egui::Frame::new().fill(PANEL_BG).corner_radius(CornerRadius::same(RADIUS_MD)).inner_margin(SPACE_MD).show(ui, |ui| {
            ui.label(RichText::new("Opponent Scout").strong().size(16.0).color(ACCENT));
            if !self.settings.allow_internet {
                ui.add_space(SPACE_XS);
                egui::Frame::new()
                    .fill(Color32::from_rgb(48, 42, 34))
                    .stroke(Stroke::new(1.0_f32, Color32::from_rgb(220, 165, 70)))
                    .corner_radius(CornerRadius::same(RADIUS_SM))
                    .inner_margin(SPACE_SM)
                    .show(ui, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(RichText::new("Internet access is disabled. Enable it to scout opponents.").small().color(Color32::from_rgb(245, 200, 95)));
                            if ui.button(tr(lang, "enable_internet")).clicked() {
                                self.settings.allow_internet = true;
                                self.settings.save();
                            }
                        });
                    });
                ui.add_space(SPACE_XS);
            }
            let busy = self.batch_ui.scout_rx.is_some();
            ui.horizontal_wrapped(|ui| {
                let edit_w = (ui.available_width() - 40.0).clamp(120.0, 220.0);
                let resp = ui.add(egui::TextEdit::singleline(&mut self.batch_ui.scout_user).hint_text("Opponent username...").desired_width(edit_w));
                let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                ui.radio_value(&mut self.batch_ui.scout_is_lichess, false, "Chess.com");
                ui.radio_value(&mut self.batch_ui.scout_is_lichess, true, "Lichess");
                let can_scout = !busy && self.settings.allow_internet && !self.batch_ui.scout_user.trim().is_empty();
                if ui.add_enabled(can_scout, egui::Button::new("Scout Opponent")).clicked() || (enter && can_scout) {
                    let user = self.batch_ui.scout_user.trim().to_string();
                    let is_li = self.batch_ui.scout_is_lichess;
                    let book = self.book.clone();
                    let (tx, rx) = mpsc::channel();
                    std::thread::spawn(move || {
                        let res = if is_li {
                            lichess::fetch_user_games(&user, 20)
                        } else {
                            chesscom::fetch_user_games(&user, 20)
                        };
                        match res {
                            Ok(items) => {
                                let gs: Vec<GameRecord> = items.into_iter().map(|i| i.game).collect();
                                let _ = tx.send(Ok(compute_opponent_scout(&user, &gs, &book)));
                            }
                            Err(e) => {
                                let _ = tx.send(Err(e));
                            }
                        }
                    });
                    self.batch_ui.scout_rx = Some(rx);
                    self.batch_ui.scout_err = None;
                }
                if busy {
                    ui.spinner();
                }
            });
            if let Some(e) = &self.batch_ui.scout_err {
                ui.label(RichText::new(e).color(Color32::LIGHT_RED));
            }
            if let Some(rep) = &self.batch_ui.scout_report {
                ui.separator();
                ui.label(RichText::new(format!("{} — {} games ({}W / {}D / {}L)", rep.opponent, rep.games, rep.wins, rep.draws, rep.losses)).strong().size(15.0));
                for rec in &rep.recommendations {
                    ui.label(RichText::new(format!("• {rec}")).color(ACCENT));
                }
                ui.add_space(SPACE_SM);
                ui.columns(2, |cols| {
                    cols[0].label(RichText::new("As White").strong());
                    for o in rep.white_openings.iter().take(8) {
                        cols[0].label(RichText::new(format!("{} — {}G ({}W/{}L)", o.opening, o.games, o.wins, o.losses)).small());
                    }
                    cols[1].label(RichText::new("As Black").strong());
                    for o in rep.black_openings.iter().take(8) {
                        cols[1].label(RichText::new(format!("{} — {}G ({}W/{}L)", o.opening, o.games, o.wins, o.losses)).small());
                    }
                });
            }
        });
    }
}

fn draw_dna_radar(ui: &mut egui::Ui, dna: &rukh::batch::PlaystyleDna) {
    let avail_w = ui.available_width().max(240.0);
    let h = (avail_w * 0.68).clamp(210.0, 290.0);
    let size = Vec2::new(avail_w, h);
    let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    let p = ui.painter_at(rect);
    let center = rect.center();
    let radius = (avail_w.min(h) * 0.28).clamp(52.0, 96.0);
    let labels = ["Aggressive", "Positional", "Tactical", "Defensive", "Risk-Taker", "Patient"];
    let vals = dna.as_array();

    // Grid rings.
    for ring in [0.33_f32, 0.66, 1.0] {
        let mut pts = Vec::new();
        for i in 0..6 {
            let ang = -PI / 2.0 + i as f32 * (2.0 * PI / 6.0);
            pts.push(Pos2::new(center.x + ang.cos() * radius * ring, center.y + ang.sin() * radius * ring));
        }
        p.add(egui::Shape::closed_line(pts, Stroke::new(1.0_f32, Color32::from_gray(70))));
    }
    // Axes & labels.
    let mut poly = Vec::new();
    for i in 0..6 {
        let ang = -PI / 2.0 + i as f32 * (2.0 * PI / 6.0);
        let tip = Pos2::new(center.x + ang.cos() * radius, center.y + ang.sin() * radius);
        p.line_segment([center, tip], Stroke::new(1.0_f32, Color32::from_gray(65)));
        let cos_a = ang.cos();
        let align = if cos_a > 0.25 {
            egui::Align2::LEFT_CENTER
        } else if cos_a < -0.25 {
            egui::Align2::RIGHT_CENTER
        } else {
            egui::Align2::CENTER_CENTER
        };
        let lpos = Pos2::new(
            center.x + cos_a * (radius + 14.0),
            center.y + ang.sin() * (radius + 16.0),
        );
        p.text(lpos, align, format!("{} {:.0}", labels[i], vals[i]), egui::FontId::proportional(11.0), Color32::LIGHT_GRAY);
        let vr = radius * (vals[i] as f32 / 100.0).clamp(0.1, 1.0);
        poly.push(Pos2::new(center.x + ang.cos() * vr, center.y + ang.sin() * vr));
    }
    p.add(egui::Shape::convex_polygon(
        poly,
        Color32::from_rgba_unmultiplied(129, 182, 76, 85),
        Stroke::new(2.0_f32, ACCENT),
    ));
}

const DARK_CHESS_QUOTES: [&str; 100] = [
    "Your king wandered into the center like he owned the rent.",
    "That sacrifice had no compensation, only a funeral.",
    "You played the opening like a witness protection program.",
    "Stockfish wept quietly and then found mate in 4.",
    "Your pawns died for nothing, just like in real history.",
    "That knight never moved again; it became a historical monument.",
    "You gave away the queen to speed up the grieving process.",
    "The engine didn't call it a blunder; it called it a plea for help.",
    "Your rook watched the whole game from the corner in silence.",
    "Even your bishop wanted to switch diagonals and leave town.",
    "You castled directly into a firing squad.",
    "That endgame was basically an autopsy with clocks.",
    "Your king survived longer than your plan did.",
    "The only tactic you found was mutual confusion.",
    "You didn't hang a piece; you released it into the wild.",
    "That checkmate wasn't brutal, it was merciful.",
    "Your opponent didn't win; your position simply filed for bankruptcy.",
    "You defended like a screen door on a submarine.",
    "That move lowered the room temperature by three degrees.",
    "The eval bar didn't drop; it jumped off a cliff.",
    "Your clock was the only thing fighting back.",
    "You pushed pawns like you were trying to lose faster.",
    "That pin lasted longer than most marriages.",
    "Your queen left the board before the interesting part started.",
    "The engine briefly considered uninstalling itself.",
    "You played for a draw and lost in 18 moves.",
    "Your bishop pair stayed happily retired in their boxes.",
    "That blunder had its own gravitational pull.",
    "Your king walked right into a surprise party with no survivors.",
    "You found the only losing move in a completely drawn position.",
    "Even a random number generator felt second-hand embarrassment.",
    "Your position aged 40 years in two moves.",
    "That exchange sac was just an exchange donation.",
    "You built a fortress out of wet cardboard.",
    "Your back rank was wide open for business.",
    "The engine gave you a pity +0.01 before laughing.",
    "You traded your active piece for a lifetime of regret.",
    "That fork hit your king, your queen, and your self-esteem.",
    "Your pawns marched forward with zero exit strategy.",
    "You missed mate in 1 and found stalemate in 3.",
    "Your rook is still waiting for someone to tell it the game ended.",
    "That opening trap worked—on yourself.",
    "You played hope chess and hope stopped answering calls.",
    "Your king escaped check only to find worse check.",
    "That move was legal, which is the nicest thing anyone can say about it.",
    "You managed to lose both sides of an opposite-colored bishop endgame.",
    "The clock saved you from watching the actual checkmate.",
    "Your pieces coordinated like strangers in an elevator.",
    "You sacrificed a knight for two tempi and eternal sadness.",
    "That zugzwang hit you harder than Monday morning.",
    "Your queen spent the whole game running from a pawn.",
    "You had a forced win and negotiated it down to a forced loss.",
    "Your king took a vacation on f6 and never came back.",
    "That blunder echoed across three parallel timelines.",
    "You doubled your pawns and halved your chances.",
    "Your opponent didn't even need to calculate; they just waited.",
    "That discovered attack discovered a whole new way to lose.",
    "Your minor pieces formed a union and went on strike.",
    "You blundered on move 9 and spent 40 moves apologizing for it.",
    "The eval graph looked like a heart monitor giving up.",
    "You played the gambit, declined the tactics, and accepted the defeat.",
    "Your king died surrounded by loyal pieces doing absolutely nothing.",
    "That pawn break broke only your own position.",
    "You moved the same piece four times while Rome burned.",
    "Your knight hopped onto the rim and vanished into folklore.",
    "You offered a draw; the engine laughed in binary.",
    "That stalemate trap caught your own winning attack.",
    "Your rooks connected just in time to watch the king fall.",
    "You found a brilliant defense to a threat that didn't exist.",
    "That skewer politely lined up your entire family tree.",
    "You played fast, you played bold, you played completely wrong.",
    "Your position collapsed faster than a bad alibi.",
    "You sacrificed the exchange to prove a point nobody understood.",
    "Your king was safer before you castled.",
    "That move looked deep until someone looked two inches below it.",
    "You hung the rook with dramatic confidence.",
    "Your endgame technique belongs in a horror anthology.",
    "The engine labeled that move as a crime scene.",
    "You chased a pawn and lost the kingdom.",
    "That blockade fell over when the wind blew.",
    "Your queen trapped herself without any outside assistance.",
    "You had three winning moves and picked the fourth.",
    "Your king spent more time in the center than your pawns.",
    "That deflection deflected only your own common sense.",
    "You turned a textbook win into a cautionary tale.",
    "Your bishops spent the game staring at their own pawns.",
    "That move violated three chess principles and one natural law.",
    "You defended the wrong side of the board with admirable passion.",
    "Your clock hit zero right as your soul hit zero.",
    "You sacrificed a pawn for an attack that died on arrival.",
    "That check gave your opponent a free tempo and a good laugh.",
    "Your position had more holes than a conspiracy theory.",
    "You recaptured with the wrong piece out of pure habit.",
    "That blunder was so quiet nobody noticed until mate in 2.",
    "Your king walked onto the open file like it was a red carpet.",
    "You avoided a draw because losing felt more dramatic.",
    "Your knight fork forked nothing but empty air.",
    "That move was a gift wrapped in optimism.",
    "You resigned one move before your opponent blundered mate.",
    "And after all that, we still queue for another game.",
];
