//! Workspace panels for:
//! - MultiPV (#1) with hover arrow preview
//! - Dual Engine Comparison (#5)
//! - Syzygy Tablebase (#3)
//! - Full Variation Tree (#2)
//! - What-If Time Machine (#C34)

use super::{format_pv, RukhApp};
use eframe::egui::{self, Color32, CornerRadius, RichText, ScrollArea, Sense, Ui};
use rukh::engine::hash_position;
use rukh::tablebase::{can_probe, spawn_tablebase_probe};
use rukh::theme::{ACCENT, PANEL_BG_DARK, RADIUS_MD, RADIUS_SM, SPACE_SM, SPACE_XS, TEXT_DIM};
use shakmaty::uci::UciMove;
use shakmaty::{Color, Move, Position};

impl RukhApp {
    pub(super) fn trigger_compare_live(&mut self) {
        if !self.compare_enabled {
            if let Some(w) = &mut self.compare_live {
                w.release();
            }
            return;
        }
        if self.compare_live.is_none() {
            let opts = self.uci_opts_for(&self.compare_choice.clone(), 1, 64);
            self.compare_live = Some(rukh::engine::jobs::LiveWorker::spawn_with_options(
                self.compare_choice.clone(),
                opts,
            ));
            self.compare_engine_name = self.compare_choice.label();
        }
        self.compare_lines.clear();
        self.compare_depth = 0;
        self.compare_nps = 0;
        let pos = self.active_pos().clone();
        let hist = self.active_history();
        if let Some(w) = &mut self.compare_live {
            let cmp_depth = if self.hw.is_low_end() { 14 } else { 18 };
            let cmp_ms = if self.hw.is_low_end() { 2000 } else { 2500 };
            w.analyze(
                &pos,
                hist,
                rukh::engine::Limits::depth(cmp_depth).with_movetime(cmp_ms),
                self.multipv.min(3),
            );
        }
    }

    pub(super) fn switch_compare_engine(&mut self, choice: rukh::engine::EngineChoice) {
        self.compare_choice = choice.clone();
        self.compare_engine_name = choice.label();
        let opts = self.uci_opts_for(&choice, 1, 64);
        self.compare_live = Some(rukh::engine::jobs::LiveWorker::spawn_with_options(choice, opts));
        self.trigger_compare_live();
    }

    pub(super) fn maybe_trigger_tablebase(&mut self) {
        if !self.settings.allow_internet || !self.settings.syzygy_online {
            return;
        }
        let pos = self.active_pos().clone();
        if !can_probe(&pos) {
            return;
        }
        let h = hash_position(&pos);
        if self.tb_cache.as_ref().map(|t| t.hash == h).unwrap_or(false) {
            return;
        }
        if self.tb_last_requested == Some(h) && self.tb_rx.is_some() {
            return;
        }
        self.tb_last_requested = Some(h);
        self.tb_rx = Some(spawn_tablebase_probe(pos, h));
    }

    pub(super) fn start_time_machine_from(&mut self, from_ply: usize) {
        if self.game.is_empty() {
            return;
        }
        let ply = from_ply.min(self.game.len());
        self.time_machine_backup = Some((
            self.game.clone(),
            self.review.clone(),
            self.ply,
            self.review_engine_label.clone(),
        ));
        let mut branch = self.game.clone();
        branch.truncate(ply);
        branch.source = rukh::game::GameSource::Free;
        let opp_col = branch.positions[ply].turn();
        self.engine_match = None;
        self.replay_playing = false;
        self.replay_next_at = None;
        self.replay_step_start = None;
        self.show_game_over = false;
        self.manual_outcome = None;
        self.compare_enabled = false;
        if let Some(w) = &mut self.compare_live {
            w.stop();
        }
        self.play_vs_engine = Some(opp_col);
        self.set_analysis_mode(false);
        self.load_game_keeping_tm(branch);
        self.goto_ply(ply);
        self.flipped = opp_col == Color::Black;
        self.set_toast("Time Machine active: replay from this turning point!", false);
    }

