//! Upgraded Visual Board Editor (#41): Drag & Drop on board and from palette,
//! castling rights, en passant target, bidirectional FEN, flip, and direct
//! Analyze / Play vs Engine actions.

use super::{RukhApp, Screen};
use eframe::egui::{self, Color32, CornerRadius, Pos2, RichText, ScrollArea, Sense, Stroke, Vec2};
use rukh::game::GameRecord;
use rukh::i18n::{shape_if_ar, tr};
use rukh::theme::{
    page_frame, theme_by_name_with_plugins, ACCENT, BTN_MD, BTN_SM, PANEL_BG_DARK, RADIUS_MD,
    RADIUS_SM, SPACE_MD, SPACE_SM, SPACE_XS, TEXT_DIM,
};
use shakmaty::fen::Fen;
use shakmaty::{Bitboard, CastlingMode, Chess, Color, EnPassantMode, File, FromSetup, Rank, Role, Setup, Square};

impl RukhApp {
    pub(super) fn sync_custom_fen(&mut self) {
        let setup = Setup {
            board: self.custom_board.clone(),
            turn: self.custom_turn,
            castling_rights: self.custom_castling_bitboard(),
            ep_square: self.custom_ep_sq,
            halfmoves: 0,
            fullmoves: std::num::NonZeroU32::new(1).unwrap(),
            ..Default::default()
        };
        if let Ok(pos) = Chess::from_setup(setup, CastlingMode::Standard) {
            self.custom_fen_edit = Fen::from_position(pos, EnPassantMode::Legal).to_string();
        }
    }

    pub(super) fn custom_castling_bitboard(&self) -> Bitboard {
        let mut bb = Bitboard::EMPTY;
        if self.custom_castling[0] {
            bb.add(Square::H1);
        }
        if self.custom_castling[1] {
            bb.add(Square::A1);
        }
        if self.custom_castling[2] {
            bb.add(Square::H8);
        }
        if self.custom_castling[3] {
            bb.add(Square::A8);
        }
        bb
    }

    pub(super) fn load_custom_from_fen(&mut self, fen_str: &str) -> Result<(), String> {
        let fen = Fen::from_ascii(fen_str.trim().as_bytes()).map_err(|e| format!("Bad FEN: {e}"))?;
        let setup = fen.as_setup();
        self.push_custom_undo();
        self.custom_board = setup.board.clone();
        self.custom_turn = setup.turn;
        self.custom_castling = [
            setup.castling_rights.contains(Square::H1),
            setup.castling_rights.contains(Square::A1),
            setup.castling_rights.contains(Square::H8),
            setup.castling_rights.contains(Square::A8),
        ];
        self.custom_ep_sq = setup.ep_square;
        self.custom_fen_edit = fen_str.trim().to_string();
        Ok(())
    }

