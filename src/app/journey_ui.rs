//! Journey Timeline screen (Creative #47): chronological rating/accuracy chart
//! and milestone cards built from ReviewHistory.

use super::RukhApp;
use eframe::egui::{self, Align2, Color32, CornerRadius, FontId, Pos2, RichText, ScrollArea, Sense, Stroke, Vec2};
use rukh::i18n::{shape_if_ar, tr};
use rukh::journey::build_journey;
use rukh::theme::{
    page_frame, ACCENT, PANEL_BG, PANEL_BG_DARK, RADIUS_MD, SPACE_MD, SPACE_SM, SPACE_XS, TEXT_DIM,
};

impl RukhApp {
    pub(super) fn draw_journey_screen(&mut self, ctx: &egui::Context) {
        let lang = self.settings.language;
        let mut open_pgn: Option<String> = None;

        let title = tr(lang, "journey_timeline");
        self.draw_screen_topbar(ctx, "journey_top", &title, |app, ui| {
            ui.label("Player filter:");
            ui.add(egui::TextEdit::singleline(&mut app.journey_filter).desired_width(150.0).hint_text("All players"));
            if !app.journey_filter.is_empty() && ui.small_button(tr(lang, "clear")).clicked() {
                app.journey_filter.clear();
            }
        });

        egui::CentralPanel::default()
            .frame(page_frame())
            .show(ctx, |ui| {
                let tl = build_journey(&self.review_history, &self.journey_filter);
                if tl.points.is_empty() {
                    ui.vertical_centered(|ui| {
                        ui.add_space(40.0);
                        ui.label(
                            RichText::new(shape_if_ar(
                                lang,
                                if lang.is_ar() {
                                    "لا توجد مباريات مراجعة لعرض الرحلة بعد."
                                } else {
                                    "No reviewed games match this filter yet. Review some games first!"
                                },
                            ))
                            .size(15.0)
                            .color(TEXT_DIM),
                        );
                    });
                    return;
                }

                // Milestone KPI cards (responsive: 5 cols on wide screens, 3 cols on narrow).
                let m = &tl.milestones;
                let cards = [
                    ("Total Games", m.total_games.to_string(), "".to_string(), Color32::from_rgb(92, 168, 120)),
                    ("Peak Rating", m.peak_rating.to_string(), m.peak_rating_label.clone(), ACCENT),
                    ("Highest Accuracy", format!("{:.1}%", m.highest_accuracy), m.highest_accuracy_label.clone(), Color32::from_rgb(66, 130, 205)),
                    ("Best Win Streak", format!("{}W", m.longest_win_streak), "".to_string(), Color32::from_rgb(225, 175, 60)),
                    ("Total Brilliants", m.total_brilliants.to_string(), format!("Max {}/game", m.most_brilliants_in_game), Color32::from_rgb(27, 172, 166)),
                ];
                let render_kpi = |ui: &mut egui::Ui, title: &str, val: &str, sub: &str, col: Color32| {
                    egui::Frame::new()
                        .fill(PANEL_BG)
                        .stroke(Stroke::new(1.0_f32, col.gamma_multiply(0.5)))
                        .corner_radius(CornerRadius::same(RADIUS_MD))
                        .inner_margin(SPACE_MD)
                        .show(ui, |ui| {
                            ui.set_min_height(66.0);
                            ui.label(RichText::new(title).small().color(TEXT_DIM));
                            ui.label(RichText::new(val).strong().size(22.0).color(col));
                            let sub_txt = if sub.is_empty() { " " } else { sub };
                            ui.add(egui::Label::new(RichText::new(sub_txt).small().color(TEXT_DIM)).truncate());
                        });
                };
                if ui.available_width() >= 900.0 {
                    ui.columns(5, |cols| {
                        for (i, (title, val, sub, col)) in cards.iter().enumerate() {
                            render_kpi(&mut cols[i], title, val, sub, *col);
                        }
                    });
                } else {
                    ui.columns(3, |cols| {
                        for (i, (title, val, sub, col)) in cards[..3].iter().enumerate() {
                            render_kpi(&mut cols[i], title, val, sub, *col);
                        }
                    });
                    ui.add_space(SPACE_SM);
                    ui.columns(2, |cols| {
                        for (i, (title, val, sub, col)) in cards[3..].iter().enumerate() {
                            render_kpi(&mut cols[i], title, val, sub, *col);
                        }
                    });
                }

                ui.add_space(SPACE_MD);
                let acc_color = Color32::from_rgb(80, 155, 225);
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new("Estimated Rating & Accuracy Timeline (click a node to open game)").strong().size(14.0));
                    ui.add_space(SPACE_MD);
                    ui.colored_label(ACCENT, "● Rating");
                    ui.colored_label(acc_color, "● Accuracy");
                });
                ui.add_space(SPACE_SM);

