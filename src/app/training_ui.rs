//! Dedicated Training Screen:
//! - Interactive multi-move Puzzle Trainer (My Mistakes, Missed Wins, Missed Mates, Only-Move, Classic Tactics)
//! - Progressive Hint system (Highlight Piece -> Arrow -> Explanation)
//! - Decision Speed Drill (#29) with countdown timer, auto-advance, and grade scorecard

use super::{RukhApp, Screen};
use eframe::egui::{self, Color32, CornerRadius, RichText, ScrollArea, Vec2};
use rukh::accessibility::ColorblindMode;
use rukh::board_view::{draw_board, BoardAction, BoardInput, BoardState};
use rukh::engine::uci::move_to_uci;
use rukh::game::move_squares;
use rukh::i18n::{shape_if_ar, tr};
use rukh::theme::{
    page_frame, theme_by_name_with_plugins, ACCENT, BTN_MD, PANEL_BG, RADIUS_MD, SPACE_LG,
    SPACE_MD, SPACE_SM, SPACE_XS, TEXT_DIM,
};
use rukh::training::PuzzleCategory;
use shakmaty::uci::UciMove;
use shakmaty::{Chess, Color, Piece, Position, Square};
use std::sync::mpsc::{self, Receiver};

pub struct WrongMoveAnim {
    pub from: Square,
    pub to: Square,
    pub piece: Piece,
    pub started: f64,
    pub board_pos: Chess,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum TrainingTab {
    Puzzles,
    SpeedDrill,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PuzzleFilter {
    All,
    MyMistakes,
    MissedWins,
    OnlyMove,
    Classic,
    Unsolved,
}

impl PuzzleFilter {
    pub fn label(self) -> &'static str {
        match self {
            PuzzleFilter::All => "All",
            PuzzleFilter::MyMistakes => "My Mistakes",
            PuzzleFilter::MissedWins => "Missed Wins / Mates",
            PuzzleFilter::OnlyMove => "Only-Move",
            PuzzleFilter::Classic => "Classic Tactics",
            PuzzleFilter::Unsolved => "Unsolved Only",
        }
    }
}

pub struct TrainingState {
    pub tab: TrainingTab,
    pub filter: PuzzleFilter,
    pub puzzle_idx: usize,
    pub pos: Chess,
    pub step_idx: usize,
    pub last_move: Option<(Square, Square)>,
    pub hint_level: u8,
    pub used_hint_any: bool,
    pub solved: bool,
    pub wrong_flash: bool,
    pub failed_attempt: bool,
    pub recorded_failure: bool,
    pub flipped_override: bool,
    pub board_state: BoardState,
    pub wrong_anim: Option<WrongMoveAnim>,
    pub online_rx: Option<Receiver<Result<Vec<rukh::training::ChessPuzzle>, String>>>,
    pub online_status: Option<String>,
    // Speed drill (#29)
    pub drill_running: bool,
    pub drill_finished: bool,
    pub drill_time_limit_s: u32,
    pub drill_target_count: usize,
    pub drill_queue: Vec<usize>,
    pub drill_q_pos: usize,
    pub drill_correct: usize,
    pub drill_times: Vec<f32>,
    pub drill_q_started: f64,
    pub drill_last_grade: Option<String>,
}

impl Default for TrainingState {
    fn default() -> Self {
        TrainingState {
            tab: TrainingTab::Puzzles,
            filter: PuzzleFilter::MyMistakes,
            puzzle_idx: 0,
            pos: Chess::default(),
            step_idx: 0,
            last_move: None,
            hint_level: 0,
            used_hint_any: false,
            solved: false,
            wrong_flash: false,
            failed_attempt: false,
            recorded_failure: false,
            flipped_override: false,
            board_state: BoardState::default(),
            wrong_anim: None,
            online_rx: None,
            online_status: None,
            drill_running: false,
            drill_finished: false,
            drill_time_limit_s: 10,
            drill_target_count: 10,
            drill_queue: Vec::new(),
            drill_q_pos: 0,
            drill_correct: 0,
            drill_times: Vec::new(),
            drill_q_started: 0.0,
            drill_last_grade: None,
        }
    }
}

impl RukhApp {
    pub(super) fn filtered_puzzle_indices(&self) -> Vec<usize> {
        self.puzzle_bank
            .puzzles
            .iter()
            .enumerate()
            .filter(|(_, p)| match self.training.filter {
                PuzzleFilter::All => true,
                PuzzleFilter::MyMistakes => p.category == PuzzleCategory::MyMistake,
                PuzzleFilter::MissedWins => {
                    matches!(p.category, PuzzleCategory::MissedWin | PuzzleCategory::MissedMate)
                }
                PuzzleFilter::OnlyMove => p.category == PuzzleCategory::OnlyMove,
                PuzzleFilter::Classic => p.category == PuzzleCategory::ClassicTactic,
                PuzzleFilter::Unsolved => !p.solved,
            })
            .map(|(i, _)| i)
            .collect()
    }

