//! Interactive chess board widget:
//! - Crisp large pieces (92% of square) from PieceAtlas
//! - Last-move, check, legal-target, and selection highlights
//! - Square-control heatmap overlay (unique feature)
//! - Best-move arrow, threat arrow, and user right-click arrows/highlights
//! - Move classification badge in the corner of the destination square
//! - Vertical evaluation bar with smooth score mapping

use crate::accessibility::{self, ColorblindMode};
use crate::badges::BadgeAtlas;
use crate::engine::Score;
use crate::game::move_squares;
use crate::pieces::PieceAtlas;
use crate::review::MoveClass;
use crate::theme::BoardTheme;
use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontId, Painter, Pos2, Rect, Sense, Shape, Stroke, Ui,
    Vec2,
};
use shakmaty::{Chess, Color, File, Move, Piece, Position, Rank, Role, Square};

#[derive(Clone, Debug)]
pub struct Arrow {
    pub from: Square,
    pub to: Square,
    pub color: Color32,
}

#[derive(Default)]
pub struct BoardState {
    pub selected: Option<Square>,
    pub dragging: Option<(Square, Piece)>,
    pub pending_promotion: Option<(Square, Square, Vec<Move>)>,
    pub right_drag_start: Option<Square>,
    pub user_arrows: Vec<Arrow>,
    pub user_marks: Vec<Square>,
    pub badge_anim: Option<(Square, MoveClass, f64)>,
}

impl BoardState {
    pub fn clear_annotations(&mut self) {
        self.user_arrows.clear();
        self.user_marks.clear();
    }
    pub fn reset_selection(&mut self) {
        self.selected = None;
        self.dragging = None;
        self.pending_promotion = None;
    }
}

#[derive(Clone, Debug)]
pub enum BoardAction {
    Move(Move),
    Premove(Square, Square),
    CancelPremoves,
}

pub struct BoardInput<'a> {
    pub pos: &'a Chess,
    pub flipped: bool,
    pub theme: BoardTheme,
    pub last_move: Option<(Square, Square)>,
    pub badge: Option<(Square, MoveClass)>,
    pub best_arrow: Option<(Square, Square)>,
    pub compare_arrow: Option<(Square, Square)>,
    pub threat_arrow: Option<(Square, Square)>,
    pub extra_arrows: Vec<Arrow>,
    pub show_heatmap: bool,
    pub show_hanging: bool,
    pub interactive: bool,
    pub human_color: Option<Color>,
    pub allow_premove: bool,
    pub allow_drag: bool,
    pub premoves: &'a [(Square, Square)],
    pub colorblind: ColorblindMode,
}

/// Draw the vertical evaluation bar.
pub fn draw_eval_bar(ui: &mut Ui, width: f32, height: f32, score: Option<Score>, flipped: bool) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
    let p = ui.painter_at(rect);

    let win = score.map(|s| s.win_percent() / 100.0).unwrap_or(0.5) as f32;
    let target_frac = win.clamp(0.03, 0.97);
    let white_frac = ui.ctx().animate_value_with_time(
        ui.id().with("eval_bar_smooth"),
        target_frac,
        0.25,
    );

    let white_col = Color32::from_rgb(240, 240, 236);
    let black_col = Color32::from_rgb(42, 40, 37);

    // Without flip: White at bottom, Black at top.
    let top_col = if flipped { white_col } else { black_col };
    let bot_col = if flipped { black_col } else { white_col };
    let top_frac = if flipped { white_frac } else { 1.0 - white_frac };

    let split_y = rect.top() + rect.height() * top_frac;
    let r_rad = CornerRadius::same(4);
    let top_rad = CornerRadius { nw: 4, ne: 4, sw: 0, se: 0 };
    let bot_rad = CornerRadius { nw: 0, ne: 0, sw: 4, se: 4 };
    p.rect_filled(Rect::from_min_max(rect.min, Pos2::new(rect.right(), split_y)), top_rad, top_col);
    p.rect_filled(Rect::from_min_max(Pos2::new(rect.left(), split_y), rect.max), bot_rad, bot_col);
    p.rect_stroke(rect, r_rad, Stroke::new(1.0_f32, Color32::from_gray(70)), egui::StrokeKind::Inside);

    if let Some(s) = score {
        let label = s.display();
        let white_winning = s.to_cp() >= 0;
        let put_bottom = white_winning ^ flipped;
        let y = if put_bottom { rect.bottom() - 11.0 } else { rect.top() + 11.0 };
        let fg = if put_bottom ^ flipped { black_col } else { white_col };
        let font_sz = (width * 0.38).clamp(8.5, 10.5);
        p.text(
            Pos2::new(rect.center().x, y),
            Align2::CENTER_CENTER,
            label,
            FontId::proportional(font_sz),
            fg,
        );
    }
}