                let chart_w = ui.available_width();
                let chart_h = (ui.available_height() * 0.34).clamp(120.0, 210.0);
                let (rect, resp) = ui.allocate_exact_size(Vec2::new(chart_w, chart_h), Sense::click_and_drag());
                let p = ui.painter_at(rect);
                p.rect_filled(rect, CornerRadius::same(RADIUS_MD), PANEL_BG_DARK);

                let pad_l = 44.0_f32;
                let pad_r = 40.0_f32;
                let pad_y = 20.0_f32;
                let min_r = tl.points.iter().map(|x| x.est_rating).filter(|&r| r > 0).min().unwrap_or(600) as f32;
                let max_r = tl.points.iter().map(|x| x.est_rating).max().unwrap_or(2400).max(min_r as u32 + 200) as f32;
                let mid_r = (min_r + max_r) * 0.5;

                // Subtle horizontal gridlines + Y-axis labels.
                for (frac, r_lbl, a_lbl) in [
                    (0.0_f32, format!("{:.0}", min_r), "0%"),
                    (0.5_f32, format!("{:.0}", mid_r), "50%"),
                    (1.0_f32, format!("{:.0}", max_r), "100%"),
                ] {
                    let y = rect.bottom() - pad_y - frac * (rect.height() - pad_y * 2.0);
                    p.line_segment(
                        [Pos2::new(rect.left() + pad_l, y), Pos2::new(rect.right() - pad_r, y)],
                        Stroke::new(0.8_f32, Color32::from_gray(48)),
                    );
                    p.text(
                        Pos2::new(rect.left() + pad_l - 6.0, y),
                        Align2::RIGHT_CENTER,
                        r_lbl,
                        FontId::proportional(10.0),
                        ACCENT.gamma_multiply(0.85),
                    );
                    p.text(
                        Pos2::new(rect.right() - pad_r + 6.0, y),
                        Align2::LEFT_CENTER,
                        a_lbl,
                        FontId::proportional(10.0),
                        acc_color.gamma_multiply(0.85),
                    );
                }

                let n = tl.points.len().max(1);
                let plot_w = (rect.width() - pad_l - pad_r).max(20.0);
                let plot_h = (rect.height() - pad_y * 2.0).max(20.0);
                let mut r_pts = Vec::new();
                let mut a_pts = Vec::new();

                for (i, pt) in tl.points.iter().enumerate() {
                    let frac = if n == 1 { 0.5 } else { i as f32 / (n - 1) as f32 };
                    let x = rect.left() + pad_l + frac * plot_w;
                    let ry = if pt.est_rating > 0 {
                        rect.bottom() - pad_y - ((pt.est_rating as f32 - min_r) / (max_r - min_r)).clamp(0.0, 1.0) * plot_h
                    } else {
                        rect.center().y
                    };
                    let ay = rect.bottom() - pad_y - ((pt.accuracy as f32 / 100.0).clamp(0.0, 1.0)) * plot_h;
                    r_pts.push(Pos2::new(x, ry));
                    a_pts.push(Pos2::new(x, ay));
                }
                if r_pts.len() >= 2 {
                    p.add(egui::Shape::line(r_pts.clone(), Stroke::new(2.2_f32, ACCENT)));
                    p.add(egui::Shape::line(a_pts.clone(), Stroke::new(1.5_f32, acc_color)));
                }
                for (i, pt) in tl.points.iter().enumerate() {
                    let col = if pt.result_label == "Win" {
                        ACCENT
                    } else if pt.result_label == "Loss" {
                        Color32::from_rgb(220, 80, 75)
                    } else {
                        Color32::from_rgb(210, 195, 110)
                    };
                    p.circle_filled(r_pts[i], if pt.brilliants > 0 { 6.0 } else { 4.2 }, col);
                }