    pub(super) fn load_training_puzzle(&mut self, bank_idx: usize) {
        if let Some(p) = self.puzzle_bank.puzzles.get(bank_idx) {
            if let Some(pos) = p.start_position() {
                self.training.puzzle_idx = bank_idx;
                self.training.pos = pos;
                self.training.step_idx = 0;
                self.training.last_move = None;
                self.training.hint_level = 0;
                self.training.used_hint_any = false;
                self.training.solved = false;
                self.training.wrong_flash = false;
                self.training.failed_attempt = false;
                self.training.recorded_failure = false;
                self.training.flipped_override = false;
                self.training.wrong_anim = None;
                self.training.board_state.reset_selection();
                self.training.board_state.clear_annotations();
            }
        }
    }

    pub(super) fn open_training(&mut self, tab: TrainingTab, filter: PuzzleFilter) {
        self.training.tab = tab;
        self.training.filter = filter;
        let indices = self.filtered_puzzle_indices();
        let target = indices.first().copied().unwrap_or(0);
        self.load_training_puzzle(target);
        self.screen = Screen::Training;
    }

    fn start_speed_drill(&mut self, now: f64) {
        let mut q: Vec<usize> = (0..self.puzzle_bank.puzzles.len()).collect();
        if q.is_empty() {
            return;
        }
        // Simple deterministic-shuffled rotation based on clock time.
        let seed = (now * 100.0) as usize;
        let shift = seed % q.len();
        q.rotate_left(shift);
        q.truncate(self.training.drill_target_count.min(q.len()));
        self.training.drill_queue = q;
        self.training.drill_q_pos = 0;
        self.training.drill_correct = 0;
        self.training.drill_times.clear();
        self.training.drill_running = true;
        self.training.drill_finished = false;
        self.training.drill_last_grade = None;
        self.training.drill_q_started = now;
        let first_idx = self.training.drill_queue[0];
        self.load_training_puzzle(first_idx);
    }

    fn advance_speed_drill(&mut self, now: f64, was_correct: bool) {
        let elapsed = (now - self.training.drill_q_started).max(0.1) as f32;
        self.training.drill_times.push(elapsed.min(self.training.drill_time_limit_s as f32));
        if was_correct {
            self.training.drill_correct += 1;
        }
        self.training.drill_q_pos += 1;
        if self.training.drill_q_pos >= self.training.drill_queue.len() {
            self.training.drill_running = false;
            self.training.drill_finished = true;
            let total = self.training.drill_queue.len();
            let correct = self.training.drill_correct;
            let times = self.training.drill_times.clone();
            let limit = self.training.drill_time_limit_s;
            self.puzzle_bank.record_speed_drill(limit, total, correct, &times);
            self.training.drill_last_grade = self.puzzle_bank.speed_records.first().map(|r| r.grade.clone());
        } else {
            let next_idx = self.training.drill_queue[self.training.drill_q_pos];
            self.load_training_puzzle(next_idx);
            self.training.drill_q_started = now;
        }
    }