/// Draw the 8x8 board and return a move if the user played one.
pub fn draw_board(
    ui: &mut Ui,
    size: f32,
    atlas: &mut PieceAtlas,
    badges: &mut BadgeAtlas,
    state: &mut BoardState,
    inp: &BoardInput,
) -> Option<BoardAction> {
    let sq_size = (size / 8.0).floor();
    let board_px = sq_size * 8.0;
    let ppp = ui.ctx().pixels_per_point();
    atlas.prepare(ui.ctx(), sq_size * 0.92 * ppp);
    badges.prepare(ui.ctx(), sq_size * 0.60 * ppp);

    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(board_px), Sense::click_and_drag());
    let painter = ui.painter_at(rect);

    let sq_rect = |sq: Square| -> Rect {
        let f = u32::from(sq.file()) as f32;
        let r = u32::from(sq.rank()) as f32;
        let col = if inp.flipped { 7.0 - f } else { f };
        let row = if inp.flipped { r } else { 7.0 - r };
        let min = Pos2::new(rect.left() + col * sq_size, rect.top() + row * sq_size);
        Rect::from_min_size(min, Vec2::splat(sq_size))
    };

    let pos_to_sq = |p: Pos2| -> Option<Square> {
        if !rect.contains(p) {
            return None;
        }
        let col = ((p.x - rect.left()) / sq_size).floor() as i32;
        let row = ((p.y - rect.top()) / sq_size).floor() as i32;
        if !(0..8).contains(&col) || !(0..8).contains(&row) {
            return None;
        }
        let f = if inp.flipped { 7 - col } else { col } as u32;
        let r = if inp.flipped { row } else { 7 - row } as u32;
        Some(Square::from_coords(File::new(f), Rank::new(r)))
    };

    let board = inp.pos.board();
    let occ = board.occupied();
    let check_king = if inp.pos.is_check() { board.king_of(inp.pos.turn()) } else { None };
    let legal = inp.pos.legal_moves();

    let eff_theme = accessibility::adjust_board_theme(inp.theme, inp.colorblind);
    let (best_col, cmp_col, threat_col) = accessibility::arrow_colors(inp.colorblind);
    let (hm_w, hm_b) = accessibility::heatmap_colors(inp.colorblind);

    // Pre-compute badge animation timing so a Brilliant move can tint its destination square underneath the piece.
    let badge_timing: Option<(Square, MoveClass, f32)> = if let Some((sq, class)) = inp.badge {
        let now = ui.input(|i| i.time);
        let start_time = match state.badge_anim {
            Some((prev_sq, prev_class, t))
                if prev_sq == sq
                    && !(prev_class != MoveClass::Brilliant && class == MoveClass::Brilliant) =>
            {
                state.badge_anim = Some((sq, class, t));
                t
            }
            _ => {
                state.badge_anim = Some((sq, class, now));
                now
            }
        };
        let elapsed = (now - start_time).max(0.0) as f32;
        if elapsed < 0.85 {
            ui.ctx().request_repaint();
        }
        Some((sq, class, elapsed))
    } else {
        state.badge_anim = None;
        None
    };

    // 1. Squares, last move, check, heatmap, user marks.
    for idx in 0..64u32 {
        let sq = Square::new(idx);
        let r = sq_rect(sq);
        let light = sq.is_light();
        let is_last = inp.last_move.map(|(a, b)| a == sq || b == sq).unwrap_or(false);
        let base = match (light, is_last) {
            (true, false) => eff_theme.light,
            (false, false) => eff_theme.dark,
            (true, true) => eff_theme.last_move_light,
            (false, true) => eff_theme.last_move_dark,
        };
        painter.rect_filled(r, 0.0, base);

        if let Some((bsq, MoveClass::Brilliant, belapsed)) = badge_timing {
            if bsq == sq {
                draw_brilliant_square_fill(&painter, r, belapsed, inp.colorblind);
            }
        }

        if inp.show_heatmap {
            let w_att = board.attacks_to(sq, Color::White, occ).count() as i32;
            let b_att = board.attacks_to(sq, Color::Black, occ).count() as i32;
            let diff = w_att - b_att;
            if diff != 0 {
                let alpha = (diff.abs() * 34).min(120) as u8;
                let col = if diff > 0 {
                    Color32::from_rgba_unmultiplied(hm_w.0, hm_w.1, hm_w.2, alpha)
                } else {
                    Color32::from_rgba_unmultiplied(hm_b.0, hm_b.1, hm_b.2, alpha)
                };
                painter.rect_filled(r, 0.0, col);
            }
        }

        if state.selected == Some(sq) {
            painter.rect_filled(r, 0.0, Color32::from_rgba_unmultiplied(255, 235, 80, 105));
        }
        if state.user_marks.contains(&sq) {
            painter.rect_filled(r, 0.0, Color32::from_rgba_unmultiplied(235, 97, 80, 140));
        }
        if check_king == Some(sq) {
            painter.circle_filled(r.center(), sq_size * 0.46, Color32::from_rgba_unmultiplied(220, 35, 35, 165));
        }

        if inp.show_hanging {
            if let Some(piece) = board.piece_at(sq) {
                if piece.role != Role::King {
                    let opp = piece.color.other();
                    let attacked = board.attacks_to(sq, opp, occ).any();
                    let defended = board.attacks_to(sq, piece.color, occ).any();
                    if attacked && !defended {
                        painter.rect_stroke(
                            r.shrink(2.0),
                            CornerRadius::same(4),
                            Stroke::new(2.5_f32, Color32::from_rgba_unmultiplied(235, 65, 60, 210)),
                            egui::StrokeKind::Inside,
                        );
                    }
                }
            }
        }
    }

    // 1b. Queued premove highlights (translucent red).
    for &(pf, pt) in inp.premoves {
        let premove_col = Color32::from_rgba_unmultiplied(215, 65, 60, 115);
        painter.rect_filled(sq_rect(pf), 0.0, premove_col);
        painter.rect_filled(sq_rect(pt), 0.0, premove_col);
    }

    // 2. Coordinates along bottom rank and left file.
    let coord_font = FontId::proportional((sq_size * 0.19).clamp(9.0, 14.0));
    for i in 0..8u32 {
        let rank_sq = Square::from_coords(File::new(if inp.flipped { 7 } else { 0 }), Rank::new(i));
        let r = sq_rect(rank_sq);
        let col = if rank_sq.is_light() { eff_theme.coord_on_light } else { eff_theme.coord_on_dark };
        painter.text(
            r.left_top() + Vec2::new(3.0, 2.0),
            Align2::LEFT_TOP,
            Rank::new(i).char(),
            coord_font.clone(),
            col,
        );

        let file_sq = Square::from_coords(File::new(i), Rank::new(if inp.flipped { 7 } else { 0 }));
        let r = sq_rect(file_sq);
        let col = if file_sq.is_light() { eff_theme.coord_on_light } else { eff_theme.coord_on_dark };
        painter.text(
            r.right_bottom() - Vec2::new(3.0, 2.0),
            Align2::RIGHT_BOTTOM,
            File::new(i).char(),
            coord_font.clone(),
            col,
        );
    }

    // 3. Pieces (large, 92% of square).
    let piece_margin = sq_size * 0.04;
    let dragging_sq = state.dragging.map(|(s, _)| s);
    for (sq, piece) in board.iter() {
        if Some(sq) == dragging_sq {
            continue;
        }
        let r = sq_rect(sq).shrink(piece_margin);
        draw_piece(&painter, r, piece, atlas);
    }

    // 4. Legal move hints for selected square (only on the active player's turn).
    let is_premove_turn = inp.human_color.map(|hc| hc != inp.pos.turn()).unwrap_or(false);
    if !is_premove_turn {
        if let Some(sel) = state.selected {
            for m in legal.iter().filter(|m| m.from() == Some(sel)) {
                let (_, to) = move_squares(m);
                let r = sq_rect(to);
                if m.capture().is_some() {
                    painter.circle_stroke(
                        r.center(),
                        sq_size * 0.44,
                        Stroke::new(sq_size * 0.08, Color32::from_rgba_unmultiplied(20, 20, 20, 75)),
                    );
                } else {
                    painter.circle_filled(
                        r.center(),
                        sq_size * 0.16,
                        Color32::from_rgba_unmultiplied(20, 20, 20, 75),
                    );
                }
            }
        }
    }

    // 5. Arrows: extra/secondary PV arrows, threat, compare engine, best move, user arrows.
    for arr in &inp.extra_arrows {
        draw_arrow(&painter, sq_rect(arr.from).center(), sq_rect(arr.to).center(), sq_size, arr.color);
    }
    if let Some((a, b)) = inp.threat_arrow {
        draw_arrow(&painter, sq_rect(a).center(), sq_rect(b).center(), sq_size, threat_col);
    }
    if let Some((a, b)) = inp.compare_arrow {
        draw_arrow(&painter, sq_rect(a).center(), sq_rect(b).center(), sq_size, cmp_col);
    }
    if let Some((a, b)) = inp.best_arrow {
        draw_arrow(&painter, sq_rect(a).center(), sq_rect(b).center(), sq_size, best_col);
    }
    for arr in &state.user_arrows {
        draw_arrow(&painter, sq_rect(arr.from).center(), sq_rect(arr.to).center(), sq_size, arr.color);
    }

    // 6. Move classification badge: single smooth pop-in per move square (no replay/flicker when class updates).
    if let Some((sq, class, elapsed)) = badge_timing {
        draw_animated_badge(&painter, sq_rect(sq), sq_size, class, elapsed, badges, inp.colorblind);
    }

    // 7. Dragged piece follows pointer.
    if let Some((_, piece)) = state.dragging {
        if let Some(p) = ui.ctx().pointer_latest_pos() {
            let r = Rect::from_center_size(p, Vec2::splat(sq_size * 0.96));
            draw_piece(&painter, r, piece, atlas);
        }
    }

    // 8. Board border.
    painter.rect_stroke(rect, 0.0, Stroke::new(1.0_f32, Color32::from_gray(55)), egui::StrokeKind::Outside);

    // 9. Promotion picker overlay.
    let mut played_move: Option<Move> = None;
    if let Some((_, to, promos)) = &state.pending_promotion {
        let r = sq_rect(*to);
        let roles = [Role::Queen, Role::Rook, Role::Bishop, Role::Knight];
        let picker_h = sq_size * 4.0;
        let top = if r.top() + picker_h <= rect.bottom() { r.top() } else { rect.bottom() - picker_h };
        let picker_rect = Rect::from_min_size(Pos2::new(r.left(), top), Vec2::new(sq_size, picker_h));
        painter.rect_filled(picker_rect, CornerRadius::same(6), Color32::from_rgb(245, 245, 240));
        painter.rect_stroke(picker_rect, CornerRadius::same(6), Stroke::new(2.0_f32, Color32::from_gray(60)), egui::StrokeKind::Outside);
        for (idx, role) in roles.iter().enumerate() {
            let cell = Rect::from_min_size(
                Pos2::new(picker_rect.left(), picker_rect.top() + idx as f32 * sq_size),
                Vec2::splat(sq_size),
            );
            let piece = Piece { color: inp.pos.turn(), role: *role };
            draw_piece(&painter, cell.shrink(piece_margin), piece, atlas);
            let cell_resp = ui.interact(cell, ui.id().with(("promo", idx)), Sense::click());
            if cell_resp.hovered() {
                painter.rect_filled(cell, 0.0, Color32::from_rgba_unmultiplied(129, 182, 76, 80));
            }
            if cell_resp.clicked() {
                if let Some(m) = promos.iter().find(|m| m.promotion() == Some(*role)) {
                    played_move = Some(m.clone());
                }
            }
        }
        if played_move.is_some() {
            state.pending_promotion = None;
            state.selected = None;
            return played_move.map(BoardAction::Move);
        }
        let cancel_promo = ui.ctx().input(|i| {
            i.key_pressed(egui::Key::Escape)
                || i.pointer.secondary_clicked()
                || (i.pointer.primary_clicked()
                    && i.pointer.interact_pos().is_some_and(|p| !picker_rect.contains(p)))
        });
        if cancel_promo {
            state.pending_promotion = None;
            state.selected = None;
        }
        return None;
    }

    // 10. Pointer interaction: right-click cancel / arrows, left-click / drag to move.
    if ui.ctx().input(|i| i.pointer.secondary_down()) && state.dragging.is_some() {
        state.reset_selection();
    }
    if resp.secondary_clicked() {
        if state.selected.is_some()
            || state.dragging.is_some()
            || state.pending_promotion.is_some()
            || !inp.premoves.is_empty()
        {
            state.reset_selection();
            if !inp.premoves.is_empty() {
                return Some(BoardAction::CancelPremoves);
            }
        } else if let Some(sq) = resp.interact_pointer_pos().and_then(pos_to_sq) {
            if let Some(idx) = state.user_marks.iter().position(|s| *s == sq) {
                state.user_marks.remove(idx);
            } else {
                state.user_marks.push(sq);
            }
        }
    }
    if resp.drag_started_by(egui::PointerButton::Secondary) {
        state.right_drag_start = resp.interact_pointer_pos().and_then(pos_to_sq);
    }
    if resp.drag_stopped_by(egui::PointerButton::Secondary) {
        if let (Some(from), Some(to)) = (
            state.right_drag_start.take(),
            ui.ctx().pointer_latest_pos().and_then(pos_to_sq),
        ) {
            if from != to {
                if let Some(i) = state.user_arrows.iter().position(|a| a.from == from && a.to == to) {
                    state.user_arrows.remove(i);
                } else {
                    state.user_arrows.push(Arrow {
                        from,
                        to,
                        color: Color32::from_rgba_unmultiplied(240, 170, 35, 205),
                    });
                }
            }
        }
    }

    if !inp.interactive {
        return None;
    }

    if !inp.allow_drag && state.dragging.is_some() {
        state.dragging = None;
    }

    if is_premove_turn {
        if !inp.allow_premove {
            return None;
        }
        let hc = inp.human_color.unwrap_or(inp.pos.turn());
        if inp.allow_drag && resp.drag_started_by(egui::PointerButton::Primary) {
            if let Some(sq) = resp.interact_pointer_pos().and_then(pos_to_sq) {
                if let Some(p) = board.piece_at(sq) {
                    if p.color == hc {
                        state.selected = Some(sq);
                        state.dragging = Some((sq, p));
                    }
                }
            }
        }
        if resp.drag_stopped_by(egui::PointerButton::Primary) {
            if let Some((from, _)) = state.dragging.take() {
                if let Some(to) = ui.ctx().pointer_latest_pos().and_then(pos_to_sq) {
                    if from != to {
                        state.selected = None;
                        state.clear_annotations();
                        return Some(BoardAction::Premove(from, to));
                    }
                }
            }
        }
        if state.dragging.is_some() && !ui.ctx().input(|i| i.pointer.primary_down()) {
            state.dragging = None;
        }
        if resp.clicked_by(egui::PointerButton::Primary) {
            if let Some(sq) = resp.interact_pointer_pos().and_then(pos_to_sq) {
                state.clear_annotations();
                if let Some(sel) = state.selected {
                    if sel == sq {
                        state.selected = None;
                    } else if board.piece_at(sq).map(|p| p.color == hc).unwrap_or(false) {
                        state.selected = Some(sq);
                    } else {
                        state.selected = None;
                        return Some(BoardAction::Premove(sel, sq));
                    }
                } else if board.piece_at(sq).map(|p| p.color == hc).unwrap_or(false) {
                    state.selected = Some(sq);
                }
            }
        }
        return None;
    }

    let try_play = |from: Square, to: Square, state: &mut BoardState| -> Option<Move> {
        let matches: Vec<Move> = legal
            .iter()
            .filter(|m| {
                let (mf, mt) = move_squares(m);
                (mf == from && mt == to) || (m.from() == Some(from) && m.to() == to)
            })
            .cloned()
            .collect();
        if matches.is_empty() {
            return None;
        }
        if matches.len() > 1 && matches.iter().any(|m| m.promotion().is_some()) {
            state.pending_promotion = Some((from, to, matches));
            return None;
        }
        state.clear_annotations();
        Some(matches[0].clone())
    };

    if inp.allow_drag && resp.drag_started_by(egui::PointerButton::Primary) {
        if let Some(sq) = resp.interact_pointer_pos().and_then(pos_to_sq) {
            if let Some(p) = board.piece_at(sq) {
                if p.color == inp.pos.turn() {
                    state.selected = Some(sq);
                    state.dragging = Some((sq, p));
                }
            }
        }
    }

    if resp.drag_stopped_by(egui::PointerButton::Primary) {
        if let Some((from, _)) = state.dragging.take() {
            if let Some(to) = ui.ctx().pointer_latest_pos().and_then(pos_to_sq) {
                if from != to {
                    if let Some(m) = try_play(from, to, state) {
                        state.selected = None;
                        return Some(BoardAction::Move(m));
                    }
                }
            }
        }
    }
    if state.dragging.is_some() && !ui.ctx().input(|i| i.pointer.primary_down()) {
        state.dragging = None;
    }

    if resp.clicked_by(egui::PointerButton::Primary) {
        if let Some(sq) = resp.interact_pointer_pos().and_then(pos_to_sq) {
            state.clear_annotations();
            if let Some(sel) = state.selected {
                if sel == sq {
                    state.selected = None;
                } else if let Some(m) = try_play(sel, sq, state) {
                    state.selected = None;
                    return Some(BoardAction::Move(m));
                } else if board.piece_at(sq).map(|p| p.color == inp.pos.turn()).unwrap_or(false) {
                    state.selected = Some(sq);
                } else {
                    state.selected = None;
                }
            } else if board.piece_at(sq).map(|p| p.color == inp.pos.turn()).unwrap_or(false) {
                state.selected = Some(sq);
            }
        }
    }

    None
}