    pub(super) fn exit_time_machine(&mut self) {
        if let Some((orig_g, orig_rev, orig_ply, orig_lbl)) = self.time_machine_backup.take() {
            if let Some(r) = self.review_runner.take() {
                r.cancel();
            }
            if let Some(w) = &mut self.compare_live {
                w.stop();
            }
            self.compare_enabled = false;
            self.play_vs_engine = None;
            self.engine_match = None;
            self.show_game_over = false;
            self.manual_outcome = None;
            self.replay_playing = false;
            self.replay_next_at = None;
            self.replay_step_start = None;
            self.cancel_engine_move();
            self.game = orig_g;
            self.tree = rukh::tree::MoveTree::from_game(&self.game);
            self.review = orig_rev;
            self.review_engine_label = orig_lbl;
            self.ply = orig_ply.min(self.game.len());
            self.tree.goto_mainline_ply(self.ply);
            self.explore = None;
            self.explore_review = None;
            self.board_state.reset_selection();
            self.board_state.clear_annotations();
            self.trigger_live();
            self.set_toast("Returned to original review.", false);
        }
    }

    pub(super) fn draw_multipv_and_compare_box(&mut self, ui: &mut Ui) {
        if !self.live_enabled {
            return;
        }
        self.hover_pv_arrow = None;
        egui::Frame::new()
            .fill(PANEL_BG_DARK)
            .corner_radius(CornerRadius::same(RADIUS_MD))
            .inner_margin(SPACE_SM)
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    let d = self.live_depth;
                    let knps = self.live_nps / 1000;
                    ui.label(RichText::new(format!("Depth {d} | {knps} kN/s")).small().color(TEXT_DIM));
                    ui.separator();
                    ui.label(RichText::new("PV:").small().color(TEXT_DIM));
                    for n in 1..=5usize {
                        if ui.selectable_label(self.multipv == n, n.to_string()).clicked() {
                            self.multipv = n;
                            self.settings.multipv = n;
                            self.settings.save();
                            self.trigger_live();
                            if self.compare_enabled {
                                self.trigger_compare_live();
                            }
                        }
                    }
                    if self.explore.is_some() {
                        if ui.small_button("Back to game").clicked() {
                            self.explore = None;
                            self.tree.goto_mainline_ply(self.ply);
                            self.trigger_live();
                        }
                    }
                });
                if self.live_lines.is_empty() {
                    ui.label(RichText::new("Calculating...").small().color(TEXT_DIM));
                } else {
                    let base_pos = self.active_pos().clone();
                    let mut play_pv_move: Option<Move> = None;
                    for (i, line) in self.live_lines.iter().take(self.multipv).enumerate() {
                        let ws = line.score.for_white(base_pos.turn() == Color::White);
                        let line_str = format_pv(&base_pos, &line.pv, 7);
                        ui.horizontal(|ui| {
                            let badge_col = if ws.to_cp() >= 0 {
                                Color32::from_rgb(230, 230, 225)
                            } else {
                                Color32::from_rgb(55, 55, 55)
                            };
                            let fg = if ws.to_cp() >= 0 { Color32::BLACK } else { Color32::WHITE };
                            egui::Frame::new()
                                .fill(badge_col)
                                .corner_radius(CornerRadius::same(RADIUS_SM))
                                .inner_margin(egui::Margin::symmetric(SPACE_XS as i8, 2))
                                .show(ui, |ui| {
                                    ui.label(RichText::new(format!("#{} {}", i + 1, ws.display())).strong().size(11.0).color(fg));
                                });
                            let resp = ui.add(
                                egui::Label::new(RichText::new(&line_str).size(12.0))
                                    .sense(Sense::click())
                                    .truncate(),
                            );
                            if resp.hovered() {
                                if let Some(m) = line.pv.first() {
                                    self.hover_pv_arrow = Some(rukh::game::move_squares(m));
                                }
                            }
                            if resp.clicked() {
                                if let Some(m) = line.pv.first() {
                                    play_pv_move = Some(m.clone());
                                }
                            }
                        });
                    }
                    if let Some(m) = play_pv_move {
                        self.play_user_move(m);
                    }
                }

                // Dual Engine Comparison row (#5)
                ui.add_space(SPACE_XS);
                let cmp_cb_w = (ui.available_width() - 130.0).clamp(110.0, 180.0);
                ui.horizontal_wrapped(|ui| {
                    if ui.checkbox(&mut self.compare_enabled, "Compare 2nd Engine").changed() {
                        self.trigger_compare_live();
                    }
                    if self.compare_enabled {
                        let mut picked = self.compare_choice.clone();
                        egui::ComboBox::from_id_salt("cmp_eng_box")
                            .width(cmp_cb_w)
                            .selected_text(picked.label())
                            .show_ui(ui, |ui| {
                                for c in &self.available_engines {
                                    ui.selectable_value(&mut picked, c.clone(), c.label());
                                }
                            });
                        if picked != self.compare_choice {
                            self.switch_compare_engine(picked);
                        }
                    }
                });
                if self.compare_enabled {
                    let base_pos = self.active_pos().clone();
                    if let Some(l) = self.compare_lines.first() {
                        let ws = l.score.for_white(base_pos.turn() == Color::White);
                        let delta_txt = if let Some(l1) = self.live_lines.first() {
                            let s1 = l1.score.for_white(base_pos.turn() == Color::White).to_cp();
                            let d = (ws.to_cp() - s1) as f32 / 100.0;
                            format!(" (Δ {d:+.2})")
                        } else {
                            String::new()
                        };
                        ui.horizontal(|ui| {
                            egui::Frame::new()
                                .fill(Color32::from_rgb(40, 95, 130))
                                .corner_radius(CornerRadius::same(RADIUS_SM))
                                .inner_margin(egui::Margin::symmetric(SPACE_XS as i8, 2))
                                .show(ui, |ui| {
                                    ui.label(
                                        RichText::new(format!("{} {}{}", self.compare_engine_name, ws.display(), delta_txt))
                                            .strong()
                                            .size(11.0)
                                            .color(Color32::WHITE),
                                    );
                                });
                            ui.add(
                                egui::Label::new(
                                    RichText::new(format_pv(&base_pos, &l.pv, 5))
                                        .small()
                                        .color(Color32::from_rgb(160, 215, 240)),
                                )
                                .truncate(),
                            );
                        });
                    } else {
                        ui.label(RichText::new("Comparing...").small().color(TEXT_DIM));
                    }
                }
            });
    }

    pub(super) fn draw_tablebase_box(&mut self, ui: &mut Ui) {
        if !self.settings.allow_internet || !self.settings.syzygy_online || !can_probe(self.active_pos()) {
            return;
        }
        let h = hash_position(self.active_pos());
        self.maybe_trigger_tablebase();
        let tb = self.tb_cache.as_ref().filter(|t| t.hash == h).cloned();
        egui::Frame::new()
            .fill(PANEL_BG_DARK)
            .corner_radius(CornerRadius::same(RADIUS_MD))
            .inner_margin(SPACE_SM)
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new("Syzygy Tablebase").strong().size(12.5).color(Color32::from_rgb(110, 195, 240)));
                    if let Some(ref info) = tb {
                        let extra = info
                            .dtz
                            .map(|d| format!(" | DTZ {d}"))
                            .or_else(|| info.dtm.map(|d| format!(" | DTM {d}")))
                            .unwrap_or_default();
                        ui.label(RichText::new(format!("{}{extra}", info.category)).small().color(Color32::WHITE));
                    } else {
                        ui.label(RichText::new("Querying...").small().color(TEXT_DIM));
                    }
                });
                if let Some(ref info) = tb {
                    let mut play_tb: Option<Move> = None;
                    let pos = self.active_pos().clone();
                    ui.horizontal_wrapped(|ui| {
                        for m in info.moves.iter().take(6) {
                            let tag = if m.category.contains("win") {
                                ACCENT
                            } else if m.category.contains("draw") {
                                Color32::from_rgb(200, 190, 120)
                            } else {
                                Color32::from_rgb(220, 95, 85)
                            };
                            if ui
                                .small_button(RichText::new(format!("{} ({})", m.san, m.category)).color(tag))
                                .clicked()
                            {
                                if let Ok(u) = UciMove::from_ascii(m.uci.as_bytes()) {
                                    if let Ok(mv) = u.to_move(&pos) {
                                        play_tb = Some(mv);
                                    }
                                }
                            }
                        }
                    });
                    if let Some(mv) = play_tb {
                        self.play_user_move(mv);
                    }
                }
            });
        ui.add_space(SPACE_XS);
    }

    pub(super) fn draw_variation_tree_panel(&mut self, ui: &mut Ui) {
        if !self.tree.has_any_variation() {
            return;
        }
        let cur_id = self.tree.current;
        let on_main = self.tree.is_on_mainline(cur_id);
        let mut jump_node: Option<usize> = None;
        let mut promote_id: Option<usize> = None;
        let mut delete_id: Option<usize> = None;
        let mut copy_pgn = false;

        egui::Frame::new()
            .fill(PANEL_BG_DARK)
            .corner_radius(CornerRadius::same(RADIUS_MD))
            .inner_margin(SPACE_SM)
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new("Variation Tree").strong().size(12.0).color(ACCENT));
                    if !on_main {
                        if ui.small_button("Promote to Mainline").clicked() {
                            promote_id = Some(cur_id);
                        }
                        if ui.small_button("Delete Variation").clicked() {
                            delete_id = Some(cur_id);
                        }
                    }
                    if ui.small_button("Copy PGN+Vars").clicked() {
                        copy_pgn = true;
                    }
                });
                let mut rows: Vec<(usize, usize, String)> = Vec::new();
                collect_branch_rows(&self.tree, 0, 0, &mut rows);
                if !rows.is_empty() {
                    ScrollArea::vertical().max_height(130.0).show(ui, |ui| {
                        for (nid, depth, text) in rows {
                            ui.horizontal(|ui| {
                                ui.add_space((depth * 16) as f32);
                                let sel = nid == cur_id;
                                if ui.selectable_label(sel, RichText::new(text).small()).clicked() {
                                    jump_node = Some(nid);
                                }
                            });
                        }
                    });
                }
            });
        ui.add_space(SPACE_XS);

        if copy_pgn {
            let pgn = self.tree.to_pgn_with_variations();
            ui.ctx().copy_text(pgn);
            self.set_toast("PGN with variations copied!", false);
        }
        if let Some(pid) = promote_id {
            self.tree.promote_variation(pid);
            let new_g = self.tree.mainline_to_game();
            let target_ply = self.tree.current_node().ply;
            self.game = new_g;
            self.ply = target_ply.min(self.game.len());
            self.explore = None;
            self.explore_review = None;
            self.review = rukh::review::GameReview::empty(self.game.len());
            self.review.recompute_with_config(&self.game, &self.book, &self.settings.classification);
            self.trigger_live();
        }
        if let Some(did) = delete_id {
            self.tree.delete_variation(did);
            self.explore = None;
            self.explore_review = None;
            let cur = self.tree.current;
            if self.tree.is_on_mainline(cur) {
                let p = self.tree.current_node().ply;
                self.goto_ply(p);
            } else {
                self.jump_to_tree_node(cur);
            }
        }
        if let Some(nid) = jump_node {
            self.jump_to_tree_node(nid);
        }
    }

    pub(super) fn jump_to_tree_node(&mut self, nid: usize) {
        self.tree.goto_node(nid);
        if self.tree.is_on_mainline(nid) {
            let p = self.tree.current_node().ply;
            self.goto_ply(p);
        } else {
            let path = self.tree.path_to(nid);
            let mut g = rukh::game::GameRecord::new_free(self.tree.nodes[0].pos.clone());
            g.headers = self.tree.headers.clone();
            g.source = self.tree.source.clone();
            for &id in path.iter().skip(1) {
                if let Some(mv) = self.tree.nodes[id].mv.clone() {
                    g.push_move(mv);
                }
            }
            let eply = g.len();
            self.explore = Some((eply, g));
            self.board_state.reset_selection();
            self.trigger_live();
        }
    }
}

fn collect_branch_rows(tree: &rukh::tree::MoveTree, parent_id: usize, depth: usize, out: &mut Vec<(usize, usize, String)>) {
    let ch = &tree.nodes[parent_id].children;
    if ch.is_empty() {
        return;
    }
    if ch.len() > 1 {
        for &alt_id in ch.iter().skip(1) {
            let mut line = String::new();
            let mut cur = alt_id;
            for step in 0..8 {
                let n = &tree.nodes[cur];
                if step == 0 {
                    let mv_no = (n.ply + 1) / 2;
                    line.push_str(&format!("{mv_no}. "));
                } else {
                    line.push(' ');
                }
                line.push_str(&n.san);
                if let Some(&next) = n.children.first() {
                    cur = next;
                } else {
                    break;
                }
            }
            out.push((alt_id, depth, format!("↳ {line}")));
            collect_branch_rows(tree, alt_id, depth + 1, out);
        }
    }
    collect_branch_rows(tree, ch[0], depth, out);
}