    pub(super) fn draw_training_screen(&mut self, ctx: &egui::Context) {
        let lang = self.settings.language;
        let now = ctx.input(|i| i.time);

        if let Some(rx) = &self.training.online_rx {
            match rx.try_recv() {
                Ok(res) => {
                    self.training.online_rx = None;
                    match res {
                        Ok(pzs) => {
                            let added = self.puzzle_bank.add_unique(pzs);
                            let msg = format!("Fetched {added} new Lichess puzzles!");
                            self.training.online_status = Some(msg.clone());
                            self.set_toast(msg, false);
                        }
                        Err(e) => {
                            let msg = format!("Puzzle fetch error: {e}");
                            self.training.online_status = Some(msg.clone());
                            self.set_toast(msg, true);
                        }
                    }
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.training.online_rx = None;
                    let msg = "Puzzle fetch thread disconnected unexpectedly.".to_string();
                    self.training.online_status = Some(msg.clone());
                    self.set_toast(msg, true);
                }
                Err(mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint_after(std::time::Duration::from_millis(80));
                }
            }
        }

        if let Some(ref wa) = self.training.wrong_anim {
            if now - wa.started >= 1.15 {
                self.training.wrong_anim = None;
            } else {
                ctx.request_repaint();
            }
        }

        if self.training.drill_running && self.training.tab == TrainingTab::SpeedDrill && !self.training.solved {
            let elapsed = (now - self.training.drill_q_started).max(0.0) as f32;
            if elapsed >= self.training.drill_time_limit_s as f32 {
                if let Some(cur) = self.puzzle_bank.puzzles.get(self.training.puzzle_idx).cloned() {
                    self.puzzle_bank.record_attempt(&cur.id, false, false);
                }
                self.advance_speed_drill(now, false);
            } else {
                ctx.request_repaint_after(std::time::Duration::from_millis(80));
            }
        }

        let title = tr(lang, "training");
        let prev_tab = self.training.tab;
        self.draw_screen_topbar(ctx, "training_top", &title, |app, ui| {
            ui.selectable_value(&mut app.training.tab, TrainingTab::Puzzles, tr(lang, "puzzle_trainer"));
            ui.selectable_value(&mut app.training.tab, TrainingTab::SpeedDrill, tr(lang, "speed_drill"));
            ui.separator();
            ui.label(
                RichText::new(format!(
                    "Rating: {}  |  Streak: {} (Best {})",
                    app.puzzle_bank.puzzle_rating,
                    app.puzzle_bank.streak,
                    app.puzzle_bank.best_streak
                ))
                .strong()
                .color(Color32::from_rgb(245, 200, 75)),
            );
        });
        if prev_tab == TrainingTab::SpeedDrill && self.training.tab != TrainingTab::SpeedDrill {
            self.training.drill_running = false;
        }

        egui::CentralPanel::default()
            .frame(page_frame())
            .show(ctx, |ui| {
                if self.puzzle_bank.puzzles.is_empty() {
                    ui.label(RichText::new("No puzzles available.").color(TEXT_DIM));
                    return;
                }
                let filtered_list = self.filtered_puzzle_indices();
                let filter_empty = self.training.tab == TrainingTab::Puzzles && filtered_list.is_empty();
                let avail = ui.available_size();
                let max_board_w = (avail.x - 320.0).max(220.0).min(avail.x * 0.58);
                let board_sz = ((avail.y - 54.0).min(max_board_w) / 8.0).floor().max(24.0) * 8.0;

                // Ensure valid index inside active bank (or active filter when non-empty).
                if self.training.puzzle_idx >= self.puzzle_bank.puzzles.len() {
                    self.load_training_puzzle(0);
                }
                let cur_pz = self.puzzle_bank.puzzles[self.training.puzzle_idx].clone();
                let solver_color = self.training.pos.turn();
                let flipped = (solver_color == Color::Black) ^ self.training.flipped_override;

                // Hint arrow calculation (do not force board selection every frame).
                let mut hint_arrow: Option<(Square, Square)> = None;
                if self.training.hint_level >= 2 && !self.training.solved && !filter_empty {
                    if let Some(uci_s) = cur_pz.solution_uci.get(self.training.step_idx) {
                        if let Ok(u) = UciMove::from_ascii(uci_s.as_bytes()) {
                            if let Ok(mv) = u.to_move(&self.training.pos) {
                                let (f, t) = move_squares(&mv);
                                hint_arrow = Some((f, t));
                            }
                        }
                    }
                }

                let board_interactive = match self.training.tab {
                    TrainingTab::Puzzles => !self.training.solved && !filter_empty && self.training.wrong_anim.is_none(),
                    TrainingTab::SpeedDrill => self.training.drill_running && !self.training.solved && self.training.wrong_anim.is_none(),
                };

                let mut played_move = None;
                ui.horizontal_top(|ui| {
                    // Left: Interactive Puzzle Board with turn banner & flip button.
                    ui.vertical(|ui| {
                        ui.horizontal(|ui| {
                            let side_txt = if self.training.pos.turn() == Color::White {
                                "White to move"
                            } else {
                                "Black to move"
                            };
                            ui.label(RichText::new(side_txt).strong().color(Color32::WHITE));
                            if ui.small_button(tr(lang, "flip")).clicked() {
                                self.training.flipped_override = !self.training.flipped_override;
                            }
                        });
                        ui.add_space(SPACE_XS);
                        let theme = theme_by_name_with_plugins(&self.settings.theme_name, &self.plugins.themes);
                        let display_pos = if let Some(ref wa) = self.training.wrong_anim {
                            let elapsed = (now - wa.started).max(0.0);
                            if elapsed < 0.32 {
                                &wa.board_pos
                            } else {
                                &self.training.pos
                            }
                        } else {
                            &self.training.pos
                        };
                        let board_top = ui.cursor().min;
                        let inp = BoardInput {
                            pos: display_pos,
                            flipped,
                            theme,
                            last_move: self.training.last_move,
                            badge: None,
                            best_arrow: hint_arrow,
                            compare_arrow: None,
                            threat_arrow: None,
                            extra_arrows: Vec::new(),
                            show_heatmap: false,
                            show_hanging: false,
                            interactive: board_interactive,
                            human_color: None,
                            allow_premove: false,
                            allow_drag: true,
                            premoves: &[],
                            colorblind: self.settings.colorblind,
                        };
                        if let Some(BoardAction::Move(m)) = draw_board(
                            ui,
                            board_sz,
                            &mut self.atlas,
                            &mut self.badges,
                            &mut self.training.board_state,
                            &inp,
                        ) {
                            played_move = Some(m);
                        }
                        // Wrong move animation: red square highlight + sliding piece rollback + bidirectional "Try Again" banner.
                        if let Some(ref wa) = self.training.wrong_anim {
                            let elapsed = (now - wa.started).max(0.0) as f32;
                            let sq_sz = board_sz / 8.0;
                            let board_rect = egui::Rect::from_min_size(board_top, Vec2::splat(board_sz));
                            let sq_rect = |sq: Square| -> egui::Rect {
                                let f = u32::from(sq.file()) as f32;
                                let r = u32::from(sq.rank()) as f32;
                                let col = if flipped { 7.0 - f } else { f };
                                let row = if flipped { r } else { 7.0 - r };
                                egui::Rect::from_min_size(
                                    egui::Pos2::new(board_rect.left() + col * sq_sz, board_rect.top() + row * sq_sz),
                                    Vec2::splat(sq_sz),
                                )
                            };
                            let painter = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::new("wrong_move_anim_layer")));
                            let to_rect = sq_rect(wa.to);
                            let from_rect = sq_rect(wa.from);
                            let fade = if elapsed > 0.85 { ((1.15 - elapsed) / 0.30).clamp(0.0, 1.0) } else { 1.0 };

                            // Red square highlight on the wrong destination square.
                            painter.rect_filled(to_rect, 0.0, Color32::from_rgba_unmultiplied(220, 48, 44, (155.0 * fade) as u8));
                            painter.rect_stroke(to_rect.shrink(1.5), 0.0, egui::Stroke::new(2.5_f32, Color32::from_rgba_unmultiplied(255, 95, 85, (235.0 * fade) as u8)), egui::StrokeKind::Inside);

                            // Smooth piece slide back from `to` to `from` between 0.32s and 0.65s.
                            if (0.32..0.65).contains(&elapsed) {
                                let t = ((elapsed - 0.32) / 0.33).clamp(0.0, 1.0);
                                let ease = t * t * (3.0 - 2.0 * t);
                                // Cover original piece at `from` until slide completes.
                                let bg_col = if wa.from.is_light() { theme.light } else { theme.dark };
                                painter.rect_filled(from_rect, 0.0, bg_col);
                                let cx = to_rect.center().x + (from_rect.center().x - to_rect.center().x) * ease;
                                let cy = to_rect.center().y + (from_rect.center().y - to_rect.center().y) * ease;
                                let slide_r = egui::Rect::from_center_size(egui::Pos2::new(cx, cy), Vec2::splat(sq_sz * 0.92));
                                if let Some(tex) = self.atlas.texture(wa.piece) {
                                    painter.image(tex.id(), slide_r, egui::Rect::from_min_max(egui::Pos2::ZERO, egui::Pos2::new(1.0, 1.0)), Color32::WHITE);
                                }
                            }

                            // Bidirectional expanding red rectangle saying "Try Again".
                            let pop_t = (elapsed / 0.22).clamp(0.0, 1.0);
                            let ease_out = 1.0 - (1.0 - pop_t).powi(3);
                            let full_w = 136.0_f32;
                            let pill_w = (full_w * ease_out).max(8.0);
                            let pill_h = 30.0_f32;
                            let raw_cx = to_rect.center().x.clamp(board_rect.left() + full_w * 0.5 + 4.0, board_rect.right() - full_w * 0.5 - 4.0);
                            let raw_cy = if to_rect.top() - pill_h - 6.0 >= board_rect.top() {
                                to_rect.top() - pill_h * 0.5 - 6.0
                            } else {
                                to_rect.bottom() + pill_h * 0.5 + 6.0
                            };
                            let pill_rect = egui::Rect::from_center_size(egui::Pos2::new(raw_cx, raw_cy), Vec2::new(pill_w, pill_h));
                            painter.rect_filled(pill_rect, CornerRadius::same(RADIUS_MD), Color32::from_rgba_unmultiplied(205, 42, 40, (240.0 * fade) as u8));
                            painter.rect_stroke(pill_rect, CornerRadius::same(RADIUS_MD), egui::Stroke::new(1.5_f32, Color32::from_rgba_unmultiplied(255, 195, 190, (220.0 * fade) as u8)), egui::StrokeKind::Inside);
                            if pop_t > 0.45 {
                                let txt_alpha = (((pop_t - 0.45) / 0.55).clamp(0.0, 1.0) * fade * 255.0) as u8;
                                painter.text(
                                    pill_rect.center(),
                                    egui::Align2::CENTER_CENTER,
                                    "Try Again",
                                    egui::FontId::proportional(14.5),
                                    Color32::from_rgba_unmultiplied(255, 255, 255, txt_alpha),
                                );
                            }
                        }

                        // Expanding green "Solved!" pill banner matching "Try Again" style.
                        if self.training.solved {
                            let board_rect = egui::Rect::from_min_size(board_top, Vec2::splat(board_sz));
                            let solved_id = egui::Id::new(("puzzle_solved_anim", self.training.puzzle_idx));
                            let now_s = ui.ctx().input(|i| i.time);
                            let start_s = ui.ctx().data_mut(|d| {
                                if let Some(t) = d.get_temp::<f64>(solved_id) {
                                    t
                                } else {
                                    d.insert_temp(solved_id, now_s);
                                    now_s
                                }
                            });
                            let el = ((now_s - start_s) as f32).max(0.0);
                            if el < 0.35 {
                                ui.ctx().request_repaint();
                            }
                            let pop_t = (el / 0.24).clamp(0.0, 1.0);
                            let ease_out = 1.0 - (1.0 - pop_t).powi(3);
                            let full_w = 128.0_f32;
                            let pill_w = (full_w * ease_out).max(8.0);
                            let pill_h = 30.0_f32;
                            let cx = board_rect.center().x;
                            let cy = board_rect.center().y;
                            let pill_rect = egui::Rect::from_center_size(egui::Pos2::new(cx, cy), Vec2::new(pill_w, pill_h));
                            let painter = ui.painter_at(board_rect);
                            painter.rect_filled(pill_rect, CornerRadius::same(RADIUS_MD), ACCENT);
                            painter.rect_stroke(pill_rect, CornerRadius::same(RADIUS_MD), egui::Stroke::new(1.5_f32, Color32::WHITE), egui::StrokeKind::Inside);
                            if pop_t > 0.4 {
                                let txt_alpha = (((pop_t - 0.4) / 0.6).clamp(0.0, 1.0) * 255.0) as u8;
                                painter.text(
                                    pill_rect.center(),
                                    egui::Align2::CENTER_CENTER,
                                    "Solved!",
                                    egui::FontId::proportional(15.0),
                                    Color32::from_rgba_unmultiplied(255, 255, 255, txt_alpha),
                                );
                            }
                        }
                    });

                    ui.add_space(SPACE_LG);

                    // Right: Controls, context, hints, and speed drill panel.
                    ui.vertical(|ui| {
                        let side_w = ui.available_width().max(260.0);
                        ui.set_min_width(side_w);
                        ScrollArea::vertical()
                            .id_salt("training_sidebar_scroll")
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                match self.training.tab {
                                    TrainingTab::Puzzles => self.draw_puzzle_sidebar(ui, &cur_pz, solver_color, filter_empty),
                                    TrainingTab::SpeedDrill => self.draw_speed_drill_sidebar(ui, now, solver_color),
                                }
                            });
                    });
                });