fn draw_piece(painter: &Painter, rect: Rect, piece: Piece, atlas: &PieceAtlas) {
    if let Some(tex) = atlas.texture(piece) {
        painter.image(
            tex.id(),
            rect,
            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
            Color32::WHITE,
        );
    } else {
        // Fallback crisp unicode piece until SVG finishes downloading.
        let ch = match (piece.color, piece.role) {
            (Color::White, Role::King) => "K",
            (Color::White, Role::Queen) => "Q",
            (Color::White, Role::Rook) => "R",
            (Color::White, Role::Bishop) => "B",
            (Color::White, Role::Knight) => "N",
            (Color::White, Role::Pawn) => "P",
            (Color::Black, Role::King) => "k",
            (Color::Black, Role::Queen) => "q",
            (Color::Black, Role::Rook) => "r",
            (Color::Black, Role::Bishop) => "b",
            (Color::Black, Role::Knight) => "n",
            (Color::Black, Role::Pawn) => "p",
        };
        let fg = if piece.color == Color::White { Color32::WHITE } else { Color32::BLACK };
        painter.text(rect.center(), Align2::CENTER_CENTER, ch, FontId::proportional(rect.height() * 0.65), fg);
    }
}

fn knight_elbow(from: Pos2, to: Pos2, sq_size: f32) -> Option<Pos2> {
    if sq_size <= 0.0 {
        return None;
    }
    let dx = to.x - from.x;
    let dy = to.y - from.y;
    let gx = (dx / sq_size).round().abs();
    let gy = (dy / sq_size).round().abs();
    let eps = sq_size * 0.15;
    if (dx.abs() - gx * sq_size).abs() >= eps || (dy.abs() - gy * sq_size).abs() >= eps {
        return None;
    }
    if (gx - 2.0).abs() < 0.01 && (gy - 1.0).abs() < 0.01 {
        // Long horizontal leg first (2 squares), then vertical turn (1 square).
        Some(Pos2::new(to.x, from.y))
    } else if (gx - 1.0).abs() < 0.01 && (gy - 2.0).abs() < 0.01 {
        // Long vertical leg first (2 squares), then horizontal turn (1 square).
        Some(Pos2::new(from.x, to.y))
    } else {
        None
    }
}

