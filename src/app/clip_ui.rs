//! Brilliant Clip Studio screen (Creative #41): side feature accessible from
//! the Home menu and Review tab to export animated GIF / optional MP4 clips.

use super::{RukhApp, Screen};
use eframe::egui::{self, Color32, CornerRadius, Pos2, RichText, ScrollArea, Vec2};
use rukh::clip_maker::{ffmpeg_available, render_clip_gif, ClipAspect, ClipConfig};
use rukh::game::{move_squares, GameRecord, GameSource};
use rukh::i18n::{shape_if_ar, tr};
use rukh::pgn::parse_pgn;
use rukh::review::MoveClass;
use rukh::theme::{
    page_frame, theme_by_name_with_plugins, ACCENT, BTN_MD, PANEL_BG, RADIUS_MD, SPACE_LG,
    SPACE_SM, SPACE_XL, SPACE_XS, TEXT_DIM,
};
use shakmaty::{File, Position, Rank, Square};
use std::sync::mpsc;

impl RukhApp {
    pub(super) fn draw_clip_studio_screen(&mut self, ctx: &egui::Context) {
        let lang = self.settings.language;

        if let Some(rx) = &self.clip_rx {
            match rx.try_recv() {
                Ok(res) => {
                    self.clip_rx = None;
                    match res {
                        Ok(p) => {
                            self.clip_last_path = Some(p.display().to_string());
                            let msg = format!("Clip saved: {}", p.display());
                            self.clip_status = Some(msg.clone());
                            self.set_toast(msg, false);
                        }
                        Err(e) => {
                            let msg = format!("Export failed: {e}");
                            self.clip_status = Some(msg.clone());
                            self.set_toast(msg, true);
                        }
                    }
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.clip_rx = None;
                    let msg = "Clip export thread disconnected unexpectedly.".to_string();
                    self.clip_status = Some(msg.clone());
                    self.set_toast(msg, true);
                }
                Err(mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint_after(std::time::Duration::from_millis(80));
                }
            }
        }

        let title = tr(lang, "clip_studio");
        self.draw_screen_topbar(ctx, "clip_top", &title, |app, ui| {
            if !app.game.is_empty() && ui.button("Back to Board").clicked() {
                app.go_to_screen(Screen::Workspace);
            }
            ui.label(RichText::new("(GIF / MP4 export)").small().color(TEXT_DIM));
        });

        egui::CentralPanel::default()
            .frame(page_frame())
            .show(ctx, |ui| {
                let source_pgn = if !self.clip_pgn.trim().is_empty() {
                    self.clip_pgn.clone()
                } else if !self.game.is_empty() {
                    self.game.to_pgn()
                } else {
                    String::new()
                };

                let parsed_game = parse_pgn(&source_pgn)
                    .first()
                    .and_then(|pg| GameRecord::from_pgn(pg, GameSource::Pgn).ok());

                let avail = ui.available_size();
                let card_min_h = (avail.y - 8.0).max(320.0);

                ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                    ui.columns(2, |cols| {
                        // Left column: live animated board preview.
                        let ui = &mut cols[0];
                        egui::Frame::new()
                            .fill(PANEL_BG)
                            .corner_radius(CornerRadius::same(RADIUS_MD))
                            .inner_margin(SPACE_LG)
                            .show(ui, |ui| {
                                ui.set_min_height(card_min_h - 28.0);
                                ui.horizontal_wrapped(|ui| {
                                    ui.label(RichText::new("Clip Preview").strong().size(15.0));
                                    ui.label(
                                        RichText::new(format!("• {}", self.clip_aspect.label()))
                                            .small()
                                            .color(ACCENT),
                                    );
                                });
                                ui.add_space(SPACE_SM);
                                if let Some(ref g) = parsed_game {
                                    let start = self.clip_focus_ply.saturating_sub(self.clip_before);
                                    let end = (self.clip_focus_ply + self.clip_after).min(g.len());
                                    let span = (end.saturating_sub(start) + 1).max(1);
                                    let t = ctx.input(|i| i.time);
                                    let step_s = (self.clip_delay_ms as f64 / 1000.0).max(0.25);
                                    let frame_idx = ((t / step_s) as usize) % span;
                                    let show_ply = (start + frame_idx).min(g.len());
                                    ctx.request_repaint_after(std::time::Duration::from_millis(200));

                                    let max_w = (ui.available_width() - 8.0).max(200.0);
                                    let max_h = (avail.y - 140.0).max(200.0);
                                    let board_px = (max_w.min(max_h) / 8.0).floor().clamp(25.0, 56.0) * 8.0;
                                    let sq_sz = board_px / 8.0;
                                    self.atlas.prepare(ctx, sq_sz * 0.92 * ctx.pixels_per_point());

                                    ui.vertical_centered(|ui| {
                                        let (rect, _) = ui.allocate_exact_size(Vec2::splat(board_px), egui::Sense::hover());
                                        let p = ui.painter_at(rect);
                                        let theme = theme_by_name_with_plugins(&self.settings.theme_name, &self.plugins.themes);
                                        let last_mv = (show_ply > 0).then(|| move_squares(&g.moves[show_ply - 1]));

                                        for r in 0..8u32 {
                                            for f in 0..8u32 {
                                                let sq = Square::from_coords(File::new(f), Rank::new(r));
                                                let col = if self.clip_flipped { 7.0 - f as f32 } else { f as f32 };
                                                let row = if self.clip_flipped { r as f32 } else { 7.0 - r as f32 };
                                                let sr = egui::Rect::from_min_size(
                                                    Pos2::new(rect.left() + col * sq_sz, rect.top() + row * sq_sz),
                                                    Vec2::splat(sq_sz),
                                                );
                                                let is_last = last_mv.map(|(a, b)| a == sq || b == sq).unwrap_or(false);
                                                let c = match (sq.is_light(), is_last) {
                                                    (true, false) => theme.light,
                                                    (false, false) => theme.dark,
                                                    (true, true) => theme.last_move_light,
                                                    (false, true) => theme.last_move_dark,
                                                };
                                                p.rect_filled(sr, 0.0, c);
                                                if let Some(piece) = g.positions[show_ply].board().piece_at(sq) {
                                                    if let Some(tex) = self.atlas.texture(piece) {
                                                        p.image(
                                                            tex.id(),
                                                            sr.shrink(2.0),
                                                            egui::Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                                                            Color32::WHITE,
                                                        );
                                                    }
                                                }
                                            }
                                        }
                                        ui.add_space(SPACE_SM);
                                        let mv_txt = if show_ply > 0 {
                                            format!("Frame {}/{span} — Ply {show_ply}: {}", frame_idx + 1, g.sans[show_ply - 1])
                                        } else {
                                            format!("Frame {}/{span} — Start", frame_idx + 1)
                                        };
                                        ui.label(RichText::new(mv_txt).small().color(TEXT_DIM));
                                    });
                                } else {
                                    ui.add_space(SPACE_XL);
                                    ui.vertical_centered(|ui| {
                                        ui.label(
                                            RichText::new(shape_if_ar(
                                                lang,
                                                if lang.is_ar() {
                                                    "اختر مباراة من السجل أو ألصق PGN لمعاينة المقطع."
                                                } else {
                                                    "Load a game from History, open current game, or paste PGN on the right."
                                                },
                                            ))
                                            .color(TEXT_DIM),
                                        );
                                    });
                                }
                            });

                        // Right column: controls & export.
                        let ui = &mut cols[1];
                        egui::Frame::new()
                            .fill(PANEL_BG)
                            .corner_radius(CornerRadius::same(RADIUS_MD))
                            .inner_margin(SPACE_LG)
                            .show(ui, |ui| {
                                ui.set_min_height(card_min_h - 28.0);
                                ui.label(RichText::new("Clip Settings").strong().size(15.0));
                                ui.add_space(SPACE_SM);

                                ui.horizontal_wrapped(|ui| {
                                    if !self.game.is_empty() && ui.button("Use Current Game").clicked() {
                                        self.clip_pgn = self.game.to_pgn();
                                        self.clip_source_is_current = true;
                                        self.clip_history_idx = None;
                                        self.clip_focus_ply = self.ply.max(1).min(self.game.len());
                                    }
                                    if !self.review_history.entries.is_empty() {
                                        let sel_txt = self
                                            .clip_history_idx
                                            .and_then(|idx| self.review_history.entries.get(idx))
                                            .map(|e| format!("{} vs {}", e.white, e.black))
                                            .unwrap_or_else(|| "Load from History...".to_string());
                                        let mut pick_idx: Option<usize> = None;
                                        egui::ComboBox::from_id_salt("clip_history_pick")
                                            .width(190.0)
                                            .selected_text(sel_txt)
                                            .show_ui(ui, |ui| {
                                                for (i, h) in self.review_history.entries.iter().enumerate() {
                                                    let lbl = format!("{} vs {} ({})", h.white, h.black, h.date);
                                                    if ui.selectable_label(self.clip_history_idx == Some(i), lbl).clicked() {
                                                        pick_idx = Some(i);
                                                    }
                                                }
                                            });
                                        if let Some(i) = pick_idx {
                                            let h = &self.review_history.entries[i];
                                            self.clip_pgn = h.pgn.clone();
                                            self.clip_source_is_current = false;
                                            self.clip_history_idx = Some(i);
                                            let best_ply = h
                                                .moves
                                                .iter()
                                                .enumerate()
                                                .find_map(|(mi, m)| {
                                                    matches!(MoveClass::from_label(&m.class_label), MoveClass::Brilliant | MoveClass::Great).then_some(mi + 1)
                                                })
                                                .unwrap_or(1);
                                            self.clip_focus_ply = best_ply;
                                        }
                                    }
                                });

                                ui.add_space(SPACE_SM);
                                if let Some(ref g) = parsed_game {
                                    let max_p = g.len().max(1);
                                    self.clip_focus_ply = self.clip_focus_ply.clamp(1, max_p);
                                    ui.add(egui::Slider::new(&mut self.clip_focus_ply, 1..=max_p).text("Focus Ply"));
                                    let highlights: Vec<(usize, MoveClass)> = if self.clip_source_is_current {
                                        self.review
                                            .moves
                                            .iter()
                                            .enumerate()
                                            .filter_map(|(i, o)| {
                                                let ev = o.as_ref()?;
                                                matches!(ev.class, MoveClass::Brilliant | MoveClass::Great).then_some((i + 1, ev.class))
                                            })
                                            .collect()
                                    } else if let Some(h) = self.clip_history_idx.and_then(|i| self.review_history.entries.get(i)) {
                                        h.moves
                                            .iter()
                                            .enumerate()
                                            .filter_map(|(i, m)| {
                                                let cls = MoveClass::from_label(&m.class_label);
                                                matches!(cls, MoveClass::Brilliant | MoveClass::Great).then_some((i + 1, cls))
                                            })
                                            .collect()
                                    } else {
                                        Vec::new()
                                    };
                                    if !highlights.is_empty() {
                                        ui.horizontal_wrapped(|ui| {
                                            ui.label(RichText::new("Highlights:").small().color(ACCENT));
                                            for (bp, cls) in highlights.iter().take(6) {
                                                let tag = if *cls == MoveClass::Brilliant { "!!" } else { "!" };
                                                if ui.small_button(format!("Ply {bp} {tag}")).clicked() {
                                                    self.clip_focus_ply = *bp;
                                                }
                                            }
                                        });
                                    }
                                }
                                ui.add(egui::Slider::new(&mut self.clip_before, 0..=6).text("Plies before"));
                                ui.add(egui::Slider::new(&mut self.clip_after, 0..=8).text("Plies after"));
                                ui.add(egui::Slider::new(&mut self.clip_delay_ms, 300..=1800).text("Frame delay (ms)"));
                                ui.horizontal_wrapped(|ui| {
                                    ui.radio_value(&mut self.clip_aspect, ClipAspect::Vertical9x16, ClipAspect::Vertical9x16.label());
                                    ui.radio_value(&mut self.clip_aspect, ClipAspect::Square1x1, ClipAspect::Square1x1.label());
                                });
                                ui.horizontal_wrapped(|ui| {
                                    ui.checkbox(&mut self.clip_flipped, "Flip Board");
                                    ui.checkbox(&mut self.clip_show_arrows, "Show Arrows");
                                });
                                let has_ff = ffmpeg_available();
                                ui.add_enabled(
                                    has_ff,
                                    egui::Checkbox::new(&mut self.clip_export_mp4, "Export MP4 via ffmpeg"),
                                );
                                if !has_ff {
                                    ui.label(RichText::new("ffmpeg not found — exporting high-quality animated GIF natively.").small().color(TEXT_DIM));
                                }

                                ui.add_space(SPACE_SM);
                                ui.label(RichText::new("Custom PGN:").small());
                                ScrollArea::vertical().max_height(90.0).show(ui, |ui| {
                                    ui.add(egui::TextEdit::multiline(&mut self.clip_pgn).desired_rows(3).desired_width(f32::INFINITY));
                                });

                                ui.add_space(SPACE_SM);
                                let busy = self.clip_rx.is_some();
                                ui.horizontal_wrapped(|ui| {
                                    if ui
                                        .add_enabled(
                                            !busy && parsed_game.is_some(),
                                            egui::Button::new(RichText::new(if busy { "Rendering..." } else { "Export Animated Clip" }).strong().color(Color32::WHITE))
                                                .fill(ACCENT)
                                                .min_size(Vec2::new(190.0, BTN_MD)),
                                        )
                                        .clicked()
                                    {
                                        let cfg = ClipConfig {
                                            pgn: source_pgn,
                                            focus_ply: self.clip_focus_ply,
                                            plies_before: self.clip_before,
                                            plies_after: self.clip_after,
                                            frame_delay_ms: self.clip_delay_ms,
                                            aspect: self.clip_aspect,
                                            theme: theme_by_name_with_plugins(&self.settings.theme_name, &self.plugins.themes),
                                            piece_set: self.atlas.current_set.clone(),
                                            flipped: self.clip_flipped,
                                            show_arrows: self.clip_show_arrows,
                                            export_mp4_if_available: self.clip_export_mp4,
                                        };
                                        let (tx, rx) = mpsc::channel();
                                        std::thread::spawn(move || {
                                            let _ = tx.send(render_clip_gif(&cfg));
                                        });
                                        self.clip_rx = Some(rx);
                                        self.clip_status = Some("Rendering clip frames...".into());
                                    }
                                    if ui.button("Open exports/ folder").clicked() {
                                        let _ = std::fs::create_dir_all("exports");
                                        let dir = std::fs::canonicalize("exports").unwrap_or_else(|_| std::path::PathBuf::from("exports"));
                                        #[cfg(windows)]
                                        {
                                            let _ = std::process::Command::new("explorer").arg(dir).spawn();
                                        }
                                    }
                                });
                                if let Some(st) = &self.clip_status {
                                    ui.add_space(SPACE_XS);
                                    ui.label(RichText::new(st).small().color(ACCENT));
                                }
                            });
                    });
                });
            });
    }
}