                // Validate played move against solution_uci.
                if let Some(mv) = played_move {
                    let uci_played = move_to_uci(&mv);
                    let expected = cur_pz.solution_uci.get(self.training.step_idx).map(|s| s.as_str());
                    if Some(uci_played.as_str()) == expected {
                        self.training.wrong_flash = false;
                        self.training.last_move = Some(move_squares(&mv));
                        self.training.pos.play_unchecked(&mv);
                        self.play_move_sound(&self.training.pos, &mv);
                        self.training.step_idx += 1;
                        self.training.hint_level = 0;

                        // Auto-play opponent reply if present.
                        if let Some(opp_uci) = cur_pz.solution_uci.get(self.training.step_idx) {
                            if let Ok(u) = UciMove::from_ascii(opp_uci.as_bytes()) {
                                if let Ok(omv) = u.to_move(&self.training.pos) {
                                    self.training.last_move = Some(move_squares(&omv));
                                    self.training.pos.play_unchecked(&omv);
                                    self.training.step_idx += 1;
                                }
                            }
                        }

                        if self.training.step_idx >= cur_pz.solution_uci.len() {
                            self.training.solved = true;
                            if self.training.recorded_failure {
                                self.puzzle_bank.mark_solved_after_retry(&cur_pz.id);
                            } else {
                                self.puzzle_bank.record_attempt(&cur_pz.id, !self.training.failed_attempt, self.training.used_hint_any);
                            }
                            // Wait for the user to click Next instead of auto-advancing immediately.
                        }
                    } else {
                        self.training.wrong_flash = true;
                        self.training.failed_attempt = true;
                        let (wf, wt) = move_squares(&mv);
                        if let Some(piece) = self.training.pos.board().piece_at(wf) {
                            let mut wrong_pos = self.training.pos.clone();
                            wrong_pos.play_unchecked(&mv);
                            self.training.wrong_anim = Some(WrongMoveAnim {
                                from: wf,
                                to: wt,
                                piece,
                                started: now,
                                board_pos: wrong_pos,
                            });
                            self.training.board_state.reset_selection();
                        }
                        if self.training.drill_running {
                            self.puzzle_bank.record_attempt(&cur_pz.id, false, false);
                            self.advance_speed_drill(now, false);
                        } else if !self.training.recorded_failure {
                            self.training.recorded_failure = true;
                            self.puzzle_bank.record_attempt(&cur_pz.id, false, false);
                        }
                    }
                }
            });
    }

    fn draw_puzzle_sidebar(&mut self, ui: &mut egui::Ui, cur_pz: &rukh::training::ChessPuzzle, solver_color: Color, filter_empty: bool) {
        let lang = self.settings.language;
        egui::Frame::new()
            .fill(PANEL_BG)
            .corner_radius(CornerRadius::same(RADIUS_MD))
            .inner_margin(SPACE_LG)
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new("Filter:").small().color(TEXT_DIM));
                    for f in [
                        PuzzleFilter::All,
                        PuzzleFilter::MyMistakes,
                        PuzzleFilter::MissedWins,
                        PuzzleFilter::OnlyMove,
                        PuzzleFilter::Classic,
                        PuzzleFilter::Unsolved,
                    ] {
                        if ui.selectable_label(self.training.filter == f, f.label()).clicked() {
                            self.training.filter = f;
                            let list = self.filtered_puzzle_indices();
                            if let Some(&first) = list.first() {
                                self.load_training_puzzle(first);
                            }
                        }
                    }
                });
                ui.separator();

                if filter_empty {
                    ui.add_space(SPACE_MD);
                    ui.label(RichText::new(tr(lang, "no_puzzles_in_filter")).strong().size(15.0).color(Color32::from_rgb(245, 200, 95)));
                    ui.label(RichText::new("Review games to extract more puzzles into this category.").small().color(TEXT_DIM));
                    ui.add_space(SPACE_SM);
                    if ui
                        .add(egui::Button::new(RichText::new(tr(lang, "show_all_puzzles")).strong().color(Color32::WHITE)).fill(ACCENT))
                        .clicked()
                    {
                        self.training.filter = PuzzleFilter::All;
                        let list = self.filtered_puzzle_indices();
                        if let Some(&first) = list.first() {
                            self.load_training_puzzle(first);
                        }
                    }
                    return;
                }

                let side_lbl = if solver_color == Color::White { "White to move" } else { "Black to move" };
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(side_lbl).strong().size(16.0).color(Color32::WHITE));
                    ui.label(RichText::new(format!("• {} • ~{}", cur_pz.category.label(), cur_pz.rating_est)).small().color(ACCENT));
                });
                ui.label(RichText::new(&cur_pz.source_label).small().color(TEXT_DIM));
                if let Some(bad) = &cur_pz.played_bad_san {
                    ui.label(RichText::new(format!("You played: {bad} — find the better move!")).color(Color32::from_rgb(245, 165, 80)));
                }

                ui.add_space(SPACE_MD);
                if self.training.solved {
                    egui::Frame::new()
                        .fill(Color32::from_rgb(42, 78, 46))
                        .corner_radius(CornerRadius::same(RADIUS_MD))
                        .inner_margin(SPACE_MD)
                        .show(ui, |ui| {
                            ui.label(RichText::new(tr(lang, "solved")).strong().size(18.0).color(Color32::WHITE));
                            ui.label(RichText::new(&cur_pz.explanation).color(Color32::from_gray(235)));
                        });
                } else if self.training.wrong_flash {
                    egui::Frame::new()
                        .fill(Color32::from_rgb(95, 38, 36))
                        .corner_radius(CornerRadius::same(RADIUS_MD))
                        .inner_margin(SPACE_MD)
                        .show(ui, |ui| {
                            ui.label(RichText::new(tr(lang, "wrong_move")).strong().color(Color32::WHITE));
                        });
                } else if self.training.hint_level >= 3 {
                    ui.label(RichText::new(&cur_pz.explanation).color(Color32::from_rgb(245, 215, 110)));
                }

                ui.add_space(SPACE_MD);
                ui.horizontal_wrapped(|ui| {
                    if ui.button(tr(lang, "hint")).clicked() {
                        self.training.hint_level = (self.training.hint_level + 1).min(3);
                        self.training.used_hint_any = true;
                        if self.training.hint_level == 1 {
                            if let Some(uci_s) = cur_pz.solution_uci.get(self.training.step_idx) {
                                if let Ok(u) = UciMove::from_ascii(uci_s.as_bytes()) {
                                    if let Ok(mv) = u.to_move(&self.training.pos) {
                                        let (f, _) = move_squares(&mv);
                                        self.training.board_state.selected = Some(f);
                                    }
                                }
                            }
                        }
                    }
                    if !self.training.solved && ui.button(tr(lang, "show_solution")).clicked() {
                        self.training.wrong_anim = None;
                        self.training.wrong_flash = false;
                        self.training.used_hint_any = true;
                        self.training.failed_attempt = true;
                        if !self.training.recorded_failure {
                            self.training.recorded_failure = true;
                            self.puzzle_bank.record_attempt(&cur_pz.id, false, true);
                        }
                        if let Some(uci_s) = cur_pz.solution_uci.get(self.training.step_idx) {
                            if let Ok(u) = UciMove::from_ascii(uci_s.as_bytes()) {
                                if let Ok(mv) = u.to_move(&self.training.pos) {
                                    self.training.last_move = Some(move_squares(&mv));
                                    self.training.pos.play_unchecked(&mv);
                                    self.play_move_sound(&self.training.pos, &mv);
                                    self.training.step_idx += 1;
                                    self.training.hint_level = 0;
                                    if let Some(opp_uci) = cur_pz.solution_uci.get(self.training.step_idx) {
                                        if let Ok(ou) = UciMove::from_ascii(opp_uci.as_bytes()) {
                                            if let Ok(omv) = ou.to_move(&self.training.pos) {
                                                self.training.last_move = Some(move_squares(&omv));
                                                self.training.pos.play_unchecked(&omv);
                                                self.training.step_idx += 1;
                                            }
                                        }
                                    }
                                    if self.training.step_idx >= cur_pz.solution_uci.len() {
                                        self.training.solved = true;
                                    }
                                }
                            }
                        }
                    }
                    if ui.button(tr(lang, "retry")).clicked() {
                        let idx = self.training.puzzle_idx;
                        self.load_training_puzzle(idx);
                    }
                    if ui
                        .add(egui::Button::new(RichText::new(tr(lang, "next_puzzle")).strong().color(Color32::WHITE)).fill(ACCENT))
                        .clicked()
                    {
                        let list = self.filtered_puzzle_indices();
                        if !list.is_empty() {
                            let cur_pos = list.iter().position(|&x| x == self.training.puzzle_idx).unwrap_or(0);
                            let next = list[(cur_pos + 1) % list.len()];
                            self.load_training_puzzle(next);
                        } else {
                            self.set_toast("No puzzles match this filter.", true);
                        }
                    }
                });
                ui.add_space(SPACE_SM);
                // Fetch free puzzles from Lichess API (respects internet consent).
                let fetching = self.training.online_rx.is_some();
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .add_enabled(
                            !fetching,
                            egui::Button::new(
                                RichText::new(if fetching { "Fetching Lichess..." } else { "Fetch Lichess Puzzles" })
                                    .strong()
                                    .color(Color32::WHITE),
                            )
                            .fill(Color32::from_rgb(56, 120, 145)),
                        )
                        .clicked()
                    {
                        if !self.settings.allow_internet {
                            self.set_toast("Internet access is disabled. Enable it in Settings -> General.", true);
                        } else {
                            let (tx, rx) = mpsc::channel();
                            std::thread::spawn(move || {
                                let _ = tx.send(rukh::training::fetch_lichess_puzzles(5));
                            });
                            self.training.online_rx = Some(rx);
                            self.training.online_status = Some("Fetching puzzles from Lichess...".into());
                        }
                    }
                    if fetching {
                        ui.spinner();
                    }
                });
                if let Some(st) = &self.training.online_status {
                    ui.label(RichText::new(st).small().color(ACCENT));
                }
                ui.add_space(SPACE_XS);
                let _ = ColorblindMode::None;
                let total_in_filter = self.filtered_puzzle_indices().len();
                let solved_cnt = self.puzzle_bank.puzzles.iter().filter(|p| p.solved).count();
                ui.label(
                    RichText::new(shape_if_ar(
                        lang,
                        &format!("Bank: {} puzzles ({solved_cnt} solved) | Showing {total_in_filter}", self.puzzle_bank.puzzles.len()),
                    ))
                    .small()
                    .color(TEXT_DIM),
                );
            });
        ui.add_space(SPACE_MD);
        egui::Frame::new()
            .fill(PANEL_BG)
            .corner_radius(CornerRadius::same(RADIUS_MD))
            .inner_margin(SPACE_MD)
            .show(ui, |ui| {
                let total = self.puzzle_bank.puzzles.len();
                let solved_cnt = self.puzzle_bank.puzzles.iter().filter(|p| p.solved).count();
                let frac = if total > 0 { solved_cnt as f32 / total as f32 } else { 0.0 };
                ui.label(RichText::new("Progress & Streak").strong().color(ACCENT));
                ui.add_space(SPACE_XS);
                ui.add(
                    egui::ProgressBar::new(frac)
                        .fill(ACCENT)
                        .text(format!("{solved_cnt}/{total} solved ({:.0}%)", frac * 100.0)),
                );
                ui.add_space(SPACE_SM);
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(format!("Rating: {}", self.puzzle_bank.puzzle_rating)).small().color(Color32::WHITE));
                    ui.label(RichText::new("•").small().color(TEXT_DIM));
                    ui.label(RichText::new(format!("Streak: {}", self.puzzle_bank.streak)).small().color(Color32::from_rgb(245, 200, 75)));
                    ui.label(RichText::new("•").small().color(TEXT_DIM));
                    ui.label(RichText::new(format!("Best: {}", self.puzzle_bank.best_streak)).small().color(TEXT_DIM));
                });
            });
    }

    fn draw_speed_drill_sidebar(&mut self, ui: &mut egui::Ui, now: f64, solver_color: Color) {
        let lang = self.settings.language;
        egui::Frame::new()
            .fill(PANEL_BG)
            .corner_radius(CornerRadius::same(RADIUS_MD))
            .inner_margin(SPACE_LG)
            .show(ui, |ui| {
                ui.label(RichText::new(tr(lang, "speed_drill")).strong().size(18.0).color(ACCENT));
                ui.label(
                    RichText::new("Find the best move before the timer runs out to sharpen intuition under time pressure.")
                        .small()
                        .color(TEXT_DIM),
                );
                ui.add_space(SPACE_MD);

                if !self.training.drill_running {
                    ui.horizontal_wrapped(|ui| {
                        ui.label("Time per puzzle:");
                        for s in [5u32, 10, 15, 30] {
                            ui.selectable_value(&mut self.training.drill_time_limit_s, s, format!("{s}s"));
                        }
                    });
                    ui.horizontal_wrapped(|ui| {
                        ui.label("Count:");
                        for c in [5usize, 10, 20] {
                            ui.selectable_value(&mut self.training.drill_target_count, c, c.to_string());
                        }
                    });
                    ui.add_space(SPACE_SM);
                    if ui
                        .add(
                            egui::Button::new(RichText::new("Start Speed Drill").strong().color(Color32::WHITE))
                                .fill(ACCENT)
                                .min_size(Vec2::new(180.0, BTN_MD)),
                        )
                        .clicked()
                    {
                        self.start_speed_drill(now);
                    }
                    if self.training.drill_finished {
                        ui.add_space(SPACE_MD);
                        let avg = if self.training.drill_times.is_empty() {
                            0.0
                        } else {
                            self.training.drill_times.iter().sum::<f32>() / self.training.drill_times.len() as f32
                        };
                        let g = self.training.drill_last_grade.as_deref().unwrap_or("-");
                        ui.label(
                            RichText::new(format!(
                                "Finished! Score: {}/{} | Avg: {avg:.1}s | Grade: {g}",
                                self.training.drill_correct,
                                self.training.drill_queue.len()
                            ))
                            .strong()
                            .size(16.0)
                            .color(Color32::from_rgb(245, 205, 80)),
                        );
                    }
                } else {
                    let side_lbl = if solver_color == Color::White { "White to move" } else { "Black to move" };
                    let elapsed = (now - self.training.drill_q_started).max(0.0) as f32;
                    let remain = (self.training.drill_time_limit_s as f32 - elapsed).max(0.0);
                    let frac = (remain / self.training.drill_time_limit_s.max(1) as f32).clamp(0.0, 1.0);
                    ui.label(RichText::new(format!("Puzzle {}/{} — {side_lbl}", self.training.drill_q_pos + 1, self.training.drill_queue.len())).strong().size(16.0));
                    ui.add(
                        egui::ProgressBar::new(frac)
                            .fill(if frac < 0.3 { Color32::from_rgb(220, 65, 60) } else { ACCENT })
                            .text(format!("{remain:.1}s left")),
                    );
                    ui.add_space(SPACE_SM);
                    ui.horizontal_wrapped(|ui| {
                        if self.training.solved {
                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new(tr(lang, "next_puzzle"))
                                            .strong()
                                            .color(Color32::WHITE),
                                    )
                                    .fill(ACCENT),
                                )
                                .clicked()
                            {
                                self.advance_speed_drill(now, true);
                            }
                        } else if ui.button(tr(lang, "skip")).clicked() {
                            self.advance_speed_drill(now, false);
                        }
                        if ui.button("Stop Drill").clicked() {
                            self.training.drill_running = false;
                        }
                    });
                }

                if !self.puzzle_bank.speed_records.is_empty() {
                    ui.separator();
                    ui.label(RichText::new("Recent Speed Sessions").strong());
                    ScrollArea::vertical()
                        .id_salt("speed_records_scroll")
                        .max_height(ui.available_height().max(180.0))
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                        for r in self.puzzle_bank.speed_records.iter().take(10) {
                            ui.label(
                                RichText::new(format!(
                                    "Grade {}  |  {}/{} ({}s limit)  |  Avg {:.1}s  |  Fastest {:.1}s",
                                    r.grade, r.correct, r.total, r.time_limit_s, r.avg_time_s, r.fastest_s
                                ))
                                .small()
                                .color(TEXT_DIM),
                            );
                        }
                    });
                }
            });
    }
}