    pub(super) fn draw_custom_pos_modal(&mut self, ctx: &egui::Context) {
        let lang = self.settings.language;
        let title = shape_if_ar(lang, if lang.is_ar() { "محرر الوضعيات المخصصة" } else { "Custom Position Editor" });
        let screen = ctx.screen_rect();
        let win_w = (screen.width() - 220.0).clamp(580.0, 1080.0);
        self.draw_screen_topbar(ctx, "custom_pos_top", &format!("Home  >  {title}"), |_app, ui| {
            ui.label(
                RichText::new("Build any position, edit turn/castling/EP, or paste a FEN")
                    .small()
                    .color(TEXT_DIM),
            );
        });
        egui::CentralPanel::default()
            .frame(page_frame())
            .show(ctx, |ui| {
                ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                    ui.vertical_centered(|ui| {
                        ui.allocate_ui_with_layout(Vec2::new(win_w, 0.0), egui::Layout::top_down(egui::Align::LEFT), |ui| {
                            rukh::theme::card_frame().show(ui, |ui| {
                                ui.set_width(ui.available_width());
                    ui.label(
                        RichText::new(shape_if_ar(
                            lang,
                            if lang.is_ar() {
                                "اسحب وأفلت القطع على الرقعة، أو اختر قطعة وانقر المربع، أو اسحبها خارج الرقعة لحذفها:"
                            } else {
                                "Drag & drop pieces on the board, click squares with a brush, or drag off-board to erase:"
                            },
                        ))
                        .small()
                        .color(TEXT_DIM),
                    );
                    ui.add_space(SPACE_SM);

                    let white_pieces = [
                        Color::White.king(),
                        Color::White.queen(),
                        Color::White.rook(),
                        Color::White.bishop(),
                        Color::White.knight(),
                        Color::White.pawn(),
                    ];
                    let black_pieces = [
                        Color::Black.king(),
                        Color::Black.queen(),
                        Color::Black.rook(),
                        Color::Black.bishop(),
                        Color::Black.knight(),
                        Color::Black.pawn(),
                    ];
                    self.atlas.prepare(ctx, 36.0 * ctx.pixels_per_point());

                    let mut changed = false;
                    if !ctx.wants_keyboard_input() {
                        let (undo_k, redo_k) = ctx.input(|i| {
                            let cmd = i.modifiers.ctrl || i.modifiers.command;
                            (
                                cmd && !i.modifiers.alt && !i.modifiers.shift && i.key_pressed(egui::Key::Z),
                                cmd && !i.modifiers.alt && (i.key_pressed(egui::Key::Y) || (i.modifiers.shift && i.key_pressed(egui::Key::Z))),
                            )
                        });
                        if undo_k {
                            if let Some(prev) = self.custom_undo_stack.pop() {
                                self.custom_redo_stack.push(self.custom_board.clone());
                                self.custom_board = prev;
                                self.custom_dragging = None;
                                changed = true;
                            }
                        } else if redo_k {
                            if let Some(next) = self.custom_redo_stack.pop() {
                                self.custom_undo_stack.push(self.custom_board.clone());
                                self.custom_board = next;
                                self.custom_dragging = None;
                                changed = true;
                            }
                        }
                    }
                    let max_board_by_w = (win_w - 310.0).max(260.0);
                    let max_board_by_h = (screen.height() - 160.0).clamp(320.0, 620.0);
                    let sq_sz = (max_board_by_w.min(max_board_by_h) / 8.0).floor().max(32.0);
                    let board_px = sq_sz * 8.0;
                    self.atlas.prepare(ctx, sq_sz * 0.92 * ctx.pixels_per_point());

                    ui.horizontal(|ui| {
                        // Left column: interactive 8x8 editor board with drag & drop.
                        let (rect, resp) = ui.allocate_exact_size(Vec2::splat(board_px), Sense::click_and_drag());
                        let painter = ui.painter_at(rect);
                        let theme = theme_by_name_with_plugins(&self.settings.theme_name, &self.plugins.themes);
                        let flipped = self.custom_flipped;

                        let sq_rect = |sq: Square| {
                            let f = u32::from(sq.file()) as f32;
                            let r = u32::from(sq.rank()) as f32;
                            let col = if flipped { 7.0 - f } else { f };
                            let row = if flipped { r } else { 7.0 - r };
                            egui::Rect::from_min_size(
                                Pos2::new(rect.left() + col * sq_sz, rect.top() + row * sq_sz),
                                Vec2::splat(sq_sz),
                            )
                        };
                        let pos_to_sq = |p: Pos2| -> Option<Square> {
                            if !rect.contains(p) {
                                return None;
                            }
                            let c = ((p.x - rect.left()) / sq_sz).floor() as i32;
                            let r = ((p.y - rect.top()) / sq_sz).floor() as i32;
                            if !(0..8).contains(&c) || !(0..8).contains(&r) {
                                return None;
                            }
                            let f = if flipped { 7 - c } else { c } as u32;
                            let rk = if flipped { r } else { 7 - r } as u32;
                            Some(Square::from_coords(File::new(f), Rank::new(rk)))
                        };

                        for idx in 0..64u32 {
                            let sq = Square::new(idx);
                            let r = sq_rect(sq);
                            painter.rect_filled(r, 0.0, if sq.is_light() { theme.light } else { theme.dark });
                            if let Some((Some(from_sq), _)) = self.custom_dragging {
                                if from_sq == sq {
                                    continue;
                                }
                            }
                            if let Some(p) = self.custom_board.piece_at(sq) {
                                if let Some(tex) = self.atlas.texture(p) {
                                    painter.image(
                                        tex.id(),
                                        r.shrink(2.0),
                                        egui::Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                                        Color32::WHITE,
                                    );
                                }
                            }
                        }
                        painter.rect_stroke(rect, 0.0, Stroke::new(1.0_f32, Color32::from_gray(70)), egui::StrokeKind::Outside);
                        // Coordinates on editor board edges.
                        let cfont = egui::FontId::proportional((sq_sz * 0.2).clamp(8.5, 11.5));
                        for i in 0..8u32 {
                            let r_sq = Square::from_coords(File::new(if flipped { 7 } else { 0 }), Rank::new(i));
                            let rr = sq_rect(r_sq);
                            let rc = if r_sq.is_light() { theme.coord_on_light } else { theme.coord_on_dark };
                            painter.text(rr.left_top() + Vec2::new(2.0, 1.0), egui::Align2::LEFT_TOP, Rank::new(i).char(), cfont.clone(), rc);
                            let f_sq = Square::from_coords(File::new(i), Rank::new(if flipped { 7 } else { 0 }));
                            let fr = sq_rect(f_sq);
                            let fc = if f_sq.is_light() { theme.coord_on_light } else { theme.coord_on_dark };
                            painter.text(fr.right_bottom() - Vec2::new(2.0, 1.0), egui::Align2::RIGHT_BOTTOM, File::new(i).char(), cfont.clone(), fc);
                        }

                        if resp.secondary_clicked() {
                            if let Some(sq) = resp.interact_pointer_pos().and_then(pos_to_sq) {
                                if self.custom_board.piece_at(sq).is_some() {
                                    self.push_custom_undo();
                                    self.custom_board.discard_piece_at(sq);
                                    changed = true;
                                }
                            }
                        }
                        if resp.drag_started_by(egui::PointerButton::Primary) {
                            if let Some(sq) = resp.interact_pointer_pos().and_then(pos_to_sq) {
                                if let Some(p) = self.custom_board.piece_at(sq) {
                                    self.custom_dragging = Some((Some(sq), p));
                                }
                            }
                        }

                        // Finish drag (either from palette or from board square).
                        if let Some((from_opt, piece)) = self.custom_dragging {
                            if let Some(p) = ctx.pointer_latest_pos() {
                                if let Some(tex) = self.atlas.texture(piece) {
                                    let dr = egui::Rect::from_center_size(p, Vec2::splat(sq_sz * 0.95));
                                    ctx.layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::new("custom_drag_piece")))
                                        .image(
                                            tex.id(),
                                            dr,
                                            egui::Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                                            Color32::WHITE,
                                        );
                                }
                            }
                            if !ctx.input(|i| i.pointer.primary_down()) {
                                let drop_sq = ctx.pointer_latest_pos().and_then(pos_to_sq);
                                if from_opt != drop_sq {
                                    self.push_custom_undo();
                                    if let Some(from_sq) = from_opt {
                                        self.custom_board.discard_piece_at(from_sq);
                                    }
                                    if let Some(target_sq) = drop_sq {
                                        if piece.role == Role::King {
                                            if let Some(old_k) = self.custom_board.king_of(piece.color) {
                                                self.custom_board.discard_piece_at(old_k);
                                            }
                                        }
                                        self.custom_board.set_piece_at(target_sq, piece);
                                    }
                                    changed = true;
                                }
                                self.custom_dragging = None;
                            }
                        } else if resp.clicked_by(egui::PointerButton::Primary) {
                            if let Some(sq) = resp.interact_pointer_pos().and_then(pos_to_sq) {
                                self.push_custom_undo();
                                match self.custom_brush {
                                    Some(p) => {
                                        if p.role == Role::King {
                                            if let Some(old_k) = self.custom_board.king_of(p.color) {
                                                self.custom_board.discard_piece_at(old_k);
                                            }
                                        }
                                        self.custom_board.set_piece_at(sq, p);
                                    }
                                    None => {
                                        self.custom_board.discard_piece_at(sq);
                                    }
                                }
                                changed = true;
                            }
                        }

                        ui.add_space(SPACE_MD);

                        // Right column: 2x6 piece palette + Erase + Turn/Castling/EP/Utilities.
                        ui.vertical(|ui| {
                            egui::Frame::new()
                                .fill(PANEL_BG_DARK)
                                .corner_radius(CornerRadius::same(RADIUS_MD))
                                .inner_margin(SPACE_SM)
                                .show(ui, |ui| {
                                    for row in [white_pieces, black_pieces] {
                                        ui.horizontal(|ui| {
                                            ui.spacing_mut().item_spacing.x = SPACE_XS;
                                            for p in row {
                                                let selected = self.custom_brush == Some(p);
                                                let (r, resp) = ui.allocate_exact_size(Vec2::splat(32.0), Sense::click_and_drag());
                                                ui.painter().rect_filled(
                                                    r,
                                                    CornerRadius::same(RADIUS_SM),
                                                    if selected { ACCENT } else { Color32::from_rgb(38, 36, 33) },
                                                );
                                                if let Some(tex) = self.atlas.texture(p) {
                                                    ui.painter().image(
                                                        tex.id(),
                                                        r.shrink(3.0),
                                                        egui::Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                                                        Color32::WHITE,
                                                    );
                                                }
                                                if resp.clicked() {
                                                    self.custom_brush = Some(p);
                                                }
                                                if resp.drag_started() {
                                                    self.custom_brush = Some(p);
                                                    self.custom_dragging = Some((None, p));
                                                }
                                            }
                                        });
                                        ui.add_space(4.0);
                                    }
                                    if ui
                                        .add(
                                            egui::Button::new(RichText::new(shape_if_ar(lang, if lang.is_ar() { "مسح" } else { "Erase" })).strong())
                                                .fill(if self.custom_brush.is_none() {
                                                    Color32::from_rgb(185, 65, 60)
                                                } else {
                                                    Color32::from_rgb(38, 36, 33)
                                                })
                                                .min_size(Vec2::new(ui.available_width().max(120.0), BTN_SM)),
                                        )
                                        .clicked()
                                    {
                                        self.custom_brush = None;
                                    }
                                });

                            ui.add_space(SPACE_SM);
                            ui.horizontal_wrapped(|ui| {
                                ui.label(shape_if_ar(lang, if lang.is_ar() { "الدور:" } else { "Turn:" }));
                                changed |= ui.radio_value(&mut self.custom_turn, Color::White, "White").changed();
                                changed |= ui.radio_value(&mut self.custom_turn, Color::Black, "Black").changed();
                            });

                            ui.horizontal_wrapped(|ui| {
                                ui.label("Castling:");
                                changed |= ui.checkbox(&mut self.custom_castling[0], "K").changed();
                                changed |= ui.checkbox(&mut self.custom_castling[1], "Q").changed();
                                changed |= ui.checkbox(&mut self.custom_castling[2], "k").changed();
                                changed |= ui.checkbox(&mut self.custom_castling[3], "q").changed();
                            });

                            ui.horizontal(|ui| {
                                ui.label("En Passant:");
                                let ep_lbl = self
                                    .custom_ep_sq
                                    .map(|s| s.to_string())
                                    .unwrap_or_else(|| "-".into());
                                egui::ComboBox::from_id_salt("custom_ep_box")
                                    .width(64.0)
                                    .selected_text(ep_lbl)
                                    .show_ui(ui, |ui| {
                                        if ui.selectable_value(&mut self.custom_ep_sq, None, "-").changed() {
                                            changed = true;
                                        }
                                        for r in [Rank::Third, Rank::Sixth] {
                                            for f in File::ALL {
                                                let sq = Square::from_coords(f, r);
                                                if ui.selectable_value(&mut self.custom_ep_sq, Some(sq), sq.to_string()).changed() {
                                                    changed = true;
                                                }
                                            }
                                        }
                                    });
                            });

                            ui.add_space(4.0);
                            ui.horizontal_wrapped(|ui| {
                                if ui.button(tr(lang, "flip")).clicked() {
                                    self.custom_flipped = !self.custom_flipped;
                                }
                                if ui.button("Kings Only").clicked() {
                                    self.push_custom_undo();
                                    let mut b = shakmaty::Board::empty();
                                    b.set_piece_at(Square::E1, Color::White.king());
                                    b.set_piece_at(Square::E8, Color::Black.king());
                                    self.custom_board = b;
                                    self.custom_castling = [false; 4];
                                    self.custom_ep_sq = None;
                                    changed = true;
                                }
                                if ui.button("Start Pos").clicked() {
                                    self.push_custom_undo();
                                    self.custom_board = shakmaty::Board::default();
                                    self.custom_turn = Color::White;
                                    self.custom_castling = [true; 4];
                                    self.custom_ep_sq = None;
                                    changed = true;
                                }
                                if ui
                                    .add_enabled(!self.custom_undo_stack.is_empty(), egui::Button::new("Undo"))
                                    .on_hover_text("Undo board edit (Ctrl+Z)")
                                    .clicked()
                                {
                                    if let Some(prev) = self.custom_undo_stack.pop() {
                                        self.custom_redo_stack.push(self.custom_board.clone());
                                        self.custom_board = prev;
                                        self.custom_dragging = None;
                                        changed = true;
                                    }
                                }
                                if ui
                                    .add_enabled(!self.custom_redo_stack.is_empty(), egui::Button::new("Redo"))
                                    .on_hover_text("Redo board edit (Ctrl+Y)")
                                    .clicked()
                                {
                                    if let Some(next) = self.custom_redo_stack.pop() {
                                        self.custom_undo_stack.push(self.custom_board.clone());
                                        self.custom_board = next;
                                        self.custom_dragging = None;
                                        changed = true;
                                    }
                                }
                            });
                            ui.add_space(4.0);
                            let fen_open_id = egui::Id::new("custom_pos_fen_open");
                            let mut fen_open = ctx.data(|d| d.get_temp::<bool>(fen_open_id).unwrap_or(false));
                            if ui
                                .button(if fen_open { "▲  FEN" } else { "▼  FEN" })
                                .on_hover_text("Toggle FEN import / export")
                                .clicked()
                            {
                                fen_open = !fen_open;
                                ctx.data_mut(|d| d.insert_temp(fen_open_id, fen_open));
                            }
                            if fen_open {
                                ui.add_space(4.0);
                                let fen_resp = ui.add(
                                    egui::TextEdit::singleline(&mut self.custom_fen_edit)
                                        .desired_width(240.0),
                                );
                                ui.horizontal(|ui| {
                                    if ui.button("Clear").on_hover_text("Clear FEN input").clicked() {
                                        self.custom_fen_edit.clear();
                                        self.custom_fen_err = None;
                                    }
                                    if ui.button("Apply").clicked()
                                        || (fen_resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)))
                                    {
                                        let txt = self.custom_fen_edit.clone();
                                        match self.load_custom_from_fen(&txt) {
                                            Ok(()) => self.custom_fen_err = None,
                                            Err(e) => self.custom_fen_err = Some(e),
                                        }
                                    }
                                });
                                if let Some(err) = &self.custom_fen_err {
                                    ui.label(RichText::new(err).small().color(Color32::LIGHT_RED));
                                }
                            }
                        });
                    });

                    if changed {
                        self.custom_fen_err = None;
                        self.sync_custom_fen();
                    }

                    // Validate legality.
                    let has_wk = self.custom_board.king_of(Color::White).is_some();
                    let has_bk = self.custom_board.king_of(Color::Black).is_some();
                    let setup = Setup {
                        board: self.custom_board.clone(),
                        turn: self.custom_turn,
                        castling_rights: self.custom_castling_bitboard(),
                        ep_square: self.custom_ep_sq,
                        halfmoves: 0,
                        fullmoves: std::num::NonZeroU32::new(1).unwrap(),
                        ..Default::default()
                    };
                    let legal_pos = if has_wk && has_bk {
                        Chess::from_setup(setup, CastlingMode::Standard)
                            .map_err(|e| format!("Illegal position: {e}"))
                    } else {
                        Err("Both White and Black kings must exist on the board.".to_string())
                    };

                    ui.add_space(SPACE_SM);
                    match &legal_pos {
                        Ok(pos) => {
                            ui.horizontal_wrapped(|ui| {
                                ui.label("Play as:");
                                ui.radio_value(&mut self.custom_play_side, Color::White, "White");
                                ui.radio_value(&mut self.custom_play_side, Color::Black, "Black");
                            });
                            ui.add_space(4.0);
                            ui.horizontal_wrapped(|ui| {
                                if ui
                                    .add(
                                        egui::Button::new(RichText::new("Analyze Position").strong().color(Color32::WHITE))
                                            .fill(ACCENT)
                                            .min_size(Vec2::new(160.0, BTN_MD)),
                                    )
                                    .clicked()
                                {
                                    self.reset_workspace_modes();
                                    self.set_analysis_mode(true);
                                    self.load_game(GameRecord::new_free(pos.clone()));
                                    self.go_to_screen(Screen::Workspace);
                                    self.show_custom_pos = false;
                                }
                                if ui
                                    .add(
                                        egui::Button::new(RichText::new("Play vs Engine").strong().color(Color32::WHITE))
                                            .fill(Color32::from_rgb(56, 110, 175))
                                            .min_size(Vec2::new(150.0, BTN_MD)),
                                    )
                                    .clicked()
                                {
                                    let human_side = self.custom_play_side;
                                    self.reset_workspace_modes();
                                    self.play_vs_engine = Some(human_side);
                                    self.set_analysis_mode(false);
                                    self.load_game(GameRecord::new_free(pos.clone()));
                                    self.flipped = human_side == Color::Black;
                                    self.maybe_trigger_engine_move();
                                    self.go_to_screen(Screen::Workspace);
                                    self.show_custom_pos = false;
                                }
                            });
                        }
                        Err(err) => {
                            ui.label(RichText::new(err).small().color(Color32::LIGHT_RED));
                        }
                    }
                            });
                        });
                    });
                });
            });
    }
}