fn draw_arrow(painter: &Painter, from: Pos2, to: Pos2, sq_size: f32, color: Color32) {
    let diff = to - from;
    let len = diff.length();
    if len < 4.0 {
        return;
    }
    let head_len = sq_size * 0.34;
    let head_w = sq_size * 0.22;
    let shaft_w = sq_size * 0.095;

    if let Some(elbow) = knight_elbow(from, to, sq_size) {
        let d1 = (elbow - from).normalized();
        let d2 = (to - elbow).normalized();
        let start = from + d1 * (sq_size * 0.14);
        let tip = to - d2 * (sq_size * 0.08);
        let neck = tip - d2 * head_len;

        // Connected L-shaped knight arrow built as a single non-overlapping mesh
        // so translucent colors never double-blend at the 90-degree corner.
        let s_out = start - d2 * shaft_w;
        let s_in = start + d2 * shaft_w;
        let p_out = elbow + d1 * shaft_w - d2 * shaft_w;
        let p_in = elbow - d1 * shaft_w + d2 * shaft_w;
        let n_out = neck + d1 * shaft_w;
        let n_in = neck - d1 * shaft_w;
        let h_out = neck + d1 * head_w;
        let h_in = neck - d1 * head_w;

        let mut mesh = egui::Mesh::default();
        for pos in [s_out, s_in, p_out, p_in, n_out, n_in, h_out, h_in, tip] {
            mesh.vertices.push(egui::epaint::Vertex {
                pos,
                uv: egui::epaint::WHITE_UV,
                color,
            });
        }
        // Leg 1 quad: (0=s_out, 1=s_in, 3=p_in, 2=p_out)
        mesh.indices.extend_from_slice(&[0, 2, 3, 0, 3, 1]);
        // Leg 2 quad: (2=p_out, 3=p_in, 5=n_in, 4=n_out)
        mesh.indices.extend_from_slice(&[2, 4, 5, 2, 5, 3]);
        // Arrowhead triangle: (8=tip, 6=h_out, 7=h_in)
        mesh.indices.extend_from_slice(&[8, 6, 7]);
        painter.add(Shape::mesh(mesh));
        return;
    }

    let dir = diff / len;
    let perp = Vec2::new(-dir.y, dir.x);
    let start = from + dir * (sq_size * 0.14);
    let tip = to - dir * (sq_size * 0.08);
    let neck = tip - dir * head_len;

    painter.line_segment([start, neck], Stroke::new(shaft_w * 2.0, color));
    painter.add(Shape::convex_polygon(
        vec![tip, neck + perp * head_w, neck - perp * head_w],
        color,
        Stroke::NONE,
    ));
}

