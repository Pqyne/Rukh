//! Home screen and Review Hub UI screens extracted from `app.rs`.

use super::{reviewed_result_badge, ImportTab, RukhApp, Screen};
use eframe::egui::{
    self, Align, Color32, CornerRadius, Layout, Pos2, RichText, ScrollArea, Sense, Stroke, Ui,
    Vec2,
};
use rukh::checkpoint;
use rukh::game::{move_squares, GameRecord};
use rukh::i18n::{shape_if_ar, tr};
use rukh::import::{chesscom, lichess, ImportedSummary};
use rukh::theme::{theme_by_name_with_plugins, ACCENT, PANEL_BG, TEXT_DIM};
use shakmaty::{Position, Square};
use std::sync::mpsc;

impl RukhApp {
    pub(super) fn draw_home_screen(&mut self, ctx: &egui::Context) {
        let lang = self.settings.language;

        if self.import_rx.is_some() {
            egui::Area::new(egui::Id::new("home_import_busy"))
                .anchor(egui::Align2::CENTER_TOP, Vec2::new(0.0, 14.0))
                .order(egui::Order::Foreground)
                .show(ctx, |ui| {
                    egui::Frame::new()
                        .fill(Color32::from_rgba_unmultiplied(24, 24, 22, 240))
                        .stroke(egui::Stroke::new(1.0_f32, ACCENT))
                        .corner_radius(CornerRadius::same(rukh::theme::RADIUS_MD))
                        .inner_margin(egui::Margin::symmetric(rukh::theme::SPACE_LG as i8, rukh::theme::SPACE_SM as i8))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.spinner();
                                ui.label(RichText::new("Importing game...").strong().color(Color32::WHITE));
                            });
                        });
                });
        }

        let mut resume_ckpt = false;
        let mut discard_ckpt = false;
        let mut open_recent: Option<rukh::history::ReviewedGameEntry> = None;

        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(rukh::theme::SURFACE_BG).inner_margin(egui::Margin::symmetric(rukh::theme::SPACE_LG as i8, rukh::theme::SPACE_SM as i8)))
            .show(ctx, |ui| {
                let avail_w = ui.available_width();
                let avail_h = ui.available_height();
                let max_w = (avail_w * 0.94).clamp(320.0, 1360.0);
                let wide = max_w >= 760.0;

                ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                    ui.vertical_centered(|ui| {
                        ui.allocate_ui_with_layout(
                            Vec2::new(max_w, 0.0),
                            Layout::top_down(Align::LEFT),
                            |ui| {
                                // Subtle top status banners (only shown when needed).
                                if let Some(cp) = &self.pending_checkpoint {
                                    egui::Frame::new()
                                        .fill(Color32::from_rgb(42, 56, 38))
                                        .stroke(Stroke::new(1.0_f32, ACCENT))
                                        .corner_radius(CornerRadius::same(rukh::theme::RADIUS_MD))
                                        .inner_margin(egui::Margin::symmetric(rukh::theme::SPACE_MD as i8, rukh::theme::SPACE_SM as i8))
                                        .show(ui, |ui| {
                                            ui.horizontal(|ui| {
                                                ui.label(
                                                    RichText::new(format!(
                                                        "Interrupted review: {}/{} positions ({})",
                                                        cp.done_count(),
                                                        cp.total_positions,
                                                        cp.engine_label
                                                    ))
                                                    .color(Color32::WHITE),
                                                );
                                                if ui
                                                    .add(egui::Button::new(RichText::new(tr(lang, "resume_review")).strong().color(Color32::WHITE)).fill(ACCENT))
                                                    .clicked()
                                                {
                                                    resume_ckpt = true;
                                                }
                                                if ui.button(tr(lang, "discard")).clicked() {
                                                    discard_ckpt = true;
                                                }
                                            });
                                        });
                                    ui.add_space(rukh::theme::SPACE_SM);
                                }

                                let has_sf_installed = self.available_engines.iter().any(|e| {
                                    e.label().to_lowercase().contains("stockfish")
                                });
                                if !self.settings.allow_internet && !self.settings.internet_prompt_dismissed {
                                    egui::Frame::new()
                                        .fill(Color32::from_rgb(34, 46, 62))
                                        .stroke(Stroke::new(1.0_f32, Color32::from_rgb(76, 134, 200)))
                                        .corner_radius(CornerRadius::same(rukh::theme::RADIUS_MD))
                                        .inner_margin(egui::Margin::symmetric(rukh::theme::SPACE_MD as i8, rukh::theme::SPACE_SM as i8))
                                        .show(ui, |ui| {
                                            ui.horizontal(|ui| {
                                                let prompt_txt = if lang.is_ar() {
                                                    shape_if_ar(lang, "السماح باستخدام الإنترنت لتحميل Stockfish والافتتاحيات والتحديثات تلقائياً؟")
                                                } else {
                                                    "Allow internet access to auto-download Stockfish, openings & tablebase?".to_string()
                                                };
                                                ui.label(RichText::new(prompt_txt).color(Color32::WHITE));
                                                let allow_lbl = if lang.is_ar() { shape_if_ar(lang, "السماح") } else { "Allow".to_string() };
                                                let offline_lbl = if lang.is_ar() { shape_if_ar(lang, "البقاء أوفلاين") } else { "Stay Offline".to_string() };
                                                if ui
                                                    .add(egui::Button::new(RichText::new(allow_lbl).strong().color(Color32::WHITE)).fill(ACCENT))
                                                    .clicked()
                                                {
                                                    self.settings.allow_internet = true;
                                                    self.settings.internet_prompt_dismissed = false;
                                                    self.settings.save();
                                                    if !has_sf_installed && self.sf_dl_rx.is_none() {
                                                        self.start_stockfish_download();
                                                    }
                                                }
                                                if ui.button(offline_lbl).clicked() {
                                                    self.settings.allow_internet = false;
                                                    self.settings.internet_prompt_dismissed = true;
                                                    self.settings.save();
                                                }
                                            });
                                        });
                                    ui.add_space(rukh::theme::SPACE_SM);
                                }

                                if self.sf_dl_rx.is_some() {
                                    egui::Frame::new()
                                        .fill(Color32::from_rgb(34, 48, 56))
                                        .corner_radius(CornerRadius::same(rukh::theme::RADIUS_MD))
                                        .inner_margin(egui::Margin::symmetric(rukh::theme::SPACE_MD as i8, rukh::theme::SPACE_SM as i8))
                                        .show(ui, |ui| {
                                            ui.horizontal(|ui| {
                                                ui.spinner();
                                                let st = self.sf_dl_status.as_deref().unwrap_or("Downloading engine...");
                                                ui.label(RichText::new(st).color(Color32::WHITE));
                                            });
                                        });
                                    ui.add_space(rukh::theme::SPACE_SM);
                                }

                                // Prepare hero preview board position (auto-playing classic Brilliant sacrifice game on Home).
                                let now_t = ctx.input(|i| i.time);
                                let sc_idx_id = egui::Id::new("home_showcase_idx");
                                let sc_ply_id = egui::Id::new("home_showcase_ply");
                                let sc_next_id = egui::Id::new("home_showcase_next_t");
                                let sc_anim_id = egui::Id::new("home_showcase_anim_start");
                                let sc_sound_ply_id = egui::Id::new("home_showcase_sound_ply");
                                let sc_paused_id = egui::Id::new("home_showcase_paused");
                                let sc_icon_id = egui::Id::new("home_showcase_toggle_icon");
                                let sc_paused = ctx.data(|d| d.get_temp::<bool>(sc_paused_id).unwrap_or(false));
                                let seed = std::time::SystemTime::now()
                                    .duration_since(std::time::UNIX_EPOCH)
                                    .map(|d| d.as_secs() as usize)
                                    .unwrap_or(0);
                                let sc_idx = ctx.data_mut(|d| {
                                    let v = d.get_temp::<usize>(sc_idx_id).unwrap_or(seed % rukh::showcase::SHOWCASE_GAMES.len());
                                    d.insert_temp(sc_idx_id, v);
                                    v
                                });
                                let sc_cache_id = egui::Id::new("home_showcase_game_cache");
                                let showcase: Option<(String, GameRecord, usize)> = {
                                    let cached = ctx.data(|d| {
                                        d.get_temp::<(usize, Option<(String, GameRecord, usize)>)>(sc_cache_id)
                                    });
                                    if let Some((cached_idx, data)) = cached {
                                        if cached_idx == sc_idx {
                                            data
                                        } else {
                                            let loaded = rukh::showcase::load_showcase_game(sc_idx);
                                            ctx.data_mut(|d| {
                                                d.insert_temp(sc_cache_id, (sc_idx, loaded.clone()));
                                            });
                                            loaded
                                        }
                                    } else {
                                        let loaded = rukh::showcase::load_showcase_game(sc_idx);
                                        ctx.data_mut(|d| {
                                            d.insert_temp(sc_cache_id, (sc_idx, loaded.clone()));
                                        });
                                        loaded
                                    }
                                };
                                let mut showcase_open: Option<(GameRecord, usize, bool)> = None;
                                let (preview_pos, preview_last_mv, preview_caption, brilliant_sq, preview_ease, preview_flip, preview_captured, preview_winner) =
                                    if let Some((sc_title, sc_game, b_ply)) = showcase {
                                        let flip_board = (b_ply % 2) == 1;
                                        let start_ply = b_ply.saturating_sub(3);
                                        let end_ply = sc_game.len();
                                        let mut cur_ply = ctx.data_mut(|d| {
                                            d.get_temp::<usize>(sc_ply_id).unwrap_or(start_ply)
                                        });
                                        if cur_ply < start_ply || cur_ply > end_ply {
                                            cur_ply = start_ply;
                                        }
                                        let next_t = ctx.data_mut(|d| {
                                            if let Some(t) = d.get_temp::<f64>(sc_next_id) {
                                                t
                                            } else {
                                                let init_t = now_t + 2.0;
                                                d.insert_temp(sc_next_id, init_t);
                                                d.insert_temp(sc_ply_id, cur_ply);
                                                d.insert_temp(sc_anim_id, now_t);
                                                init_t
                                            }
                                        });
                                        if !sc_paused && cur_ply < end_ply && now_t >= next_t {
                                            cur_ply += 1;
                                            ctx.data_mut(|d| {
                                                d.insert_temp(sc_ply_id, cur_ply);
                                                d.insert_temp(sc_next_id, now_t + 2.25);
                                                d.insert_temp(sc_anim_id, now_t);
                                            });
                                        }
                                        let sc_ended = cur_ply >= end_ply;
                                        let anim_start = ctx.data(|d| d.get_temp::<f64>(sc_anim_id).unwrap_or(now_t - 1.0));
                                        let raw_t = ((now_t - anim_start) / 0.52).clamp(0.0, 1.0) as f32;
                                        let badge_elapsed = ((now_t - anim_start - 0.46).max(0.0) as f32) * 1.25;
                                        let show_badge = cur_ply > 0 && (now_t - anim_start) >= 0.46;
                                        if raw_t < 1.0 || (show_badge && badge_elapsed < 0.72) {
                                            ctx.request_repaint();
                                        } else if !sc_paused && !sc_ended {
                                            ctx.request_repaint_after(std::time::Duration::from_millis(120));
                                        }
                                        let ease_t = raw_t * raw_t * (3.0 - 2.0 * raw_t);
                                        let pos = sc_game.positions[cur_ply].clone();
                                        let winner: Option<Option<shakmaty::Color>> = if sc_ended {
                                            match sc_game.header("Result") {
                                                Some("1-0") => Some(Some(shakmaty::Color::White)),
                                                Some("0-1") => Some(Some(shakmaty::Color::Black)),
                                                Some("1/2-1/2") => Some(None),
                                                _ if pos.is_checkmate() => Some(Some(pos.turn().other())),
                                                _ => None,
                                            }
                                        } else {
                                            None
                                        };
                                        let last_mv = (cur_ply > 0).then(|| move_squares(&sc_game.moves[cur_ply - 1]));
                                        let sc_entry = &rukh::showcase::SHOWCASE_GAMES[sc_idx % rukh::showcase::SHOWCASE_GAMES.len()];
                                        let is_b = cur_ply > 0
                                            && rukh::showcase::is_showcase_brilliant(sc_entry, cur_ply - 1);
                                        if cur_ply > 0 && raw_t >= 1.0 {
                                            let last_sound_ply = ctx.data(|d| d.get_temp::<usize>(sc_sound_ply_id));
                                            if last_sound_ply != Some(cur_ply) {
                                                self.play_move_sound(&sc_game.positions[cur_ply], &sc_game.moves[cur_ply - 1]);
                                                ctx.data_mut(|d| d.insert_temp(sc_sound_ply_id, cur_ply));
                                            }
                                        }
                                        let badge_info = if show_badge {
                                            let cls = if is_b {
                                                rukh::review::MoveClass::Brilliant
                                            } else if pos.is_check() {
                                                rukh::review::MoveClass::Great
                                            } else if (cur_ply - 1) % 2 == 0 {
                                                rukh::review::MoveClass::Best
                                            } else {
                                                rukh::review::MoveClass::Excellent
                                            };
                                            last_mv.map(|(_, to)| (to, cls, badge_elapsed))
                                        } else {
                                            None
                                        };
                                        let cap = sc_title;
                                        let captured = if cur_ply > 0 {
                                            let prev_pos = &sc_game.positions[cur_ply - 1];
                                            match sc_game.moves[cur_ply - 1] {
                                                shakmaty::Move::Normal { to, capture: Some(_), .. } => {
                                                    prev_pos.board().piece_at(to).map(|piece| (to, piece))
                                                }
                                                shakmaty::Move::EnPassant { from, to } => {
                                                    let cap_sq = Square::from_coords(to.file(), from.rank());
                                                    prev_pos.board().piece_at(cap_sq).map(|piece| (cap_sq, piece))
                                                }
                                                _ => None,
                                            }
                                        } else {
                                            None
                                        };
                                        showcase_open = Some((sc_game, b_ply + 1, flip_board));
                                        (pos, last_mv, cap, badge_info, ease_t, flip_board, captured, winner)
                                    } else {
                                        (shakmaty::Chess::default(), None, "Ready for a new game".to_string(), None, 1.0_f32, false, None, None)
                                    };

                                // Main Chess.com Hero Split: Left (Large Hero Board) | Right (Review Game).
                                let draw_hero_board = |ui: &mut Ui, app: &mut Self, board_w: f32, open_recent: &mut Option<rukh::history::ReviewedGameEntry>| {
                                    let max_board_h = (avail_h - 168.0).max(256.0);
                                    let sq_sz = (board_w.min(max_board_h) / 8.0).floor().clamp(32.0, 68.0);
                                    let bpx = sq_sz * 8.0;
                                    app.atlas.prepare(ctx, sq_sz * 0.92 * ctx.pixels_per_point());
                                    app.badges.prepare(ctx, (sq_sz * 0.46 * ctx.pixels_per_point()).max(24.0));

                                    // Chess.com-style player header bars above and below the hero board.
                                    let sc_meta = &rukh::showcase::SHOWCASE_GAMES[sc_idx % rukh::showcase::SHOWCASE_GAMES.len()];
                                    let (w_name, b_name) = showcase_open
                                        .as_ref()
                                        .map(|(g, _, _)| {
                                            (
                                                g.header("White").unwrap_or("White").to_string(),
                                                g.header("Black").unwrap_or("Black").to_string(),
                                            )
                                        })
                                        .unwrap_or_else(|| ("White".to_string(), "Black".to_string()));
                                    let draw_sc_player = |ui: &mut Ui, name: &str, title: &str, elo: u16, slug: &str| {
                                        let av_sz = 44.0_f32;
                                        let target_px = (av_sz * ctx.pixels_per_point()).round().clamp(44.0, 256.0) as u32;
                                        let avatar_id = egui::Id::new(("sc_avatar", slug, target_px));
                                        let cached: Option<Option<egui::TextureHandle>> =
                                            ctx.data(|d| d.get_temp::<Option<egui::TextureHandle>>(avatar_id));
                                        let tex: Option<egui::TextureHandle> = if let Some(c) = cached {
                                            c
                                        } else {
                                            let mut found: Option<egui::TextureHandle> = None;
                                            for ext in ["png", "jpg", "jpeg", "webp"] {
                                                let path = format!("assets/players/{slug}.{ext}");
                                                if let Ok(bytes) = std::fs::read(&path) {
                                                    if let Ok(img) = image::load_from_memory(&bytes) {
                                                        // Crop to a 1:1 square biased slightly upward so faces stay centered.
                                                        let (w, h) = (img.width(), img.height());
                                                        let side = w.min(h);
                                                        let x = (w - side) / 2;
                                                        let y = (h - side) / 4;
                                                        let cropped = img.crop_imm(x, y, side, side);
                                                        // High-quality Lanczos3 resample to exact physical pixel size avoids aliasing/pixelation.
                                                        let resized = cropped.resize_exact(
                                                            target_px,
                                                            target_px,
                                                            image::imageops::FilterType::Lanczos3,
                                                        );
                                                        let rgba = resized.to_rgba8();
                                                        let size = [rgba.width() as usize, rgba.height() as usize];
                                                        let cimg = egui::ColorImage::from_rgba_unmultiplied(size, rgba.as_raw());
                                                        found = Some(ctx.load_texture(
                                                            format!("sc_avatar_{slug}_{target_px}"),
                                                            cimg,
                                                            egui::TextureOptions::LINEAR,
                                                        ));
                                                        break;
                                                    }
                                                }
                                            }
                                            ctx.data_mut(|d| {
                                                d.insert_temp(avatar_id, found.clone());
                                            });
                                            found
                                        };
                                        ui.allocate_ui_with_layout(
                                            Vec2::new(bpx, 48.0),
                                            Layout::left_to_right(Align::Center),
                                            |ui| {
                                                ui.spacing_mut().item_spacing.x = rukh::theme::SPACE_XS;
                                                let (av_rect, _) = ui.allocate_exact_size(Vec2::splat(av_sz), Sense::hover());
                                                let ap = ui.painter();
                                                if let Some(t) = tex {
                                                    ap.image(
                                                        t.id(),
                                                        av_rect,
                                                        egui::Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                                                        Color32::WHITE,
                                                    );
                                                } else {
                                                    ap.rect_filled(av_rect, CornerRadius::ZERO, Color32::from_rgb(56, 60, 68));
                                                    let initials: String = name
                                                        .split_whitespace()
                                                        .filter_map(|w| w.chars().next())
                                                        .take(2)
                                                        .collect::<String>()
                                                        .to_uppercase();
                                                    ap.text(
                                                        av_rect.center(),
                                                        egui::Align2::CENTER_CENTER,
                                                        initials,
                                                        egui::FontId::proportional(16.0),
                                                        Color32::from_rgb(220, 224, 230),
                                                    );
                                                }
                                                if !title.is_empty() {
                                                    let tf = egui::FontId::new(11.0, egui::FontFamily::Proportional);
                                                    let galley = ui.painter().layout_no_wrap(title.to_string(), tf, Color32::WHITE);
                                                    let pill_sz = Vec2::new(galley.size().x + 10.0, galley.size().y + 4.0);
                                                    let (pr, _) = ui.allocate_exact_size(pill_sz, Sense::hover());
                                                    ui.painter().rect_filled(pr, CornerRadius::same(rukh::theme::RADIUS_SM), Color32::from_rgb(138, 38, 38));
                                                    ui.painter().galley(
                                                        Pos2::new(pr.left() + 5.0, pr.center().y - galley.size().y * 0.5),
                                                        galley,
                                                        Color32::WHITE,
                                                    );
                                                }
                                                ui.label(
                                                    RichText::new(name)
                                                        .strong()
                                                        .size(13.0)
                                                        .color(Color32::WHITE),
                                                );
                                                ui.label(
                                                    RichText::new(format!("({elo})"))
                                                        .size(12.5)
                                                        .color(TEXT_DIM),
                                                );
                                            },
                                        );
                                    };
                                    if preview_flip {
                                        draw_sc_player(ui, &w_name, sc_meta.white_title, sc_meta.white_elo, sc_meta.white_slug);
                                    } else {
                                        draw_sc_player(ui, &b_name, sc_meta.black_title, sc_meta.black_elo, sc_meta.black_slug);
                                    }
                                    ui.add_space(4.0);

                                    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(bpx), Sense::click());
                                    if resp.hovered() {
                                        ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                                    }
                                    let p = ui.painter_at(rect);
                                    let theme = theme_by_name_with_plugins(&app.theme_name, &app.plugins.themes);
                                    let sq_to_xy = |sq: Square| -> (f32, f32) {
                                        let f = u32::from(sq.file()) as f32;
                                        let r = u32::from(sq.rank()) as f32;
                                        if preview_flip {
                                            (7.0 - f, r)
                                        } else {
                                            (f, 7.0 - r)
                                        }
                                    };
                                    for idx in 0..64u32 {
                                        let sq = Square::new(idx);
                                        let (cx, cy) = sq_to_xy(sq);
                                        let sr = egui::Rect::from_min_size(
                                            Pos2::new(rect.left() + cx * sq_sz, rect.top() + cy * sq_sz),
                                            Vec2::splat(sq_sz),
                                        );
                                        let is_last = preview_last_mv.map(|(a, b)| a == sq || b == sq).unwrap_or(false);
                                        let col = match (sq.is_light(), is_last) {
                                            (true, false) => theme.light,
                                            (false, false) => theme.dark,
                                            (true, true) => theme.last_move_light,
                                            (false, true) => theme.last_move_dark,
                                        };
                                        p.rect_filled(sr, 0.0, col);
                                        if let Some((bsq, rukh::review::MoveClass::Brilliant, belapsed)) = brilliant_sq {
                                            if bsq == sq {
                                                rukh::board_view::draw_brilliant_square_fill(
                                                    &p,
                                                    sr,
                                                    belapsed,
                                                    app.settings.colorblind,
                                                );
                                            }
                                        }
                                        let draw_captured_here = if preview_ease < 0.999 {
                                            preview_captured.filter(|(cap_sq, _)| *cap_sq == sq).map(|(_, piece)| piece)
                                        } else {
                                            None
                                        };
                                        if let Some(cap_piece) = draw_captured_here {
                                            if let Some(tex) = app.atlas.texture(cap_piece) {
                                                p.image(tex.id(), sr.shrink(sq_sz * 0.04), egui::Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
                                            }
                                        } else if let Some(piece) = preview_pos.board().piece_at(sq) {
                                            let gliding_here = preview_ease < 0.999
                                                && preview_last_mv.map(|(_, to)| to == sq).unwrap_or(false);
                                            if !gliding_here {
                                                if let Some(tex) = app.atlas.texture(piece) {
                                                    p.image(tex.id(), sr.shrink(sq_sz * 0.04), egui::Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
                                                }
                                            }
                                        }
                                    }
                                    if preview_ease < 0.999 {
                                        if let Some((from_sq, to_sq)) = preview_last_mv {
                                            if let Some(piece) = preview_pos.board().piece_at(to_sq) {
                                                if let Some(tex) = app.atlas.texture(piece) {
                                                    let sq_min = |s: Square| {
                                                        let (cx, cy) = sq_to_xy(s);
                                                        Pos2::new(
                                                            rect.left() + cx * sq_sz,
                                                            rect.top() + cy * sq_sz,
                                                        )
                                                    };
                                                    let p0 = sq_min(from_sq);
                                                    let p1 = sq_min(to_sq);
                                                    let cur_min = Pos2::new(
                                                        egui::lerp(p0.x..=p1.x, preview_ease),
                                                        egui::lerp(p0.y..=p1.y, preview_ease),
                                                    );
                                                    let gr = egui::Rect::from_min_size(cur_min, Vec2::splat(sq_sz));
                                                    p.image(tex.id(), gr.shrink(sq_sz * 0.04), egui::Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
                                                }
                                            }
                                        }
                                    }
                                    p.rect_stroke(rect, CornerRadius::same(4), Stroke::new(1.5_f32, Color32::from_rgb(56, 54, 48)), egui::StrokeKind::Outside);
                                    if let Some((bsq, cls, belapsed)) = brilliant_sq {
                                        let (bx, by) = sq_to_xy(bsq);
                                        let sq_rect = egui::Rect::from_min_size(
                                            Pos2::new(rect.left() + bx * sq_sz, rect.top() + by * sq_sz),
                                            Vec2::splat(sq_sz),
                                        );
                                        rukh::board_view::draw_animated_badge(
                                            &p,
                                            sq_rect,
                                            sq_sz,
                                            cls,
                                            belapsed,
                                            &app.badges,
                                            app.settings.colorblind,
                                        );
                                    }
                                    if preview_ease >= 0.999 {
                                        if let Some(win_opt) = preview_winner {
                                            let target_color = win_opt;
                                            let draw_flag_badge = |sq: Square, bg: Color32, fg: Color32| {
                                                let (fx, fy) = sq_to_xy(sq);
                                                let sr = egui::Rect::from_min_size(
                                                    Pos2::new(rect.left() + fx * sq_sz, rect.top() + fy * sq_sz),
                                                    Vec2::splat(sq_sz),
                                                );
                                                let rad = sq_sz * 0.22;
                                                let margin = rad + 2.0;
                                                let center = Pos2::new(
                                                    (sr.right() - rad * 0.85).clamp(rect.left() + margin, rect.right() - margin),
                                                    (sr.top() + rad * 0.85).clamp(rect.top() + margin, rect.bottom() - margin),
                                                );
                                                p.circle_filled(center, rad, bg);
                                                p.circle_stroke(center, rad, Stroke::new(1.5_f32, Color32::WHITE));
                                                let pole_x = center.x - rad * 0.40;
                                                let pole_top = center.y - rad * 0.58;
                                                let pole_bot = center.y + rad * 0.60;
                                                p.line_segment([Pos2::new(pole_x, pole_top), Pos2::new(pole_x, pole_bot)], Stroke::new(2.0_f32, fg));
                                                p.add(egui::Shape::convex_polygon(
                                                    vec![
                                                        Pos2::new(pole_x, pole_top),
                                                        Pos2::new(pole_x + rad * 0.92, pole_top + rad * 0.30),
                                                        Pos2::new(pole_x, pole_top + rad * 0.62),
                                                    ],
                                                    fg,
                                                    Stroke::NONE,
                                                ));
                                            };
                                            match target_color {
                                                Some(wc) => {
                                                    if let Some(ksq) = preview_pos.board().king_of(wc) {
                                                        draw_flag_badge(ksq, Color32::from_rgb(102, 165, 58), Color32::WHITE);
                                                    }
                                                    if let Some(lsq) = preview_pos.board().king_of(wc.other()) {
                                                        draw_flag_badge(lsq, Color32::from_rgb(202, 52, 49), Color32::WHITE);
                                                    }
                                                }
                                                None => {
                                                    for c in [shakmaty::Color::White, shakmaty::Color::Black] {
                                                        if let Some(ksq) = preview_pos.board().king_of(c) {
                                                            draw_flag_badge(ksq, Color32::from_rgb(128, 132, 140), Color32::WHITE);
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                    }
                                    if let Some((paused_icon, toggle_t)) = ctx.data(|d| d.get_temp::<(bool, f64)>(sc_icon_id)) {
                                        let elapsed = (now_t - toggle_t).max(0.0) as f32;
                                        if elapsed < 0.55 {
                                            ctx.request_repaint();
                                            let t = (elapsed / 0.55).clamp(0.0, 1.0);
                                            let scale = 0.85 + 0.35 * t;
                                            let alpha = (1.0 - t * t).clamp(0.0, 1.0);
                                            let center = rect.center();
                                            let r = sq_sz * 0.72 * scale;
                                            let bg_a = (alpha * 165.0).round() as u8;
                                            let fg_a = (alpha * 245.0).round() as u8;
                                            let fg = Color32::from_rgba_unmultiplied(255, 255, 255, fg_a);
                                            p.circle_filled(center, r, Color32::from_rgba_unmultiplied(0, 0, 0, bg_a));
                                            if paused_icon {
                                                let bar_w = r * 0.22;
                                                let bar_h = r * 0.78;
                                                let gap = r * 0.16;
                                                let left_bar = egui::Rect::from_center_size(
                                                    Pos2::new(center.x - gap - bar_w * 0.5, center.y),
                                                    Vec2::new(bar_w, bar_h),
                                                );
                                                let right_bar = egui::Rect::from_center_size(
                                                    Pos2::new(center.x + gap + bar_w * 0.5, center.y),
                                                    Vec2::new(bar_w, bar_h),
                                                );
                                                let cr = CornerRadius::same((bar_w * 0.3).round().max(1.0) as u8);
                                                p.rect_filled(left_bar, cr, fg);
                                                p.rect_filled(right_bar, cr, fg);
                                            } else {
                                                let tri_h = r * 0.42;
                                                let tri_l = center.x - r * 0.24;
                                                let tri_r = center.x + r * 0.42;
                                                p.add(egui::Shape::convex_polygon(
                                                    vec![
                                                        Pos2::new(tri_l, center.y - tri_h),
                                                        Pos2::new(tri_l, center.y + tri_h),
                                                        Pos2::new(tri_r, center.y),
                                                    ],
                                                    fg,
                                                    Stroke::NONE,
                                                ));
                                            }
                                        }
                                    }
                                    if resp.secondary_clicked() {
                                        let now_paused = !sc_paused;
                                        ctx.data_mut(|d| {
                                            d.insert_temp(sc_paused_id, now_paused);
                                            d.insert_temp(sc_icon_id, (now_paused, now_t));
                                            if !now_paused {
                                                d.insert_temp(sc_next_id, now_t + 1.2);
                                            }
                                        });
                                        ctx.request_repaint();
                                    }
                                    if resp.clicked() {
                                        if let Some((sg, target_ply, flip_pov)) = showcase_open.clone() {
                                            let sc_entry = &rukh::showcase::SHOWCASE_GAMES[sc_idx % rukh::showcase::SHOWCASE_GAMES.len()];
                                            let rev = rukh::showcase::build_showcase_review(sc_entry, &sg);
                                            app.reset_workspace_modes();
                                            app.load_game(sg);
                                            app.review = rev;
                                            app.flipped = flip_pov;
                                            let p = target_ply.min(app.game.len());
                                            app.ply = p;
                                            app.tree.goto_mainline_ply(p);
                                            app.go_to_screen(Screen::Workspace);
                                            app.right_tab = super::RightTab::Review;
                                        } else if !app.game.is_empty() {
                                            app.go_to_screen(Screen::Workspace);
                                        } else if let Some(h) = app.review_history.entries.first().cloned() {
                                            *open_recent = Some(h);
                                        } else {
                                            app.reset_workspace_modes();
                                            app.set_analysis_mode(true);
                                            app.load_game(GameRecord::default());
                                            app.go_to_screen(Screen::Workspace);
                                        }
                                    }
                                    ui.add_space(4.0);
                                    if preview_flip {
                                        draw_sc_player(ui, &b_name, sc_meta.black_title, sc_meta.black_elo, sc_meta.black_slug);
                                    } else {
                                        draw_sc_player(ui, &w_name, sc_meta.white_title, sc_meta.white_elo, sc_meta.white_slug);
                                    }
                                    ui.add_space(4.0);
                                    ui.allocate_ui_with_layout(
                                        Vec2::new(bpx, 28.0),
                                        Layout::left_to_right(Align::Center),
                                        |ui| {
                                            ui.label(
                                                RichText::new(preview_caption)
                                                    .size(15.0)
                                                    .strong()
                                                    .color(Color32::from_rgb(235, 238, 244)),
                                            );
                                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                                let icon_opt = if app.sound.enabled {
                                                    app.menu_icons.sound_on.as_ref()
                                                } else {
                                                    app.menu_icons.sound_off.as_ref()
                                                };
                                                let sbtn = if let Some(tex) = icon_opt {
                                                    egui::Button::image((tex.id(), Vec2::splat(16.0)))
                                                } else {
                                                    egui::Button::new(tr(lang, "sound"))
                                                };
                                                let stip = if app.sound.enabled { "Mute sound (M)" } else { "Unmute sound (M)" };
                                                if ui.add(sbtn.min_size(Vec2::new(rukh::theme::BTN_MD, rukh::theme::BTN_SM))).on_hover_text(stip).clicked() {
                                                    app.sound.enabled = !app.sound.enabled;
                                                    app.settings.sound_enabled = app.sound.enabled;
                                                    app.settings.save();
                                                }
                                                let list_id = egui::Id::new("home_classic_games_open");
                                                let gbtn_lbl = if lang.is_ar() {
                                                    rukh::i18n::shape_if_ar(
                                                        lang,
                                                        &format!("المباريات ({})", rukh::showcase::SHOWCASE_GAMES.len()),
                                                    )
                                                } else {
                                                    format!("Games ({})", rukh::showcase::SHOWCASE_GAMES.len())
                                                };
                                                if ui
                                                    .add(
                                                        egui::Button::new(RichText::new(gbtn_lbl).strong().size(12.5))
                                                            .min_size(Vec2::new(0.0, rukh::theme::BTN_SM)),
                                                    )
                                                    .on_hover_text("Browse all classic games (pre-analyzed)")
                                                    .clicked()
                                                {
                                                    ctx.data_mut(|d| d.insert_temp(list_id, true));
                                                }
                                            });
                                        },
                                    );
                                    let list_id = egui::Id::new("home_classic_games_open");
                                    let mut list_open = ctx.data(|d| d.get_temp::<bool>(list_id).unwrap_or(false));
                                    if list_open {
                                        let mut picked: Option<usize> = None;
                                        let win_title = if lang.is_ar() {
                                            rukh::i18n::shape_if_ar(lang, "المباريات الكلاسيكية المحللة مسبقا")
                                        } else {
                                            "Classic Games (Pre-Analyzed)".to_string()
                                        };
                                        egui::Window::new(win_title)
                                            .id(egui::Id::new("classic_games_window"))
                                            .open(&mut list_open)
                                            .collapsible(false)
                                            .resizable(true)
                                            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
                                            .default_size(Vec2::new(560.0, 460.0))
                                            .show(ctx, |ui| {
                                                ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                                                    for (idx, sg) in rukh::showcase::SHOWCASE_GAMES.iter().enumerate() {
                                                        let parsed_info = rukh::showcase::load_showcase_game(idx)
                                                            .map(|(_, g, _)| {
                                                                let rev = rukh::showcase::build_showcase_review(sg, &g);
                                                                (g.len().div_ceil(2), g.result(), rev.white.accuracy, rev.black.accuracy)
                                                            });
                                                        let row = egui::Frame::new()
                                                            .fill(Color32::from_rgb(32, 30, 28))
                                                            .stroke(Stroke::new(1.0_f32, Color32::from_gray(55)))
                                                            .corner_radius(CornerRadius::same(8))
                                                            .inner_margin(egui::Margin::symmetric(12, 8))
                                                            .show(ui, |ui| {
                                                                ui.set_min_width(ui.available_width());
                                                                ui.vertical(|ui| {
                                                                    ui.label(RichText::new(sg.title).strong().size(14.0).color(Color32::WHITE));
                                                                    if let Some((moves, res, wacc, bacc)) = parsed_info {
                                                                        ui.label(
                                                                            RichText::new(format!(
                                                                                "{moves} moves  |  {res}  |  W {wacc:.1}%  B {bacc:.1}%"
                                                                            ))
                                                                            .small()
                                                                            .color(TEXT_DIM),
                                                                        );
                                                                    }
                                                                });
                                                            })
                                                            .response
                                                            .interact(egui::Sense::click());
                                                        if row.hovered() {
                                                            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                                                        }
                                                        if row.clicked() {
                                                            picked = Some(idx);
                                                        }
                                                        ui.add_space(4.0);
                                                    }
                                                });
                                            });
                                        if let Some(idx) = picked {
                                            if let Some((_, sg, target_ply)) = rukh::showcase::load_showcase_game(idx) {
                                                let sc_entry = &rukh::showcase::SHOWCASE_GAMES[idx];
                                                let rev = rukh::showcase::build_showcase_review(sc_entry, &sg);
                                                let flip_pov = target_ply % 2 == 1;
                                                app.reset_workspace_modes();
                                                app.load_game(sg);
                                                app.review = rev;
                                                app.flipped = flip_pov;
                                                let p = target_ply.min(app.game.len());
                                                app.ply = p;
                                                app.tree.goto_mainline_ply(p);
                                                app.go_to_screen(Screen::Workspace);
                                                app.right_tab = super::RightTab::Review;
                                                ctx.data_mut(|d| d.insert_temp(sc_idx_id, idx));
                                            }
                                            list_open = false;
                                        }
                                        ctx.data_mut(|d| d.insert_temp(list_id, list_open));
                                    }
                                };

                                let draw_hero_actions = |ui: &mut Ui, app: &mut Self, open_recent: &mut Option<rukh::history::ReviewedGameEntry>| {
                                    ui.add_space(if wide { rukh::theme::SPACE_LG } else { rukh::theme::SPACE_XS });
                                    ui.label(
                                        RichText::new(shape_if_ar(lang, if lang.is_ar() { "تحليل ومراجعة المباريات" } else { "Review & Analyze Games" }))
                                            .strong()
                                            .size(26.0)
                                            .color(Color32::WHITE),
                                    );
                                    ui.label(RichText::new(tr(lang, "review_game_sub")).size(13.5).color(TEXT_DIM));
                                    ui.add_space(16.0);

                                    let cta_w = ui.available_width();
                                    let rev_label = RichText::new(format!("  {}  ", tr(lang, "review_game")))
                                        .strong()
                                        .size(17.5)
                                        .color(Color32::WHITE);
                                    let rev_btn = if let Some(tex) = &app.menu_icons.review {
                                        egui::Button::image_and_text((tex.id(), Vec2::splat(22.0)), rev_label)
                                    } else {
                                        egui::Button::new(rev_label)
                                    };
                                    let rev_resp = ui.add(
                                        rev_btn
                                            .fill(Color32::from_rgb(58, 108, 168))
                                            .stroke(Stroke::NONE)
                                            .corner_radius(CornerRadius::same(rukh::theme::RADIUS_LG))
                                            .min_size(Vec2::new(cta_w, rukh::theme::BTN_LG)),
                                    );
                                    if rev_resp.hovered() {
                                        ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                                    }
                                    if rev_resp.clicked() {
                                        app.go_to_screen(Screen::ReviewHub);
                                    }

                                    // Onboarding card for first-time users with no games or history yet.
                                    if app.review_history.entries.is_empty() && app.game.is_empty() {
                                        ui.add_space(16.0);
                                        rukh::theme::sub_card_frame().show(ui, |ui| {
                                            ui.set_width(ui.available_width());
                                            ui.label(RichText::new("Quick Start").strong().size(13.5).color(ACCENT));
                                            ui.label(
                                                RichText::new("1. Click Review Game to import from Lichess, Chess.com, or PGN.\n2. Drop any .pgn or .fen file anywhere to open it instantly.\n3. Press F1 at any time for keyboard shortcuts.")
                                                    .small()
                                                    .color(TEXT_DIM),
                                            );
                                        });
                                    }

                                    // Recent reviewed games directly under Review Game button.
                                    if !app.review_history.entries.is_empty() {
                                        ui.add_space(rukh::theme::SPACE_LG);
                                        ui.separator();
                                        ui.add_space(rukh::theme::SPACE_SM);
                                        ui.horizontal(|ui| {
                                            ui.label(RichText::new("Recent Reviewed Games").strong().size(14.0).color(Color32::from_gray(220)));
                                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                                if ui.small_button("View All").clicked() {
                                                    app.show_history = true;
                                                }
                                            });
                                        });
                                        ui.add_space(rukh::theme::SPACE_SM);
                                        for entry in app.review_history.entries.iter().take(3) {
                                            let (res_lbl, res_col) = reviewed_result_badge(
                                                &entry.white,
                                                &entry.black,
                                                &entry.result,
                                                &app.import_user,
                                                &app.starred_users,
                                            );
                                            let row = egui::Frame::new()
                                                .fill(PANEL_BG)
                                                .corner_radius(CornerRadius::same(rukh::theme::RADIUS_MD))
                                                .inner_margin(egui::Margin::symmetric(rukh::theme::SPACE_MD as i8, rukh::theme::SPACE_SM as i8))
                                                .show(ui, |ui| {
                                                    ui.set_width(ui.available_width());
                                                    ui.horizontal(|ui| {
                                                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                                            ui.label(RichText::new(res_lbl).strong().color(res_col));
                                                            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                                                                ui.add(
                                                                    egui::Label::new(
                                                                        RichText::new(format!("{} vs {}", entry.white, entry.black))
                                                                            .strong()
                                                                            .color(Color32::WHITE),
                                                                    )
                                                                    .truncate(),
                                                                );
                                                            });
                                                        });
                                                    });
                                                    ui.label(
                                                        RichText::new(format!(
                                                            "W {:.0}% | B {:.0}%",
                                                            entry.white_stats.accuracy, entry.black_stats.accuracy
                                                        ))
                                                        .small()
                                                        .color(TEXT_DIM),
                                                    );
                                                })
                                                .response
                                                .interact(Sense::click());
                                            if row.hovered() {
                                                ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                                            }
                                            if row.clicked() {
                                                *open_recent = Some(entry.clone());
                                            }
                                            ui.add_space(4.0);
                                        }
                                    }
                                };

                                if wide {
                                    let left_w = (max_w * 0.58).floor().clamp(360.0, 660.0);
                                    let right_w = (max_w - left_w - 28.0).max(270.0);
                                    ui.horizontal_top(|ui| {
                                        ui.spacing_mut().item_spacing.x = rukh::theme::SPACE_XL;
                                        ui.allocate_ui_with_layout(Vec2::new(left_w, 0.0), Layout::top_down(Align::LEFT), |ui| {
                                            draw_hero_board(ui, self, left_w, &mut open_recent);
                                        });
                                        ui.allocate_ui_with_layout(Vec2::new(right_w, 0.0), Layout::top_down(Align::LEFT), |ui| {
                                            draw_hero_actions(ui, self, &mut open_recent);
                                        });
                                    });
                                } else {
                                    draw_hero_actions(ui, self, &mut open_recent);
                                    ui.add_space(16.0);
                                    draw_hero_board(ui, self, max_w.min(440.0), &mut open_recent);
                                }
                            },
                        );
                    });
                });
            });

        if resume_ckpt {
            self.resume_review_from_checkpoint();
        } else if discard_ckpt {
            checkpoint::clear_checkpoint();
            self.pending_checkpoint = None;
        } else if let Some(entry) = open_recent {
            self.open_history_entry(entry);
            self.right_tab = super::RightTab::Review;
        }
    }

    pub(super) fn draw_review_hub_screen(&mut self, ctx: &egui::Context) {
        let lang = self.settings.language;
        let title = tr(lang, "review_game");
        self.draw_screen_topbar(ctx, "review_hub_top", &format!("Home  >  {title}"), |app, ui| {
            ui.label(RichText::new(tr(lang, "review_game_sub")).small().color(TEXT_DIM));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui
                    .add(
                        egui::Button::new(
                            RichText::new(tr(lang, "batch_summary"))
                                .strong()
                                .color(Color32::WHITE),
                        )
                        .fill(rukh::theme::COLOR_INFO),
                    )
                    .clicked()
                {
                    app.go_to_screen(Screen::BatchSummary);
                }
            });
        });

        egui::CentralPanel::default()
            .frame(rukh::theme::page_frame())
            .show(ctx, |ui| {
                let avail_w = ui.available_width();
                let max_w = (avail_w - 8.0).min(980.0).max(120.0);
                let avail_h = ui.available_height();
                ui.set_clip_rect(ui.max_rect());
                ui.vertical_centered(|ui| {
                    ui.allocate_ui_with_layout(Vec2::new(max_w, avail_h), Layout::top_down(Align::LEFT), |ui| {
                        ui.set_max_width(max_w);
                        // Top bar: Review Engine + Preset + Depth (wraps cleanly in windowed mode).
                        egui::Frame::new()
                            .fill(PANEL_BG)
                            .stroke(Stroke::new(1.0_f32, rukh::theme::BORDER_SUBTLE))
                            .corner_radius(CornerRadius::same(rukh::theme::RADIUS_LG))
                            .inner_margin(rukh::theme::SPACE_MD)
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.horizontal_wrapped(|ui| {
                                    ui.spacing_mut().item_spacing = Vec2::new(rukh::theme::SPACE_SM, rukh::theme::SPACE_SM);
                                    ui.label(RichText::new("Engine:").strong().color(TEXT_DIM));
                                    let mut picked = self.engine_choice.clone();
                                    egui::ComboBox::from_id_salt("review_hub_eng")
                                        .width(220.0)
                                        .selected_text(format!(
                                            "{} ({})",
                                            picked.label(),
                                            super::engine_est_elo(&picked)
                                        ))
                                        .show_ui(ui, |ui| {
                                            for c in &self.available_engines {
                                                let eid = match c {
                                                    rukh::engine::EngineChoice::Pro => "rukh_pro",
                                                    rukh::engine::EngineChoice::Lite => "rukh_lite",
                                                    rukh::engine::EngineChoice::Uci(p) => {
                                                        let s = p.to_string_lossy().to_lowercase();
                                                        if s.contains("stockfish") { "stockfish" }
                                                        else if s.contains("berserk") { "berserk" }
                                                        else if s.contains("koivisto") { "koivisto" }
                                                        else if s.contains("rubichess") { "rubichess" }
                                                        else if s.contains("ethereal") { "ethereal" }
                                                        else if s.contains("weiss") { "weiss" }
                                                        else if s.contains("igel") { "igel" }
                                                        else if s.contains("seer") { "seer" }
                                                        else if s.contains("clover") { "clover" }
                                                        else if s.contains("obsidian") { "obsidian" }
                                                        else if s.contains("patricia") { "patricia" }
                                                        else if s.contains("rodent") { "rodent" }
                                                        else if s.contains("zahak") { "zahak" }
                                                        else if s.contains("viridithas") { "viridithas" }
                                                        else { "uci" }
                                                    }
                                                };
                                                let selected = *c == picked;
                                                ui.horizontal(|ui| {
                                                    super::modals_ui::draw_engine_avatar(
                                                        ui,
                                                        eid,
                                                        20.0,
                                                        self.menu_icons.stockfish.as_ref(),
                                                        self.app_icon_tex.as_ref(),
                                                    );
                                                    let lbl = format!("{}  ({})", c.label(), super::engine_est_elo(c));
                                                    if ui.selectable_label(selected, lbl).clicked() {
                                                        picked = c.clone();
                                                    }
                                                });
                                            }
                                        });
                                    if picked != self.engine_choice {
                                        self.switch_engine(picked);
                                    }
                                    ui.label(RichText::new("Preset:").strong().color(TEXT_DIM));
                                    let cur_preset = self.settings.review_preset;
                                    egui::ComboBox::from_id_salt("review_hub_preset")
                                        .width(170.0)
                                        .selected_text(cur_preset.label())
                                        .show_ui(ui, |ui| {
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
                                    ui.label(RichText::new("Depth:").strong().color(TEXT_DIM));
                                    ui.spacing_mut().slider_width = 150.0;
                                    if ui.add(egui::Slider::new(&mut self.review_depth, 6..=24).trailing_fill(true)).changed() {
                                        self.settings.review_preset = rukh::settings::ReviewPreset::Custom;
                                        self.settings.review_depth = self.review_depth;
                                        self.settings.save();
                                    }
                                });
                            });

                        ui.add_space(rukh::theme::SPACE_MD);

                        // Website selector cards matching the clean dark rounded design.
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = rukh::theme::SPACE_XS;
                            ui.label(RichText::new("Website").strong().size(14.5).color(Color32::WHITE));
                            ui.label(RichText::new("*").strong().size(14.5).color(Color32::from_rgb(230, 75, 70)));
                        });
                        ui.add_space(rukh::theme::SPACE_SM);
                        let tab_gap = rukh::theme::SPACE_MD;
                        let avail_tabs_w = ui.available_width().max(120.0);
                        let stack_tabs = avail_tabs_w < 460.0;
                        let li_ic = self.menu_icons.lichess.as_ref().map(|t| t.id());
                        let cc_ic = self.menu_icons.chesscom.as_ref().map(|t| t.id());
                        let pgn_ic = self.menu_icons.pgn_link.as_ref().map(|t| t.id());
                        let tabs = [
                            (ImportTab::Lichess, "Lichess", li_ic, Color32::from_rgb(34, 139, 230)),
                            (ImportTab::ChessCom, "Chess.com", cc_ic, ACCENT),
                            (ImportTab::PgnOrUrl, "URL / PGN", pgn_ic, Color32::from_rgb(90, 145, 220)),
                        ];
                        let card_inner_w = if stack_tabs {
                            (avail_tabs_w - 30.0).max(80.0)
                        } else {
                            (((avail_tabs_w - tab_gap * 2.0) / 3.0) - 30.0).max(80.0)
                        };
                        let draw_site_card = |ui: &mut Ui, tab: ImportTab, label: &str, icon: Option<egui::TextureId>, col: Color32, import_tab: &mut ImportTab, import_user: &mut String, import_results: &mut Vec<ImportedSummary>, import_err: &mut Option<String>| {
                            let active = *import_tab == tab;
                            let fill = if active {
                                Color32::from_rgb(28, 31, 36)
                            } else {
                                Color32::from_rgb(25, 27, 31)
                            };
                            let stroke = if active {
                                Stroke::new(1.8_f32, col)
                            } else {
                                Stroke::new(1.0_f32, Color32::from_rgb(60, 64, 70))
                            };
                            let resp = egui::Frame::new()
                                .fill(fill)
                                .stroke(stroke)
                                .corner_radius(CornerRadius::same(rukh::theme::RADIUS_MD))
                                .inner_margin(egui::Margin::symmetric(rukh::theme::SPACE_LG as i8, rukh::theme::SPACE_MD as i8))
                                .show(ui, |ui| {
                                    ui.set_min_width(card_inner_w);
                                    ui.set_max_width(card_inner_w);
                                    ui.set_min_height(rukh::theme::BTN_MD);
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = rukh::theme::SPACE_SM;
                                        if let Some(tex_id) = icon {
                                            ui.image((tex_id, Vec2::splat(26.0)));
                                        }
                                        ui.add(
                                            egui::Label::new(
                                                RichText::new(label)
                                                    .size(15.0)
                                                    .color(if active { Color32::WHITE } else { Color32::from_rgb(205, 210, 218) }),
                                            )
                                            .truncate(),
                                        );
                                    });
                                })
                                .response
                                .interact(Sense::click());
                            if resp.hovered() {
                                ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                            }
                            if resp.clicked() && *import_tab != tab {
                                *import_tab = tab;
                                import_user.clear();
                                import_results.clear();
                                *import_err = None;
                            }
                        };
                        if stack_tabs {
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = rukh::theme::SPACE_SM;
                                for (tab, label, icon, col) in tabs {
                                    draw_site_card(ui, tab, label, icon, col, &mut self.import_tab, &mut self.import_user, &mut self.import_results, &mut self.import_err);
                                }
                            });
                        } else {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = tab_gap;
                                for (tab, label, icon, col) in tabs {
                                    draw_site_card(ui, tab, label, icon, col, &mut self.import_tab, &mut self.import_user, &mut self.import_results, &mut self.import_err);
                                }
                            });
                        }

                        ui.add_space(rukh::theme::SPACE_MD);

                        // Full-height import & games list panel spanning cleanly under all 3 platform cards.
                        let remaining_h = ui.available_height().max(260.0);
                        egui::Frame::new()
                            .fill(PANEL_BG)
                            .stroke(Stroke::new(1.0_f32, rukh::theme::BORDER_SUBTLE))
                            .corner_radius(CornerRadius::same(rukh::theme::RADIUS_LG))
                            .inner_margin(rukh::theme::SPACE_MD)
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.set_min_height((remaining_h - 30.0).max(220.0));
                                let visible_starred: Vec<(bool, String)> = match self.import_tab {
                                    ImportTab::Lichess => self.starred_users.iter().filter(|(is_li, _)| *is_li).cloned().collect(),
                                    ImportTab::ChessCom => self.starred_users.iter().filter(|(is_li, _)| !*is_li).cloned().collect(),
                                    ImportTab::PgnOrUrl => Vec::new(),
                                };
                                if !visible_starred.is_empty() {
                                    let busy = self.import_rx.is_some();
                                    let mut to_remove: Option<(bool, String)> = None;
                                    let mut to_load: Option<(bool, String)> = None;
                                    ui.horizontal_wrapped(|ui| {
                                        for (is_li, uname) in &visible_starred {
                                            let is_li = *is_li;
                                            let plat_name = if is_li { "Lichess" } else { "Chess.com" };
                                            let plat_col = if is_li { Color32::from_rgb(70, 145, 165) } else { ACCENT };
                                            let ql_lbl = RichText::new(format!("{uname} ({plat_name})"))
                                                .strong()
                                                .size(13.0)
                                                .color(Color32::WHITE);
                                            let icon = if is_li {
                                                &self.menu_icons.lichess
                                            } else {
                                                &self.menu_icons.chesscom
                                            };
                                            let frame_resp = egui::Frame::new()
                                                .fill(rukh::theme::STARRED_BG)
                                                .stroke(Stroke::new(1.0_f32, plat_col))
                                                .corner_radius(CornerRadius::same(rukh::theme::RADIUS_SM))
                                                .inner_margin(egui::Margin::symmetric(8, 4))
                                                .show(ui, |ui| {
                                                    ui.set_min_height(22.0);
                                                    ui.horizontal(|ui| {
                                                        ui.spacing_mut().item_spacing.x = rukh::theme::SPACE_SM;
                                                        let (badge_rect, _) = ui.allocate_exact_size(Vec2::splat(22.0), Sense::hover());
                                                        ui.painter().circle_filled(
                                                            badge_rect.center(),
                                                            11.0,
                                                            Color32::from_rgb(38, 36, 33),
                                                        );
                                                        if let Some(tex) = icon {
                                                            let img_rect = egui::Rect::from_center_size(badge_rect.center(), Vec2::splat(15.0));
                                                            ui.painter().image(
                                                                tex.id(),
                                                                img_rect,
                                                                egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                                                                Color32::WHITE,
                                                            );
                                                        }
                                                        ui.label(ql_lbl);
                                                    });
                                                });
                                            let resp = ui.interact(
                                                frame_resp.response.rect,
                                                ui.id().with(("starred_user", is_li, uname)),
                                                if busy { Sense::hover() } else { Sense::click() },
                                            );
                                            if resp.hovered() && !busy {
                                                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                                            }
                                            if resp.clicked() {
                                                to_load = Some((is_li, uname.clone()));
                                            }
                                            resp.context_menu(|ui| {
                                                if ui.button("Delete").clicked() {
                                                    to_remove = Some((is_li, uname.clone()));
                                                    ui.close_menu();
                                                }
                                            });
                                            ui.add_space(4.0);
                                        }
                                    });
                                    if let Some((is_li, uname)) = to_remove {
                                        self.toggle_starred_user(is_li, &uname);
                                    }
                                    if let Some((is_li, uname)) = to_load {
                                        if !self.settings.allow_internet {
                                            self.set_toast("Internet access is disabled. Enable it in Settings -> General.", true);
                                        } else {
                                            self.import_tab = if is_li { ImportTab::Lichess } else { ImportTab::ChessCom };
                                            self.import_user = uname.clone();
                                            self.import_results.clear();
                                            self.import_err = None;
                                            let (tx, rx) = mpsc::channel();
                                            std::thread::spawn(move || {
                                                let res = if is_li {
                                                    lichess::fetch_user_games(&uname, 20)
                                                } else {
                                                    chesscom::fetch_user_games(&uname, 20)
                                                };
                                                let _ = tx.send(res);
                                            });
                                            self.import_rx = Some(rx);
                                        }
                                    }
                                    ui.add_space(8.0);
                                }
                                if self.import_rx.is_some() {
                                    ui.add_space(rukh::theme::SPACE_SM);
                                    let sk_w = ui.available_width().max(120.0);
                                    rukh::theme::skeleton_bar(ui, sk_w * 0.92, 16.0);
                                    ui.add_space(rukh::theme::SPACE_XS);
                                    rukh::theme::skeleton_bar(ui, sk_w * 0.78, 16.0);
                                    ui.add_space(rukh::theme::SPACE_SM);
                                }
                                let list_h = (remaining_h - 175.0).max(240.0);
                                self.draw_import_body(ui, list_h);
                            });
                    });
                });
            });
    }
}
