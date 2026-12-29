//! Modal dialogs extracted from `app.rs`, plus close-confirmation and keyboard shortcuts modals.

use super::settings_ui::SettingsTab;
use super::{
    engine_est_elo, engine_est_elo_for_depth, reviewed_result_badge, simulate_full_engine_match, ImportTab, RukhApp, Screen,
};
use eframe::egui::{
    self, Align, Color32, CornerRadius, Layout, RichText, ScrollArea, Sense, Stroke, Vec2,
};
use rukh::engine::{stockfish_dl, EngineChoice};
use rukh::game::GameRecord;
use rukh::i18n::tr;
use rukh::theme::{
    page_frame, ACCENT, BTN_MD, PANEL_BG_DARK, RADIUS_MD, RADIUS_SM, SPACE_MD, SPACE_SM,
    SPACE_XL, SPACE_XS, TEXT_DIM,
};
use shakmaty::{Color, Position};
use std::sync::mpsc;

impl RukhApp {
    pub(super) fn draw_arrow_confirm_modal(&mut self, ctx: &egui::Context) {
        let mut open = self.show_arrow_confirm;
        egui::Window::new("Enable Best Move Arrow?")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                ui.label("You are currently playing against the engine.");
                ui.label("Showing the best-move arrow acts as a hint. Are you sure?");
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui.add(egui::Button::new(RichText::new("Yes, Show Arrow").color(Color32::WHITE)).fill(ACCENT)).clicked() {
                        self.show_best_arrow = true;
                        self.show_arrow_confirm = false;
                    }
                    if ui.button("Cancel").clicked() {
                        self.show_best_arrow = false;
                        self.show_arrow_confirm = false;
                    }
                });
            });
        if !open {
            self.show_arrow_confirm = false;
        }
    }

    pub(super) fn draw_game_over_modal(&mut self, ctx: &egui::Context) {
        let pos = self.active_pos().clone();
        let (title, title_col, reason) = if let Some(m) = self.manual_outcome {
            m
        } else {
            match pos.outcome() {
                Some(shakmaty::Outcome::Decisive { winner }) => {
                    let human_won = self.play_vs_engine == Some(winner);
                    if human_won {
                        ("You Won!", ACCENT, "Checkmate")
                    } else {
                        ("You Lost", rukh::theme::COLOR_DANGER, "Checkmate")
                    }
                }
                Some(shakmaty::Outcome::Draw) | None => {
                    let r = if pos.is_stalemate() {
                        "Stalemate"
                    } else if pos.is_insufficient_material() {
                        "Insufficient Material"
                    } else {
                        "Draw"
                    };
                    ("Draw", rukh::theme::COLOR_WARN, r)
                }
            }
        };

        let mut open = self.show_game_over;
        egui::Window::new("Game Over")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .default_width(300.0)
            .show(ctx, |ui| {
                ui.vertical_centered(|ui| {
                    ui.label(RichText::new(title).strong().size(28.0).color(title_col));
                    ui.label(RichText::new(reason).size(14.0).color(TEXT_DIM));
                    ui.add_space(12.0);
                    if ui
                        .add(
                            egui::Button::new(RichText::new("Review Game").strong().size(15.0).color(Color32::WHITE))
                                .fill(ACCENT)
                                .min_size(Vec2::new(200.0, BTN_MD)),
                        )
                        .clicked()
                    {
                        self.show_game_over = false;
                        self.show_review_picker = true;
                    }
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        if ui.button("Copy PGN").clicked() {
                            ui.ctx().copy_text(self.game.to_pgn());
                            self.set_toast("PGN copied to clipboard.", false);
                        }
                        if ui.button("Save .pgn").clicked() {
                            let pgn = self.game.to_pgn();
                            let _ = std::fs::create_dir_all("exports");
                            let ts = std::time::SystemTime::now()
                                .duration_since(std::time::UNIX_EPOCH)
                                .map(|d| d.as_secs())
                                .unwrap_or(0);
                            let path = format!("exports/rukh_game_{ts}.pgn");
                            match std::fs::write(&path, pgn) {
                                Ok(()) => self.set_toast(format!("Saved to {path}"), false),
                                Err(e) => self.set_toast(format!("Failed to save PGN file: {e}"), true),
                            }
                        }
                    });
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        let mut rematch_side: Option<Color> = None;
                        ui.menu_button(
                            RichText::new("  Rematch  ").strong().color(Color32::WHITE),
                            |ui| {
                                if ui.button("Train as White").clicked() {
                                    rematch_side = Some(Color::White);
                                    ui.close_menu();
                                }
                                if ui.button("Train as Black").clicked() {
                                    rematch_side = Some(Color::Black);
                                    ui.close_menu();
                                }
                            },
                        );
                        if let Some(side) = rematch_side {
                            self.play_vs_engine = Some(side);
                            self.show_best_arrow = false;
                            self.show_game_over = false;
                            self.manual_outcome = None;
                            self.load_game(GameRecord::default());
                            self.flipped = side == Color::Black;
                            if side == Color::Black {
                                self.maybe_trigger_engine_move();
                            }
                        }
                        if ui.button("Home Menu").clicked() {
                            self.reset_workspace_modes();
                            self.go_to_screen(Screen::Home);
                        }
                    });
                });
            });
        if !open {
            self.show_game_over = false;
        }
    }

    pub(super) fn draw_review_picker_modal(&mut self, ctx: &egui::Context) {
        let mut open = self.show_review_picker;
        let mut start_with: Option<EngineChoice> = None;
        let bounds = ctx.screen_rect().shrink(20.0);
        egui::Window::new("Choose Review Engine")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .constrain_to(bounds)
            .default_width(bounds.width().min(440.0))
            .max_width(bounds.width().min(480.0))
            .max_height(bounds.height().min(560.0))
            .show(ctx, |ui| {
                ui.label(RichText::new("Select preset, depth, and engine for reviewing this game:").color(TEXT_DIM));
                ui.add_space(SPACE_SM);
                ui.horizontal(|ui| {
                    for &pr in rukh::settings::ReviewPreset::ALL {
                        if ui.selectable_value(&mut self.settings.review_preset, pr, pr.label()).changed() {
                            if pr != rukh::settings::ReviewPreset::Custom {
                                let (d, _, m) = pr.params(self.review_depth);
                                self.review_depth = d;
                                self.settings.review_depth = d;
                                self.multipv = m;
                                self.settings.multipv = m;
                            }
                            self.settings.save();
                        }
                    }
                });
                if ui.add(egui::Slider::new(&mut self.review_depth, 6..=24).text("Review depth")).changed() {
                    self.settings.review_preset = rukh::settings::ReviewPreset::Custom;
                    self.settings.review_depth = self.review_depth;
                    self.settings.save();
                }
                ui.add_space(8.0);

                let list_max_h = (ctx.screen_rect().height() - 220.0).clamp(160.0, 380.0);
                ScrollArea::vertical().max_height(list_max_h).show(ui, |ui| {
                    for choice in &self.available_engines {
                        let is_current = *choice == self.engine_choice;
                        let already_reviewed = self.reviewed_engines.contains(&choice.label());
                        let hover_id = ui.make_persistent_id(format!("eng_hover_{}", choice.label()));
                        let was_hovered = ui.ctx().data_mut(|d| d.get_temp::<bool>(hover_id).unwrap_or(false));
                        let fill_col = if is_current {
                            if was_hovered { Color32::from_rgb(58, 70, 50) } else { Color32::from_rgb(48, 56, 42) }
                        } else if was_hovered {
                            Color32::from_rgb(52, 51, 47)
                        } else {
                            PANEL_BG_DARK
                        };
                        let stroke_col = if is_current {
                            ACCENT
                        } else if was_hovered {
                            Color32::from_rgb(100, 100, 92)
                        } else {
                            Color32::TRANSPARENT
                        };
                        let card_resp = egui::Frame::new()
                            .fill(fill_col)
                            .stroke(egui::Stroke::new(1.0_f32, stroke_col))
                            .corner_radius(CornerRadius::same(RADIUS_MD))
                            .inner_margin(SPACE_MD)
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.vertical(|ui| {
                                        ui.set_max_width(290.0);
                                        ui.horizontal(|ui| {
                                            let eng_icon = match choice {
                                                EngineChoice::Pro | EngineChoice::Lite => self.app_icon_tex.as_ref(),
                                                EngineChoice::Uci(p) if p.to_string_lossy().to_lowercase().contains("stockfish") => {
                                                    self.menu_icons.stockfish.as_ref()
                                                }
                                                EngineChoice::Uci(_) => self.menu_icons.engine_match.as_ref(),
                                            };
                                            if let Some(tex) = eng_icon {
                                                ui.image((tex.id(), Vec2::splat(22.0)));
                                            }
                                            ui.label(RichText::new(choice.label()).strong().size(15.0).color(Color32::WHITE));
                                            if already_reviewed {
                                                egui::Frame::new()
                                                    .fill(Color32::from_rgb(56, 110, 175))
                                                    .corner_radius(CornerRadius::same(RADIUS_SM))
                                                    .inner_margin(egui::Margin::symmetric(SPACE_SM as i8, 2))
                                                    .show(ui, |ui| {
                                                        ui.label(RichText::new("Reviewed").strong().size(11.0).color(Color32::WHITE));
                                                    });
                                            }
                                        });
                                        ui.label(RichText::new(stockfish_dl::engine_description(choice)).small().color(TEXT_DIM));
                                    });
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        let btn_lbl = if already_reviewed {
                                            tr(self.settings.language, "re_review")
                                        } else {
                                            tr(self.settings.language, "start_review")
                                        };
                                        let btn_fill = if already_reviewed {
                                            Color32::from_rgb(56, 110, 175)
                                        } else {
                                            ACCENT
                                        };
                                        if ui
                                            .add(
                                                egui::Button::new(RichText::new(btn_lbl).strong().color(Color32::WHITE))
                                                    .fill(btn_fill),
                                            )
                                            .clicked()
                                        {
                                            start_with = Some(choice.clone());
                                        }
                                    });
                                });
                            })
                            .response
                            .interact(Sense::click());
                        let is_hov = card_resp.hovered();
                        ui.ctx().data_mut(|d| d.insert_temp(hover_id, is_hov));
                        if is_hov {
                            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                        }
                        if card_resp.clicked() {
                            start_with = Some(choice.clone());
                        }
                        ui.add_space(4.0);
                    }
                });

                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    if ui.button("Download More Engines...").clicked() {
                        self.show_review_picker = false;
                        self.depth_prompt_open = None;
                        self.settings_tab = SettingsTab::Engines;
                        self.show_settings = true;
                    }
                });
            });
        if !open {
            self.show_review_picker = false;
            self.depth_prompt_open = None;
        }
        if let Some(c) = start_with {
            if c != self.engine_choice {
                self.switch_engine(c);
            }
            self.show_review_picker = false;
            self.depth_prompt_open = None;
            self.start_review();
        }
    }

    pub(super) fn draw_eve_modal(&mut self, ctx: &egui::Context) {
        let mut start_match = false;
        let max_w = (ctx.screen_rect().width() - 220.0).clamp(360.0, 620.0);
        self.draw_screen_topbar(ctx, "eve_setup_top", "Home  >  Engine vs Engine", |_app, ui| {
            ui.label(
                RichText::new("Configure both engines, depth, speed, and watch live or simulate")
                    .small()
                    .color(TEXT_DIM),
            );
        });
        egui::CentralPanel::default()
            .frame(page_frame())
            .show(ctx, |ui| {
                ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                    ui.vertical_centered(|ui| {
                        ui.allocate_ui_with_layout(Vec2::new(max_w, 0.0), Layout::top_down(Align::LEFT), |ui| {
                            rukh::theme::card_frame().show(ui, |ui| {
                                ui.set_width(ui.available_width());
                ui.label(RichText::new("White Engine").strong());
                egui::ComboBox::from_id_salt("eve_white_box")
                    .width(260.0)
                    .selected_text(self.eve_cfg.white.label())
                    .show_ui(ui, |ui| {
                        for c in &self.available_engines {
                            ui.selectable_value(&mut self.eve_cfg.white, c.clone(), c.label());
                        }
                    });
                ui.add(egui::Slider::new(&mut self.eve_cfg.white_depth, 2..=20).text("White depth"));
                ui.add(egui::Slider::new(&mut self.eve_cfg.white_ms, 150..=3000).text("White max ms"));

                ui.separator();
                ui.label(RichText::new("Black Engine").strong());
                egui::ComboBox::from_id_salt("eve_black_box")
                    .width(260.0)
                    .selected_text(self.eve_cfg.black.label())
                    .show_ui(ui, |ui| {
                        for c in &self.available_engines {
                            ui.selectable_value(&mut self.eve_cfg.black, c.clone(), c.label());
                        }
                    });
                ui.add(egui::Slider::new(&mut self.eve_cfg.black_depth, 2..=20).text("Black depth"));
                ui.add(egui::Slider::new(&mut self.eve_cfg.black_ms, 150..=3000).text("Black max ms"));

                ui.separator();
                ui.add(egui::Slider::new(&mut self.eve_cfg.human_delay_s, 0.3..=3.0).text("Human pace delay (s)"));
                ui.add_space(8.0);
                let mut sim_full = false;
                ui.horizontal(|ui| {
                    if ui
                        .add(
                            egui::Button::new(RichText::new("Watch Live (Human Pace)").strong().size(14.0).color(Color32::WHITE))
                                .fill(ACCENT)
                                .min_size(Vec2::new(195.0, BTN_MD)),
                        )
                        .clicked()
                    {
                        start_match = true;
                    }
                    if ui
                        .add(
                            egui::Button::new(RichText::new("Simulate Full Game").strong().size(14.0).color(Color32::WHITE))
                                .fill(Color32::from_rgb(56, 110, 175))
                                .min_size(Vec2::new(175.0, BTN_MD)),
                        )
                        .clicked()
                    {
                        sim_full = true;
                    }
                });
                if sim_full {
                    self.reset_workspace_modes();
                    self.set_analysis_mode(false);
                    self.show_ev_e_modal = false;
                    self.go_to_screen(Screen::Workspace);
                    let mut cfg = self.eve_cfg.clone();
                    cfg.paused = true;
                    cfg.next_move_at = None;
                    let prog = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
                    let prog_bg = prog.clone();
                    let cfg_bg = cfg.clone();
                    self.engine_match = Some(cfg);
                    self.eve_sim_progress = Some(prog);
                    let (tx, rx) = mpsc::channel();
                    std::thread::spawn(move || {
                        let g = simulate_full_engine_match(&cfg_bg, prog_bg);
                        let _ = tx.send(g);
                    });
                    self.eve_sim_rx = Some(rx);
                    self.set_toast("Simulating full engine match...", false);
                }
                            });
                        });
                    });
                });
            });
        if start_match {
            self.reset_workspace_modes();
            self.set_analysis_mode(false);
            self.show_ev_e_modal = false;
            self.go_to_screen(Screen::Workspace);
            let mut g = GameRecord::default();
            g.headers = vec![
                ("Event".into(), "Engine vs Engine".into()),
                ("White".into(), self.eve_cfg.white.label()),
                ("Black".into(), self.eve_cfg.black.label()),
                ("WhiteElo".into(), engine_est_elo_for_depth(&self.eve_cfg.white, self.eve_cfg.white_depth)),
                ("BlackElo".into(), engine_est_elo_for_depth(&self.eve_cfg.black, self.eve_cfg.black_depth)),
            ];
            self.load_game(g);
            let mut cfg = self.eve_cfg.clone();
            cfg.paused = false;
            cfg.next_move_at = Some(ctx.input(|i| i.time) + 0.4);
            self.engine_match = Some(cfg);
        }
    }

    pub(super) fn draw_import_modal(&mut self, ctx: &egui::Context) {
        let mut open = self.show_import;
        let screen_h = ctx.screen_rect().height();
        let list_max_h = (screen_h - 280.0).clamp(180.0, 420.0);
        let bounds = ctx.screen_rect().shrink(20.0);
        egui::Window::new("Import Game")
            .open(&mut open)
            .collapsible(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .constrain_to(bounds)
            .resizable(true)
            .default_width((bounds.width()).min(680.0))
            .max_width(bounds.width().min(720.0))
            .max_height(bounds.height().min(620.0))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    for (tab, lbl, col) in [
                        (ImportTab::Lichess, "Lichess User", Color32::from_rgb(70, 145, 165)),
                        (ImportTab::ChessCom, "Chess.com User", ACCENT),
                        (ImportTab::PgnOrUrl, "URL / PGN", Color32::from_rgb(66, 120, 190)),
                    ] {
                        let active = self.import_tab == tab;
                        let btn = egui::Button::new(RichText::new(lbl).strong().color(if active { Color32::WHITE } else { Color32::from_gray(200) }))
                            .fill(if active { col.gamma_multiply(0.45) } else { PANEL_BG_DARK })
                            .stroke(if active { Stroke::new(1.5_f32, col) } else { Stroke::new(1.0_f32, Color32::from_rgb(60, 58, 52)) });
                        if ui.add(btn).clicked() && self.import_tab != tab {
                            self.import_tab = tab;
                            self.import_user.clear();
                            self.import_results.clear();
                            self.import_err = None;
                        }
                    }
                });
                ui.separator();
                self.draw_import_body(ui, list_max_h);
            });
        if !open {
            self.show_import = false;
        }
    }

    pub(super) fn draw_history_modal(&mut self, ctx: &egui::Context) {
        let mut open = self.show_history;
        let mut load_entry: Option<rukh::history::ReviewedGameEntry> = None;
        let mut delete_id: Option<u64> = None;
        let mut undo_delete = false;
        let list_max_h = (ctx.screen_rect().height() - 180.0).clamp(180.0, 440.0);
        let bounds = ctx.screen_rect().shrink(20.0);
        egui::Window::new("Reviewed Games History")
            .open(&mut open)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .constrain_to(bounds)
            .collapsible(false)
            .resizable(true)
            .default_width(bounds.width().min(680.0))
            .max_width(bounds.width().min(720.0))
            .max_height(bounds.height().min(600.0))
            .show(ctx, |ui| {
                if self.last_deleted_history.is_some() {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Game deleted.").small().color(TEXT_DIM));
                        if ui
                            .add(
                                egui::Button::new(RichText::new("Undo Delete").strong().color(Color32::WHITE))
                                    .fill(ACCENT),
                            )
                            .clicked()
                        {
                            undo_delete = true;
                        }
                    });
                    ui.add_space(SPACE_SM);
                }
                if self.review_history.entries.is_empty() {
                    ui.label(RichText::new("No reviewed games saved yet.").color(TEXT_DIM));
                    ui.add_space(8.0);
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new("Review a Game").strong().color(Color32::WHITE),
                            )
                            .fill(ACCENT)
                            .min_size(Vec2::new(140.0, 32.0)),
                        )
                        .clicked()
                    {
                        self.show_history = false;
                        self.go_to_screen(Screen::ReviewHub);
                    }
                    return;
                }
                ScrollArea::vertical().max_height(list_max_h).show(ui, |ui| {
                    for e in &self.review_history.entries {
                        egui::Frame::new()
                            .fill(PANEL_BG_DARK)
                            .corner_radius(CornerRadius::same(RADIUS_MD))
                            .inner_margin(SPACE_MD)
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new(format!("{} vs {}", e.white, e.black))
                                            .strong()
                                            .size(14.0)
                                            .color(Color32::WHITE),
                                    );
                                    let (res_lbl, res_col) = reviewed_result_badge(
                                        &e.white,
                                        &e.black,
                                        &e.result,
                                        &self.import_user,
                                        &self.starred_users,
                                    );
                                    ui.label(RichText::new(res_lbl).strong().color(res_col));
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        if ui.small_button("Delete").clicked() {
                                            delete_id = Some(e.id);
                                        }
                                        if ui.button(RichText::new("Open").strong().color(Color32::WHITE)).clicked() {
                                            load_entry = Some(e.clone());
                                        }
                                    });
                                });
                                if !e.opening.is_empty() {
                                    ui.label(RichText::new(&e.opening).small().color(Color32::from_rgb(160, 190, 220)));
                                }
                            });
                        ui.add_space(SPACE_SM);
                    }
                });
            });
        if undo_delete {
            if let Some(entry) = self.last_deleted_history.take() {
                self.review_history.entries.insert(0, entry);
                if let Err(err) = self.review_history.try_save() {
                    self.set_toast(format!("Failed to save history: {err}"), true);
                } else {
                    self.set_toast("Deleted game restored.", false);
                }
            }
        } else if let Some(id) = delete_id {
            if let Some(pos) = self.review_history.entries.iter().position(|e| e.id == id) {
                let removed = self.review_history.entries.remove(pos);
                self.last_deleted_history = Some(removed);
                if let Err(err) = self.review_history.try_save() {
                    self.set_toast(format!("Failed to save history: {err}"), true);
                } else {
                    self.set_toast("Game deleted. Use Undo Delete in History to restore.", false);
                }
            }
        }
        if let Some(entry) = load_entry {
            self.open_history_entry(entry);
        }
        if !open {
            self.show_history = false;
        }
    }

    pub(super) fn draw_close_confirm_modal(&mut self, ctx: &egui::Context) {
        let mut open = self.show_close_confirm;
        let mut force_close = false;
        let mut stay = false;
        let bounds = ctx.screen_rect().shrink(20.0);
        egui::Window::new("Close Rukh?")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .constrain_to(bounds)
            .default_width(360.0)
            .show(ctx, |ui| {
                let reason = if self.review_runner.is_some() {
                    "A game review is currently running. Closing will save a checkpoint and stop it."
                } else if self.batch_ui.runner.is_some() {
                    "A batch review is currently running. Closing will interrupt it."
                } else {
                    "A Play vs Engine game is in progress. Are you sure you want to close?"
                };
                ui.label(RichText::new(reason).size(13.5).color(Color32::WHITE));
                ui.add_space(SPACE_MD);
                ui.horizontal(|ui| {
                    if ui
                        .add(
                            egui::Button::new(RichText::new("Stay").strong().color(Color32::WHITE))
                                .fill(ACCENT),
                        )
                        .clicked()
                    {
                        stay = true;
                    }
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new("Close Anyway").strong().color(Color32::WHITE),
                            )
                            .fill(rukh::theme::COLOR_DANGER),
                        )
                        .clicked()
                    {
                        force_close = true;
                    }
                });
            });
        if force_close {
            self.show_close_confirm = false;
            self.allow_force_close = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        } else if !open || stay {
            self.show_close_confirm = false;
        }
    }

    pub(super) fn draw_play_setup_screen(&mut self, ctx: &egui::Context) {
        const PLAY_OPENINGS: &[(&str, &str)] = &[
            ("None (Free Play)", ""),
            ("King's Gambit (White)", "e2e4 e7e5 f2f4"),
            ("Italian Game (White)", "e2e4 e7e5 g1f3 b8c6 f1c4"),
            ("Ruy Lopez (White)", "e2e4 e7e5 g1f3 b8c6 f1b5"),
            ("Scotch Game (White)", "e2e4 e7e5 g1f3 b8c6 d2d4"),
            ("Sicilian Defense (Black)", "e2e4 c7c5"),
            ("French Defense (Black)", "e2e4 e7e6"),
            ("Caro-Kann Defense (Black)", "e2e4 c7c6"),
            ("Queen's Gambit (White)", "d2d4 d7d5 c2c4"),
            ("London System (White)", "d2d4 d7d5 c1f4"),
            ("King's Indian Defense (Black)", "d2d4 g8f6 c2c4 g7g6"),
        ];

        let mut launch: Option<(Color, bool)> = None;
        self.draw_screen_topbar(ctx, "play_setup_top", "Home  >  Play vs Engine", |_app, ui| {
            ui.label(
                RichText::new("Choose engine, hardware recommendation, and optional opening")
                    .small()
                    .color(TEXT_DIM),
            );
        });
        egui::CentralPanel::default()
            .frame(page_frame())
            .show(ctx, |ui| {
                let max_w = (ui.available_width() - 16.0).clamp(320.0, 680.0);
                ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                    ui.vertical_centered(|ui| {
                        ui.allocate_ui_with_layout(Vec2::new(max_w, 0.0), Layout::top_down(Align::LEFT), |ui| {
                            rukh::theme::card_frame().show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                // 0. Recommended Engine for this PC (card + hover description + download button below)
                                let (rec_name, rec_elo, rec_strength, rec_desc) = if self.hw.is_low_end() {
                                    (
                                        "Stockfish Lite / Rukh Lite",
                                        "~3200 / 1950",
                                        "Optimized for low-end CPUs",
                                        format!("Detected {} CPU cores. Best balance of speed and strength.", self.hw.logical_cores),
                                    )
                                } else if self.hw.logical_cores >= 8 {
                                    (
                                        "Stockfish Latest (AVX2)",
                                        "3550+",
                                        "World-champion NNUE calculation",
                                        format!("Detected {} CPU cores. Maximum tactical and endgame accuracy.", self.hw.logical_cores),
                                    )
                                } else {
                                    (
                                        "Stockfish Standard",
                                        "3500+",
                                        "Strong all-round NNUE engine",
                                        format!("Detected {} CPU cores. Great accuracy for mid-range PCs.", self.hw.logical_cores),
                                    )
                                };
                                ui.label(RichText::new("Recommended for Your PC").strong().color(ACCENT));
                                let rec_id = egui::Id::new("play_rec_eng_card_hov");
                                let rec_was_hov = ctx.data(|d| d.get_temp::<bool>(rec_id).unwrap_or(false));
                                let rec_slide_t = ctx.animate_bool_with_time(rec_id.with("slide"), rec_was_hov, 0.22);
                                let rec_resp = egui::Frame::new()
                                    .fill(if rec_was_hov { Color32::from_rgb(42, 54, 42) } else { Color32::from_rgb(32, 42, 32) })
                                    .stroke(Stroke::new(1.5_f32, ACCENT))
                                    .corner_radius(CornerRadius::same(rukh::theme::RADIUS_MD))
                                    .inner_margin(egui::Margin::symmetric(SPACE_MD as i8, SPACE_SM as i8))
                                    .show(ui, |ui| {
                                        ui.set_width(ui.available_width());
                                        ui.set_min_height(42.0);
                                        ui.set_max_height(42.0);
                                        ui.horizontal(|ui| {
                                            if let Some(tex) = self.menu_icons.stockfish.as_ref().or(self.app_icon_tex.as_ref()) {
                                                ui.image((tex.id(), Vec2::splat(36.0)));
                                            }
                                            ui.add_space(SPACE_SM);
                                            ui.vertical(|ui| {
                                                ui.label(RichText::new(rec_name).strong().size(16.0).color(Color32::WHITE));
                                                ui.label(RichText::new(format!("Est. Elo: {rec_elo}")).small().color(ACCENT));
                                            });
                                        });
                                    })
                                    .response
                                    .interact(Sense::hover());
                                if rec_slide_t > 0.02 {
                                    let cr = rec_resp.rect;
                                    let dw = (cr.width() * 0.56).clamp(180.0, 310.0);
                                    let shift = (1.0 - rec_slide_t) * 26.0;
                                    egui::Area::new(rec_id.with("float_desc"))
                                        .fixed_pos(egui::pos2(cr.right() - dw - 10.0 + shift, cr.top() + 5.0))
                                        .order(egui::Order::Foreground)
                                        .interactable(false)
                                        .show(ctx, |ui| {
                                            egui::Frame::new()
                                                .fill(Color32::from_rgba_unmultiplied(22, 24, 22, (240.0 * rec_slide_t) as u8))
                                                .stroke(Stroke::new(1.0_f32, ACCENT.gamma_multiply(rec_slide_t)))
                                                .corner_radius(CornerRadius::same(rukh::theme::RADIUS_SM))
                                                .inner_margin(egui::Margin::symmetric(SPACE_SM as i8, SPACE_XS as i8))
                                                .show(ui, |ui| {
                                                    ui.set_max_width(dw);
                                                    ui.vertical(|ui| {
                                                        ui.label(RichText::new(rec_strength).strong().small().color(ACCENT.gamma_multiply(rec_slide_t)));
                                                        ui.label(RichText::new(&rec_desc).small().color(Color32::WHITE.gamma_multiply(rec_slide_t)));
                                                    });
                                                });
                                        });
                                }
                                ctx.data_mut(|d| d.insert_temp(rec_id, rec_resp.hovered()));
                                ui.add_space(4.0);
                                ui.horizontal(|ui| {
                                    let already_dl = self.available_engines.iter().any(|e| {
                                        e.label().to_lowercase().contains("stockfish")
                                    });
                                    let busy = self.sf_dl_rx.is_some();
                                    let (btn_txt, btn_fill) = if already_dl {
                                        ("Already Downloaded", rukh::theme::DISABLED_BG)
                                    } else {
                                        ("Download Recommended Engine", ACCENT)
                                    };
                                    if ui
                                        .add_enabled(
                                            !busy && !already_dl,
                                            egui::Button::new(
                                                RichText::new(btn_txt)
                                                    .strong()
                                                    .color(if already_dl { rukh::theme::DISABLED_FG } else { Color32::WHITE }),
                                            )
                                            .fill(btn_fill),
                                        )
                                        .clicked()
                                    {
                                        if self.settings.allow_internet {
                                            self.start_stockfish_download();
                                        } else {
                                            self.set_toast(
                                                "Enable internet in Settings -> General to download engines.",
                                                true,
                                            );
                                        }
                                    }
                                    let more_id = egui::Id::new("play_show_more_engines");
                                    let mut show_more = ctx.data(|d| d.get_temp::<bool>(more_id).unwrap_or(false));
                                    let more_lbl = if show_more {
                                        "▲  Hide More Engines"
                                    } else {
                                        "▼  Show More Engines"
                                    };
                                    if ui.button(more_lbl).clicked() {
                                        show_more = !show_more;
                                        ctx.data_mut(|d| d.insert_temp(more_id, show_more));
                                    }
                                });
                                let more_id = egui::Id::new("play_show_more_engines");
                                if ctx.data(|d| d.get_temp::<bool>(more_id).unwrap_or(false)) {
                                    ui.add_space(SPACE_SM);
                                    ui.label(
                                        RichText::new(format!(
                                            "Compatible engines for your PC ({} CPU cores):",
                                            self.hw.logical_cores
                                        ))
                                        .small()
                                        .color(TEXT_DIM),
                                    );
                                    ui.add_space(SPACE_XS);
                                    egui::Frame::new()
                                        .stroke(Stroke::NONE)
                                        .inner_margin(egui::Margin { left: SPACE_SM as i8, right: 0, top: SPACE_XS as i8, bottom: SPACE_XS as i8 })
                                        .show(ui, |ui| {
                                            let line_top = ui.cursor().min;
                                            let inner_resp = ui.vertical(|ui| {
                                    for entry in stockfish_dl::ENGINE_CATALOG {
                                        if self.hw.is_low_end()
                                            && matches!(entry.id, "obsidian" | "clover" | "seer")
                                        {
                                            continue;
                                        }
                                        let installed = self.available_engines.iter().any(|e| {
                                            e.label().to_lowercase().contains(entry.id)
                                        });
                                        let cid = egui::Id::new(("play_cat_eng_hov", entry.id));
                                        let was_hov = ctx.data(|d| d.get_temp::<bool>(cid).unwrap_or(false));
                                        let slide_t = ctx.animate_bool_with_time(cid.with("slide"), was_hov, 0.22);
                                        let resp = egui::Frame::new()
                                            .fill(if was_hov { rukh::theme::CARD_HOVER } else { PANEL_BG_DARK })
                                            .stroke(Stroke::new(1.0_f32, if was_hov { ACCENT } else { rukh::theme::BORDER_SUBTLE }))
                                            .corner_radius(CornerRadius::same(rukh::theme::RADIUS_MD))
                                            .inner_margin(egui::Margin::symmetric(SPACE_MD as i8, SPACE_SM as i8))
                                            .show(ui, |ui| {
                                                ui.set_width(ui.available_width());
                                                ui.set_min_height(38.0);
                                                ui.set_max_height(38.0);
                                                ui.horizontal(|ui| {
                                                    draw_engine_avatar(
                                                        ui,
                                                        entry.id,
                                                        28.0,
                                                        self.menu_icons.stockfish.as_ref(),
                                                        self.app_icon_tex.as_ref(),
                                                    );
                                                    ui.add_space(SPACE_SM);
                                                    ui.vertical(|ui| {
                                                        ui.label(RichText::new(entry.name).strong().size(14.5).color(Color32::WHITE));
                                                        ui.label(
                                                            RichText::new(format!("Est. Elo: {}", catalog_est_elo(entry.id)))
                                                                .small()
                                                                .color(ACCENT),
                                                        );
                                                    });
                                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                                        let busy = self.sf_dl_rx.is_some();
                                                        let (lbl, fill) = if installed {
                                                            ("Already Downloaded", rukh::theme::DISABLED_BG)
                                                        } else {
                                                            ("Download", ACCENT)
                                                        };
                                                        if ui
                                                            .add_enabled(
                                                                !busy && !installed,
                                                                egui::Button::new(
                                                                    RichText::new(lbl).small().strong().color(
                                                                        if installed { rukh::theme::DISABLED_FG } else { Color32::WHITE },
                                                                    ),
                                                                )
                                                                .fill(fill),
                                                            )
                                                            .clicked()
                                                        {
                                                            if self.settings.allow_internet {
                                                                let hw_bg = self.hw.clone();
                                                                let dir_bg = self.engines_dir.clone();
                                                                let (tx, rx) = mpsc::channel();
                                                                std::thread::spawn(move || {
                                                                    let _ = tx.send(stockfish_dl::download_catalog_engine(entry, &dir_bg, &hw_bg));
                                                                });
                                                                self.sf_dl_rx = Some(rx);
                                                                self.sf_dl_status = Some(format!("Downloading {}...", entry.name));
                                                            } else {
                                                                self.set_toast("Enable internet in Settings -> General to download engines.", true);
                                                            }
                                                        }
                                                    });
                                                });
                                            })
                                            .response
                                            .interact(Sense::hover());
                                        if slide_t > 0.02 {
                                            let cr = resp.rect;
                                            let dw = (cr.width() * 0.50).clamp(170.0, 290.0);
                                            let shift = (1.0 - slide_t) * 24.0;
                                            egui::Area::new(cid.with("float_desc"))
                                                .fixed_pos(egui::pos2(cr.right() - dw - 140.0 + shift, cr.top() + 4.0))
                                                .order(egui::Order::Foreground)
                                                .interactable(false)
                                                .show(ctx, |ui| {
                                                    egui::Frame::new()
                                                        .fill(Color32::from_rgba_unmultiplied(22, 24, 22, (240.0 * slide_t) as u8))
                                                        .stroke(Stroke::new(1.0_f32, ACCENT.gamma_multiply(slide_t)))
                                                        .corner_radius(CornerRadius::same(rukh::theme::RADIUS_SM))
                                                        .inner_margin(egui::Margin::symmetric(SPACE_SM as i8, SPACE_XS as i8))
                                                        .show(ui, |ui| {
                                                            ui.set_max_width(dw);
                                                            ui.label(
                                                                RichText::new(entry.description)
                                                                    .small()
                                                                    .color(Color32::WHITE.gamma_multiply(slide_t)),
                                                            );
                                                        });
                                                });
                                        }
                                        ctx.data_mut(|d| d.insert_temp(cid, resp.hovered()));
                                        ui.add_space(4.0);
                                    }
                                            });
                                            let bar_x = line_top.x - 8.0;
                                            let bar_y0 = inner_resp.response.rect.top() + 2.0;
                                            let bar_y1 = inner_resp.response.rect.bottom() - 2.0;
                                            ui.painter().line_segment(
                                                [egui::pos2(bar_x, bar_y0), egui::pos2(bar_x, bar_y1)],
                                                Stroke::new(2.5_f32, ACCENT.gamma_multiply(0.75)),
                                            );
                                        });
                                }
                                if let Some(st) = &self.sf_dl_status {
                                    ui.label(RichText::new(st).small().color(ACCENT));
                                }
                                ui.separator();
                // 1. Engine selection & details
                ui.label(RichText::new("Engine").strong().color(Color32::WHITE));
                let mut picked = self.engine_choice.clone();
                let mut hovered_any: Option<EngineChoice> = None;
                for c in &self.available_engines {
                    let is_sel = *c == self.engine_choice;
                    let card_id = egui::Id::new(("play_eng_card_hov", c.label()));
                    let was_hov = ctx.data(|d| d.get_temp::<bool>(card_id).unwrap_or(false));
                    let slide_t = ctx.animate_bool_with_time(card_id.with("slide"), was_hov, 0.22);
                    let fill = if is_sel {
                        Color32::from_rgb(46, 56, 40)
                    } else if was_hov {
                        rukh::theme::CARD_HOVER
                    } else {
                        PANEL_BG_DARK
                    };
                    let stroke = if is_sel {
                        Stroke::new(1.5_f32, ACCENT)
                    } else if was_hov {
                        Stroke::new(1.0_f32, rukh::theme::BORDER_STRONG)
                    } else {
                        Stroke::new(1.0_f32, rukh::theme::BORDER_SUBTLE)
                    };
                    let resp = egui::Frame::new()
                        .fill(fill)
                        .stroke(stroke)
                        .corner_radius(CornerRadius::same(rukh::theme::RADIUS_MD))
                        .inner_margin(egui::Margin::symmetric(SPACE_MD as i8, SPACE_SM as i8))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.set_min_height(42.0);
                            ui.set_max_height(42.0);
                            ui.horizontal(|ui| {
                                let eid = match c {
                                    EngineChoice::Pro => "rukh_pro",
                                    EngineChoice::Lite => "rukh_lite",
                                    EngineChoice::Uci(p) => {
                                        let s = p.to_string_lossy().to_lowercase();
                                        if s.contains("stockfish") {
                                            "stockfish"
                                        } else if s.contains("berserk") {
                                            "berserk"
                                        } else if s.contains("koivisto") {
                                            "koivisto"
                                        } else if s.contains("rubichess") {
                                            "rubichess"
                                        } else if s.contains("ethereal") {
                                            "ethereal"
                                        } else if s.contains("weiss") {
                                            "weiss"
                                        } else if s.contains("igel") {
                                            "igel"
                                        } else if s.contains("seer") {
                                            "seer"
                                        } else if s.contains("clover") {
                                            "clover"
                                        } else if s.contains("obsidian") {
                                            "obsidian"
                                        } else {
                                            "uci"
                                        }
                                    }
                                };
                                draw_engine_avatar(
                                    ui,
                                    eid,
                                    36.0,
                                    self.menu_icons.stockfish.as_ref(),
                                    self.app_icon_tex.as_ref(),
                                );
                                ui.add_space(SPACE_SM);
                                ui.vertical(|ui| {
                                    ui.label(
                                        RichText::new(c.label())
                                            .strong()
                                            .size(16.0)
                                            .color(Color32::WHITE),
                                    );
                                    ui.label(
                                        RichText::new(format!("Est. Elo: {}", engine_est_elo(c)))
                                            .small()
                                            .color(if is_sel { ACCENT } else { TEXT_DIM }),
                                    );
                                });
                            });
                        })
                        .response
                        .interact(Sense::click());
                    if slide_t > 0.02 {
                        let card_rect = resp.rect;
                        let desc_w = (card_rect.width() * 0.56).clamp(180.0, 310.0);
                        let shift = (1.0 - slide_t) * 26.0;
                        let pop_x = card_rect.right() - desc_w - 10.0 + shift;
                        let pop_y = card_rect.top() + 5.0;
                        egui::Area::new(card_id.with("float_desc"))
                            .fixed_pos(egui::pos2(pop_x, pop_y))
                            .order(egui::Order::Foreground)
                            .interactable(false)
                            .show(ctx, |ui| {
                                egui::Frame::new()
                                    .fill(Color32::from_rgba_unmultiplied(
                                        22,
                                        24,
                                        22,
                                        (240.0 * slide_t) as u8,
                                    ))
                                    .stroke(Stroke::new(1.0_f32, ACCENT.gamma_multiply(slide_t)))
                                    .corner_radius(CornerRadius::same(rukh::theme::RADIUS_SM))
                                    .inner_margin(egui::Margin::symmetric(SPACE_SM as i8, SPACE_XS as i8))
                                    .show(ui, |ui| {
                                        ui.set_max_width(desc_w);
                                        let strength = match c {
                                            EngineChoice::Pro => "Fast built-in tactics & endgame",
                                            EngineChoice::Lite => "Ultra-light, great for quick games",
                                            EngineChoice::Uci(p)
                                                if p.to_string_lossy()
                                                    .to_lowercase()
                                                    .contains("stockfish") =>
                                            {
                                                "World-champion NNUE calculation"
                                            }
                                            EngineChoice::Uci(_) => "Custom UCI engine",
                                        };
                                        ui.vertical(|ui| {
                                            ui.label(
                                                RichText::new(strength)
                                                    .strong()
                                                    .small()
                                                    .color(ACCENT.gamma_multiply(slide_t)),
                                            );
                                            ui.label(
                                                RichText::new(stockfish_dl::engine_description(c))
                                                    .small()
                                                    .color(Color32::WHITE.gamma_multiply(slide_t)),
                                            );
                                        });
                                    });
                            });
                    }
                    let is_hov = resp.hovered();
                    ctx.data_mut(|d| d.insert_temp(card_id, is_hov));
                    if is_hov {
                        ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                        hovered_any = Some(c.clone());
                    }
                    if resp.clicked() {
                        picked = c.clone();
                    }
                    ui.add_space(SPACE_SM);
                }
                let _ = hovered_any;
                if picked != self.engine_choice {
                    self.switch_engine(picked);
                }

                ui.add_space(4.0);
                ui.add(
                    egui::Slider::new(&mut self.play_engine_depth, 2..=18)
                        .text("Engine depth"),
                );

                // 3. Forced opening selection
                ui.separator();
                ui.label(RichText::new("Forced Opening").strong().color(Color32::WHITE));
                let cur_op = PLAY_OPENINGS
                    .get(self.play_opening_idx)
                    .map(|(n, _)| *n)
                    .unwrap_or("None (Free Play)");
                egui::ComboBox::from_id_salt("play_setup_opening_box")
                    .width(280.0)
                    .selected_text(cur_op)
                    .show_ui(ui, |ui| {
                        for (i, (name, _)) in PLAY_OPENINGS.iter().enumerate() {
                            ui.selectable_value(&mut self.play_opening_idx, i, *name);
                        }
                    });

                // 4. Launch buttons
                ui.add_space(SPACE_MD);
                ui.horizontal(|ui| {
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new("Train as White").strong().color(Color32::WHITE),
                            )
                            .fill(ACCENT)
                            .min_size(Vec2::new(128.0, BTN_MD)),
                        )
                        .clicked()
                    {
                        launch = Some((Color::White, true));
                    }
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new("Train as Black").strong().color(Color32::WHITE),
                            )
                            .fill(Color32::from_rgb(56, 62, 72))
                            .min_size(Vec2::new(128.0, BTN_MD)),
                        )
                        .clicked()
                    {
                        launch = Some((Color::Black, true));
                    }
                });
                            });
                        });
                    });
                });
            });

        if let Some((side, smart)) = launch {
            self.show_play_setup = false;
            self.reset_workspace_modes();
            self.play_vs_engine = Some(side);
            self.set_analysis_mode(smart);
            self.show_best_arrow = smart;
            let mut g = GameRecord::default();
            if let Some((_, uci_seq)) = PLAY_OPENINGS.get(self.play_opening_idx) {
                for tok in uci_seq.split_whitespace() {
                    if let Ok(uci) = tok.parse::<shakmaty::uci::UciMove>() {
                        if let Some(pos) = g.positions.last() {
                            if let Ok(m) = uci.to_move(pos) {
                                g.push_move(m);
                            }
                        }
                    }
                }
            }
            let has_opening = !g.is_empty();
            self.load_game(g);
            self.ply = 0;
            self.tree.goto_mainline_ply(0);
            self.flipped = side == Color::Black;
            if has_opening {
                let now = ctx.input(|i| i.time);
                self.replay_playing = true;
                self.replay_speed = 1.0_f32 / 0.75_f32;
                self.replay_next_at = Some(now + 0.75);
                self.replay_step_start = Some(now);
            } else {
                self.maybe_trigger_engine_move();
            }
            self.go_to_screen(Screen::Workspace);
        }
    }

    pub(super) fn draw_shortcuts_modal(&mut self, ctx: &egui::Context) {
        let mut open = self.show_shortcuts;
        let bounds = ctx.screen_rect().shrink(20.0);
        egui::Window::new("Keyboard Shortcuts")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .constrain_to(bounds)
            .default_width(bounds.width().min(540.0))
            .max_width(bounds.width().min(580.0))
            .max_height(bounds.height().min(560.0))
            .show(ctx, |ui| {
                ScrollArea::vertical()
                    .max_height((bounds.height() - 90.0).clamp(180.0, 460.0))
                    .show(ui, |ui| {
                        let shortcuts = [
                            ("F1", "Toggle keyboard shortcuts"),
                            ("Esc", "Close open modal"),
                            ("Alt + 1..7", "Switch screens (Home, Review, Board, Training, Batch, Journey, Clips)"),
                            ("Ctrl + O", "Open Import dialog"),
                            ("Ctrl + H", "Open History dialog"),
                            ("Ctrl + N", "New free board"),
                            ("Ctrl + Shift + C", "Copy current position FEN"),
                            ("Ctrl + Z", "Undo (Free board, Custom line, Position Editor)"),
                            ("Ctrl + Y / Ctrl + Shift + Z", "Redo (Free board, Position Editor)"),
                            ("Left / Right", "Previous / Next move"),
                            ("Home / End", "Jump to start / end of game"),
                            ("F", "Flip board"),
                            ("Space", "Toggle live engine analysis"),
                            ("R", "Start or cancel full game review"),
                            ("I", "Toggle Import dialog"),
                            ("T", "Toggle threat arrow"),
                            ("H", "Toggle control heatmap"),
                            ("M", "Mute / unmute sound"),
                            ("F8 / Alt + F5", "Open Review mode instantly"),
                            ("Mouse Side Back / Fwd", "Navigate screen history"),
                        ];
                        egui::Grid::new("rukh_shortcuts_grid")
                            .num_columns(2)
                            .spacing([SPACE_XL, SPACE_SM])
                            .striped(true)
                            .show(ui, |ui| {
                                for (key, desc) in shortcuts {
                                    ui.label(RichText::new(key).strong().monospace().color(ACCENT));
                                    ui.label(RichText::new(desc).color(Color32::WHITE));
                                    ui.end_row();
                                }
                            });
                    });
            });
        if !open {
            self.show_shortcuts = false;
        }
    }
}