fn ease_out_back(t: f32) -> f32 {
    let c1 = 1.70158;
    let c3 = c1 + 1.0;
    let x = t.clamp(0.0, 1.0) - 1.0;
    1.0 + c3 * x * x * x + c1 * x * x
}

/// Draws an animated Brilliant-color tint on the destination square underneath the piece.
pub fn draw_brilliant_square_fill(
    painter: &Painter,
    sq_rect: Rect,
    elapsed: f32,
    colorblind: ColorblindMode,
) {
    let col = accessibility::class_color(MoveClass::Brilliant, colorblind);
    let fade_in = (elapsed / 0.22).clamp(0.0, 1.0);
    let smooth_in = fade_in * fade_in * (3.0 - 2.0 * fade_in);
    let pulse = if elapsed < 0.55 {
        let p = (elapsed / 0.55).clamp(0.0, 1.0);
        (p * std::f32::consts::PI).sin()
    } else {
        0.0
    };
    let alpha = ((smooth_in * 145.0) + (pulse * 75.0)).clamp(0.0, 220.0) as u8;
    painter.rect_filled(
        sq_rect,
        0.0,
        Color32::from_rgba_unmultiplied(col.r(), col.g(), col.b(), alpha),
    );
    if elapsed < 0.38 {
        let ft = (1.0 - elapsed / 0.38).clamp(0.0, 1.0);
        let fa = (ft * ft * 95.0) as u8;
        painter.rect_filled(
            sq_rect,
            0.0,
            Color32::from_rgba_unmultiplied(190, 250, 255, fa),
        );
    }
}