                // Hover tooltip on nearest timeline node.
                if let Some(hover_pos) = resp.hover_pos() {
                    if let Some((idx, node_pos)) = r_pts
                        .iter()
                        .enumerate()
                        .min_by(|a, b| (a.1.x - hover_pos.x).abs().total_cmp(&(b.1.x - hover_pos.x).abs()))
                    {
                        if (node_pos.x - hover_pos.x).abs() <= 24.0 {
                            p.circle_stroke(*node_pos, 7.5, Stroke::new(1.5_f32, Color32::WHITE));
                            let pt = &tl.points[idx];
                            let mut tip = format!(
                                "#{} {} — vs {} ({})\nRating: {}  |  Accuracy: {:.1}%",
                                pt.index + 1,
                                pt.date,
                                pt.opponent,
                                pt.result_label,
                                pt.est_rating,
                                pt.accuracy
                            );
                            if !pt.opening.is_empty() {
                                tip.push_str(&format!("\n{}", pt.opening));
                            }
                            resp.clone().on_hover_text_at_pointer(tip);
                        }
                    }
                }

                if resp.clicked() {
                    if let Some(pos) = resp.interact_pointer_pos() {
                        if let Some((idx, _)) = r_pts
                            .iter()
                            .enumerate()
                            .min_by(|a, b| (a.1.x - pos.x).abs().total_cmp(&(b.1.x - pos.x).abs()))
                        {
                            open_pgn = Some(tl.points[idx].pgn.clone());
                        }
                    }
                }

                ui.add_space(SPACE_MD);
                ui.label(RichText::new("Chronological Entries").strong());
                ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                    for pt in tl.points.iter().rev() {
                        egui::Frame::new()
                            .fill(PANEL_BG_DARK)
                            .corner_radius(CornerRadius::same(RADIUS_MD))
                            .inner_margin(SPACE_SM)
                            .show(ui, |ui| {
                                ui.horizontal_wrapped(|ui| {
                                    ui.label(RichText::new(format!("#{}  {}", pt.index + 1, pt.date)).small().color(TEXT_DIM));
                                    ui.label(RichText::new(format!("vs {}", pt.opponent)).strong().color(Color32::WHITE));
                                    let rc = match pt.result_label {
                                        "Win" => ACCENT,
                                        "Loss" => Color32::from_rgb(220, 85, 80),
                                        _ => Color32::from_rgb(210, 190, 95),
                                    };
                                    ui.label(RichText::new(pt.result_label).strong().color(rc));
                                    ui.label(RichText::new(format!("{:.1}% | Est {}", pt.accuracy, pt.est_rating)).small().color(Color32::LIGHT_GRAY));
                                    if pt.brilliants > 0 {
                                        ui.label(RichText::new(format!("{} !!", pt.brilliants)).strong().color(Color32::from_rgb(27, 172, 166)));
                                    }
                                    if ui.small_button("Open").clicked() {
                                        open_pgn = Some(pt.pgn.clone());
                                    }
                                });
                                if !pt.opening.is_empty() {
                                    ui.add(egui::Label::new(RichText::new(&pt.opening).small().color(TEXT_DIM)).truncate());
                                }
                            });
                        ui.add_space(SPACE_XS);
                    }
                });
            });

        if let Some(pgn) = open_pgn {
            if let Some(entry) = self.review_history.entries.iter().find(|e| e.pgn == pgn).cloned() {
                self.open_history_entry(entry);
            } else if let Some(first) = rukh::pgn::parse_pgn(&pgn).first() {
                if let Ok(g) = rukh::game::GameRecord::from_pgn(first, rukh::game::GameSource::Pgn) {
                    self.reset_workspace_modes();
                    self.set_analysis_mode(false);
                    self.load_game(g);
                    self.go_to_screen(super::Screen::Workspace);
                }
            }
        }
    }
}