fn catalog_est_elo(id: &str) -> &'static str {
    match id {
        "stockfish" => "3550+",
        "berserk" => "3500+",
        "obsidian" => "3520+",
        "clover" => "3480+",
        "viridithas" => "3460+",
        "koivisto" => "3420+",
        "seer" => "3410+",
        "rubichess" => "3380+",
        "ethereal" => "3350+",
        "igel" => "3320+",
        "zahak" => "3280+",
        "weiss" => "3200+",
        "patricia" => "3150+",
        "rodent" => "2850–3000",
        _ => "2800+",
    }
}

pub(super) fn draw_engine_avatar(
    ui: &mut egui::Ui,
    id: &str,
    size: f32,
    stockfish_tex: Option<&egui::TextureHandle>,
    app_tex: Option<&egui::TextureHandle>,
) {
    if id == "stockfish" {
        if let Some(tex) = stockfish_tex {
            ui.image((tex.id(), Vec2::splat(size)));
            return;
        }
    } else if id == "rukh_pro" || id == "rukh_lite" {
        if let Some(tex) = app_tex {
            ui.image((tex.id(), Vec2::splat(size)));
            return;
        }
    }
    let png_bytes: Option<&'static [u8]> = match id {
        "berserk" => Some(include_bytes!("../../assets/engines/berserk.png")),
        "koivisto" => Some(include_bytes!("../../assets/engines/koivisto.png")),
        "rubichess" => Some(include_bytes!("../../assets/engines/rubichess.png")),
        "ethereal" => Some(include_bytes!("../../assets/engines/ethereal.png")),
        "weiss" => Some(include_bytes!("../../assets/engines/weiss.png")),
        "igel" => Some(include_bytes!("../../assets/engines/igel.png")),
        "seer" => Some(include_bytes!("../../assets/engines/seer.png")),
        "clover" => Some(include_bytes!("../../assets/engines/clover.png")),
        "obsidian" => Some(include_bytes!("../../assets/engines/obsidian.png")),
        "patricia" => Some(include_bytes!("../../assets/engines/patricia.png")),
        "rodent" => Some(include_bytes!("../../assets/engines/rodent.png")),
        "zahak" => Some(include_bytes!("../../assets/engines/zahak.png")),
        "viridithas" => Some(include_bytes!("../../assets/engines/viridithas.png")),
        _ => None,
    };
    if let Some(bytes) = png_bytes {
        let tex_id = egui::Id::new(("engine_avatar_tex", id));
        let cached: Option<egui::TextureHandle> = ui.ctx().data(|d| d.get_temp(tex_id));
        let handle = match cached {
            Some(h) => Some(h),
            None => {
                if let Ok(dyn_img) = image::load_from_memory(bytes) {
                    let rgba = dyn_img.to_rgba8();
                    let sz = [rgba.width() as usize, rgba.height() as usize];
                    let img = egui::ColorImage::from_rgba_unmultiplied(sz, rgba.as_raw());
                    let h = ui.ctx().load_texture(
                        format!("eng-avatar-{id}"),
                        img,
                        egui::TextureOptions::LINEAR,
                    );
                    ui.ctx().data_mut(|d| d.insert_temp(tex_id, h.clone()));
                    Some(h)
                } else {
                    None
                }
            }
        };
        if let Some(tex) = handle {
            ui.image((tex.id(), Vec2::splat(size)));
            return;
        }
    }
    let (label, bg) = match id {
        "berserk" => ("B", Color32::from_rgb(186, 62, 54)),
        "koivisto" => ("K", Color32::from_rgb(56, 118, 186)),
        "rubichess" => ("R", Color32::from_rgb(168, 48, 86)),
        "ethereal" => ("E", Color32::from_rgb(82, 138, 128)),
        "weiss" => ("W", Color32::from_rgb(112, 118, 132)),
        "igel" => ("I", Color32::from_rgb(186, 126, 46)),
        "seer" => ("S", Color32::from_rgb(118, 82, 178)),
        "clover" => ("C", Color32::from_rgb(68, 158, 84)),
        "obsidian" => ("O", Color32::from_rgb(52, 58, 72)),
        "patricia" => ("P", Color32::from_rgb(208, 72, 96)),
        "rodent" => ("R", Color32::from_rgb(176, 118, 52)),
        "zahak" => ("Z", Color32::from_rgb(52, 152, 178)),
        "viridithas" => ("V", Color32::from_rgb(76, 168, 108)),
        _ => ("U", Color32::from_rgb(76, 82, 92)),
    };
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    let p = ui.painter();
    p.circle_filled(rect.center(), size * 0.48, bg);
    p.circle_stroke(rect.center(), size * 0.48, Stroke::new(1.2_f32, Color32::from_white_alpha(120)));
    p.text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        label,
        egui::FontId::proportional((size * 0.50).max(11.0)),
        Color32::WHITE,
    );
}