pub fn draw_animated_badge(
    painter: &Painter,
    sq_rect: Rect,
    sq_size: f32,
    class: MoveClass,
    elapsed: f32,
    badges: &BadgeAtlas,
    colorblind: ColorblindMode,
) {
    let col = if class == MoveClass::Book && colorblind == ColorblindMode::None {
        Color32::from_rgb(46, 125, 210)
    } else {
        accessibility::class_color(class, colorblind)
    };

    let big_size = (sq_size * 0.56).clamp(24.0, 48.0);
    let small_size = (sq_size * 0.36).clamp(18.0, 30.0);
    let start_c = sq_rect.center();
    let end_c = Pos2::new(
        sq_rect.right() - small_size * 0.34,
        sq_rect.top() + small_size * 0.34,
    );

    let (center, cur_size) = if elapsed < 0.42 {
        let p = (elapsed / 0.26).min(1.0);
        let scale = ease_out_back(p);
        let ring_alpha = ((1.0 - elapsed / 0.42) * 150.0).clamp(0.0, 150.0) as u8;
        painter.rect_stroke(
            sq_rect.shrink(2.0),
            CornerRadius::same(4),
            Stroke::new(2.5_f32, Color32::from_rgba_unmultiplied(col.r(), col.g(), col.b(), ring_alpha)),
            egui::StrokeKind::Inside,
        );
        if class == MoveClass::Brilliant {
            let shine_t = (elapsed / 0.30).clamp(0.0, 1.0);
            let flash = (1.0 - shine_t) * (1.0 - shine_t);
            let glow_a = (flash * 125.0).clamp(0.0, 125.0) as u8;
            painter.circle_filled(
                start_c,
                big_size * (0.55 + 0.55 * shine_t),
                Color32::from_rgba_unmultiplied(120, 240, 255, glow_a),
            );
            let ring_r = big_size * (0.48 + 0.46 * shine_t);
            let ring_a = (flash * 210.0).clamp(0.0, 210.0) as u8;
            painter.circle_stroke(
                start_c,
                ring_r,
                Stroke::new(2.2_f32, Color32::from_rgba_unmultiplied(235, 255, 255, ring_a)),
            );
        }
        (start_c, (big_size * scale).max(6.0))
    } else {
        let morph = ((elapsed - 0.42) / 0.28).clamp(0.0, 1.0);
        let smooth = morph * morph * (3.0 - 2.0 * morph);
        let cx = start_c.x + (end_c.x - start_c.x) * smooth;
        let cy = start_c.y + (end_c.y - start_c.y) * smooth;
        let sz = big_size + (small_size - big_size) * smooth;
        (Pos2::new(cx, cy), sz)
    };

    // Soft drop shadow behind the vector badge.
    painter.circle_filled(
        center + Vec2::new(0.0, 1.5),
        cur_size * 0.50,
        Color32::from_rgba_unmultiplied(0, 0, 0, 95),
    );

    if let Some(tex) = badges.texture(class) {
        let r = Rect::from_center_size(center, Vec2::splat(cur_size));
        painter.image(
            tex.id(),
            r,
            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
            Color32::WHITE,
        );
    } else {
        let radius = cur_size * 0.48;
        painter.circle_filled(center, radius, col);
        painter.circle_stroke(center, radius, Stroke::new(1.5_f32, Color32::WHITE));
        painter.text(
            center,
            Align2::CENTER_CENTER,
            class.glyph(),
            FontId::proportional((radius * 1.1).max(8.0)),
            Color32::WHITE,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knight_elbow_uses_long_leg_first_for_all_eight_jumps() {
        let sq = 60.0;
        let origin = Pos2::new(3.0 * sq, 3.0 * sq);

        for (dx, dy, ex, ey) in [
            (2.0, 1.0, 5.0, 3.0),
            (2.0, -1.0, 5.0, 3.0),
            (-2.0, 1.0, 1.0, 3.0),
            (-2.0, -1.0, 1.0, 3.0),
            (1.0, 2.0, 3.0, 5.0),
            (1.0, -2.0, 3.0, 1.0),
            (-1.0, 2.0, 3.0, 5.0),
            (-1.0, -2.0, 3.0, 1.0),
        ] {
            let to = Pos2::new(origin.x + dx * sq, origin.y + dy * sq);
            let elbow = knight_elbow(origin, to, sq).expect("expected knight elbow");
            assert!((elbow.x - ex * sq).abs() < 1e-3);
            assert!((elbow.y - ey * sq).abs() < 1e-3);
        }
    }

    #[test]
    fn knight_elbow_ignores_non_knight_moves() {
        let sq = 60.0;
        let origin = Pos2::new(3.0 * sq, 3.0 * sq);
        for (dx, dy) in [(1.0, 0.0), (0.0, 2.0), (1.0, 1.0), (2.0, 2.0), (3.0, 1.0)] {
            let to = Pos2::new(origin.x + dx * sq, origin.y + dy * sq);
            assert_eq!(knight_elbow(origin, to, sq), None);
        }
    }
}

