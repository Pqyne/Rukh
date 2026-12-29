//! Unified Tabbed Settings Modal covering:
//! - General (theme, piece set, sound pack, language #47, Windows startup, opt-in updates #49)
//! - Accessibility (#50 colorblind palettes + Voice TTS)
//! - Engines & UCI (#4 advanced UCI options, #8 speed presets, #9 classification thresholds)
//! - Plugins (#C49 local themes/pieces/sounds + custom theme builder)
//! - AI Coach (Groq API)

use super::RukhApp;
use eframe::egui::{self, Align, Color32, CornerRadius, Layout, RichText, ScrollArea, Stroke};
use rukh::accessibility::ColorblindMode;
use rukh::ai::GROQ_MODELS;
use rukh::engine::stockfish_dl;
use rukh::i18n::{tr, Lang};
use rukh::plugins::{plugins_root, save_custom_theme, scan_plugins, CustomBoardTheme};
use rukh::review::ClassificationConfig;
use rukh::settings::ReviewPreset;
use rukh::startup;
use rukh::theme::{
    ACCENT, PANEL_BG_DARK, RADIUS_MD, RADIUS_SM, SPACE_LG, SPACE_MD, SPACE_SM, SPACE_XS, TEXT_DIM,
    THEMES,
};
use rukh::updater;
use std::sync::mpsc;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SettingsTab {
    General,
    Accessibility,
    Engines,
    Plugins,
    Ai,
}

impl RukhApp {
    pub(super) fn draw_settings_modal(&mut self, ctx: &egui::Context) {
        let lang = self.settings.language;
        let mut open = self.show_settings;
        let mut dirty = false;
        let screen = ctx.screen_rect();
        let max_h = (screen.height() - 48.0).max(320.0);
        let def_h = max_h.min(560.0);
        let max_w = (screen.width() - 24.0).clamp(320.0, 560.0);
        egui::Window::new(tr(lang, "settings_engines"))
            .open(&mut open)
            .collapsible(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .constrain_to(screen.shrink(16.0))
            .resizable(true)
            .default_width(max_w.min(520.0))
            .default_height(def_h)
            .max_width(max_w)
            .max_height(max_h)
            .show(ctx, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.selectable_value(&mut self.settings_tab, SettingsTab::General, tr(lang, "tab_general"));
                    ui.selectable_value(&mut self.settings_tab, SettingsTab::Accessibility, tr(lang, "tab_accessibility"));
                    ui.selectable_value(&mut self.settings_tab, SettingsTab::Engines, tr(lang, "tab_engines"));
                    ui.selectable_value(&mut self.settings_tab, SettingsTab::Plugins, tr(lang, "tab_plugins"));
                    ui.selectable_value(&mut self.settings_tab, SettingsTab::Ai, tr(lang, "tab_ai"));
                });
                ui.separator();

                ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                    match self.settings_tab {
                        SettingsTab::General => {
                            // Language (#47)
                            ui.label(RichText::new(tr(lang, "language")).strong());
                            ui.horizontal(|ui| {
                                dirty |= ui.selectable_value(&mut self.settings.language, Lang::En, "English").changed();
                                dirty |= ui.selectable_value(&mut self.settings.language, Lang::Ar, rukh::i18n::shape_arabic("العربية")).changed();
                            });

                            ui.separator();
                            // UI Scale (Zoom) across different displays/DPI settings.
                            ui.label(RichText::new("UI Scale (Zoom)").strong());
                            ui.horizontal_wrapped(|ui| {
                                let mut set_scale = |val: f32, lbl: &str| {
                                    let active = if val == 0.0 {
                                        self.settings.ui_scale <= 0.01
                                    } else {
                                        (self.settings.ui_scale - val).abs() < 0.01
                                    };
                                    if ui.selectable_label(active, lbl).clicked() {
                                        self.settings.ui_scale = val;
                                        self.last_monitor_size = None;
                                        dirty = true;
                                    }
                                };
                                set_scale(0.0, "Auto");
                                set_scale(0.85, "85%");
                                set_scale(1.00, "100%");
                                set_scale(1.15, "115%");
                                set_scale(1.30, "130%");
                            });
                            if self.settings.ui_scale > 0.01 {
                                let mut pct = (self.settings.ui_scale * 100.0).round() as u32;
                                if ui.add(egui::Slider::new(&mut pct, 75..=150).suffix("%")).changed() {
                                    self.settings.ui_scale = (pct as f32) / 100.0;
                                    dirty = true;
                                }
                            }

                            if ui
                                .checkbox(&mut self.settings.light_mode, "Light Mode")
                                .on_hover_text("Switch between Dark and Light interface visuals")
                                .changed()
                            {
                                dirty = true;
                            }
                            if ui
                                .checkbox(&mut self.settings.reduced_motion, "Reduced Motion")
                                .on_hover_text("Disable UI slide and transition animations")
                                .changed()
                            {
                                dirty = true;
                            }

                            ui.separator();
                            // Theme (built-in + plugin themes)
                            ui.label(RichText::new("Board Theme").strong());
                            let prev_theme = self.theme_name.clone();
                            egui::ComboBox::from_id_salt("theme_box")
                                .selected_text(&self.theme_name)
                                .show_ui(ui, |ui| {
                                    for t in THEMES {
                                        ui.selectable_value(&mut self.theme_name, t.name.to_string(), t.name);
                                    }
                                    for ct in &self.plugins.themes {
                                        ui.selectable_value(&mut self.theme_name, ct.name.clone(), format!("{} (Plugin)", ct.name));
                                    }
                                });
                            if self.theme_name != prev_theme {
                                self.settings.theme_name = self.theme_name.clone();
                                dirty = true;
                            }

                            // Piece Set (built-in + plugin piece sets)
                            ui.label(RichText::new("Piece Set (Lichess + plugins/pieces/)").strong());
                            let mut new_set = self.atlas.current_set.clone();
                            let all_sets = self.atlas.all_piece_sets(&self.plugins.piece_sets);
                            egui::ComboBox::from_id_salt("piece_set_box")
                                .selected_text(&new_set)
                                .show_ui(ui, |ui| {
                                    for s in &all_sets {
                                        ui.selectable_value(&mut new_set, s.clone(), s);
                                    }
                                });
                            if new_set != self.atlas.current_set {
                                self.atlas.load_or_fetch(&new_set);
                                self.settings.piece_set = new_set;
                                dirty = true;
                            }

                            // Sound pack
                            ui.label(RichText::new("Sound Pack").strong());
                            let mut new_pack = self.sound.pack.clone();
                            egui::ComboBox::from_id_salt("sound_pack_box")
                                .selected_text(&new_pack)
                                .show_ui(ui, |ui| {
                                    ui.selectable_value(&mut new_pack, "standard".into(), "standard");
                                    for sp in &self.plugins.sound_packs {
                                        ui.selectable_value(&mut new_pack, sp.clone(), format!("{sp} (Plugin)"));
                                    }
                                });
                            if new_pack != self.sound.pack {
                                self.sound.set_pack(&new_pack);
                                self.settings.sound_pack = new_pack;
                                dirty = true;
                            }

                            ui.separator();
                            dirty |= ui.checkbox(&mut self.hold_and_release, "Enable Hold & Release (Drag & Drop)").changed();
                            dirty |= ui.checkbox(&mut self.allow_premove, "Enable Premove (play ahead on opponent turn)").changed();
                            if self.allow_premove {
                                dirty |= ui.checkbox(&mut self.allow_multipremove, "Enable Multi-Premove (queue multiple moves)").changed();
                            }
                            let prev_inet = self.settings.allow_internet;
                            let inet_lbl = if lang.is_ar() {
                                rukh::i18n::shape_if_ar(lang, "السماح باستخدام الإنترنت (تحميل Stockfish، قواعد النهايات، والتحديثات)")
                            } else {
                                "Allow Internet Access (Stockfish auto-download, tablebase, updates)".to_string()
                            };
                            if ui.checkbox(&mut self.settings.allow_internet, inet_lbl).changed() {
                                dirty = true;
                                if self.settings.allow_internet && !prev_inet {
                                    self.settings.internet_prompt_dismissed = false;
                                    let has_sf = self.available_engines.iter().any(|e| {
                                        e.label().to_lowercase().contains("stockfish")
                                    });
                                    if !has_sf && self.sf_dl_rx.is_none() {
                                        self.start_stockfish_download();
                                    }
                                }
                            }
                            ui.add_enabled(
                                self.settings.allow_internet,
                                egui::Checkbox::new(&mut self.settings.syzygy_online, "Enable Syzygy Tablebase API (<=7 pieces)"),
                            ).changed().then(|| dirty = true);

                            ui.separator();
                            // Windows Startup (OFF by default!)
                            let mut want_startup = self.settings.start_on_startup;
                            if ui.checkbox(&mut want_startup, tr(lang, "start_on_startup")).changed() {
                                match startup::set_startup_enabled(want_startup) {
                                    Ok(()) => {
                                        self.settings.start_on_startup = want_startup;
                                        dirty = true;
                                        self.set_toast(if want_startup {
                                            "Windows startup enabled."
                                        } else {
                                            "Windows startup disabled."
                                        }, false);
                                    }
                                    Err(e) => {
                                        self.set_toast(e, true);
                                    }
                                }
                            }

                            // Browser `rukh://` protocol handler registration (HKCU, no admin required).
                            let mut proto_reg = rukh::protocol::is_protocol_registered();
                            let proto_lbl = if lang.is_ar() {
                                rukh::i18n::shape_if_ar(lang, "تفعيل فتح المباريات من المتصفح (rukh://)")
                            } else {
                                "Enable Browser Deep Links (rukh:// protocol)".to_string()
                            };
                            if ui.checkbox(&mut proto_reg, proto_lbl).changed() {
                                match rukh::protocol::set_protocol_registered(proto_reg) {
                                    Ok(()) => {
                                        self.set_toast(if proto_reg {
                                            "rukh:// protocol registered."
                                        } else {
                                            "rukh:// protocol unregistered."
                                        }, false);
                                    }
                                    Err(e) => {
                                        self.set_toast(e, true);
                                    }
                                }
                            }

                            // Opt-in Update Checker (#49, OFF by default!)
                            ui.add_enabled(
                                self.settings.allow_internet,
                                egui::Checkbox::new(&mut self.settings.auto_check_updates, tr(lang, "auto_check_updates")),
                            ).changed().then(|| dirty = true);
                            ui.horizontal(|ui| {
                                let checking = self.update_rx.is_some();
                                if ui.add_enabled(self.settings.allow_internet && !checking, egui::Button::new(tr(lang, "check_updates_now"))).clicked() {
                                    self.update_rx = Some(updater::check_updates_async(self.engines_dir.clone()));
                                }
                                if checking {
                                    ui.spinner();
                                }
                            });
                            let mut pending_app_update_url: Option<String> = None;
                            if let Some(rep) = &self.update_report {
                                if let Some(latest) = &rep.app_latest {
                                    if rep.has_app_update() {
                                        if let Some(url) = rep.app_download_url.clone() {
                                            ui.horizontal(|ui| {
                                                ui.label(
                                                    RichText::new(format!(
                                                        "Rukh update available: v{} -> {}",
                                                        rep.app_current, latest
                                                    ))
                                                    .small()
                                                    .color(Color32::from_rgb(245, 200, 75)),
                                                );
                                                if ui.button("Update & Restart").clicked() {
                                                    pending_app_update_url = Some(url);
                                                }
                                            });
                                        }
                                    } else {
                                        ui.label(
                                            RichText::new(format!(
                                                "Rukh v{} is up to date.",
                                                rep.app_current
                                            ))
                                            .small()
                                            .color(ACCENT),
                                        );
                                    }
                                }
                                if rep.engines.is_empty() {
                                    ui.label(RichText::new("No external catalog engines installed yet.").small().color(TEXT_DIM));
                                } else {
                                    for e in &rep.engines {
                                        let col = if e.has_update { Color32::from_rgb(245, 200, 75) } else { ACCENT };
                                        let msg = if e.has_update {
                                            format!("{}: {} -> {} (update available)", e.name, e.installed_tag, e.latest_tag)
                                        } else {
                                            format!("{}: {} (latest: {})", e.name, e.installed_tag, e.latest_tag)
                                        };
                                        ui.label(RichText::new(msg).small().color(col));
                                    }
                                }
                            }
                            if let Some(url) = pending_app_update_url {
                                self.set_toast("Downloading update...", false);
                                std::thread::spawn(move || {
                                    let _ = updater::download_and_install_app_update(&url);
                                });
                            }
                        }
                        SettingsTab::Accessibility => {
                            egui::Frame::new()
                                .fill(PANEL_BG_DARK)
                                .stroke(Stroke::new(1.0_f32, Color32::from_gray(55)))
                                .corner_radius(CornerRadius::same(RADIUS_MD))
                                .inner_margin(SPACE_MD)
                                .show(ui, |ui| {
                                    ui.label(RichText::new(tr(lang, "colorblind_mode")).strong());
                                    ui.add_space(SPACE_XS);
                                    for &mode in ColorblindMode::ALL {
                                        dirty |= ui.radio_value(&mut self.settings.colorblind, mode, mode.label()).changed();
                                    }
                                    ui.add_space(SPACE_SM);
                                    let (best_c, cmp_c, thr_c) = rukh::accessibility::arrow_colors(self.settings.colorblind);
                                    ui.horizontal_wrapped(|ui| {
                                        for (lbl, col) in [
                                            ("Best Arrow", best_c),
                                            ("Compare Arrow", cmp_c),
                                            ("Threat Arrow", thr_c),
                                        ] {
                                            egui::Frame::new()
                                                .fill(col.gamma_multiply(0.22))
                                                .stroke(Stroke::new(1.0_f32, col))
                                                .corner_radius(CornerRadius::same(RADIUS_SM))
                                                .inner_margin(egui::Margin::symmetric(SPACE_SM as i8, SPACE_XS as i8))
                                                .show(ui, |ui| {
                                                    ui.colored_label(col, format!("■ {lbl}"));
                                                });
                                        }
                                    });
                                });

                            ui.add_space(SPACE_SM);
                            egui::Frame::new()
                                .fill(PANEL_BG_DARK)
                                .stroke(Stroke::new(1.0_f32, Color32::from_gray(55)))
                                .corner_radius(CornerRadius::same(RADIUS_MD))
                                .inner_margin(SPACE_MD)
                                .show(ui, |ui| {
                                    ui.label(RichText::new("Voice Announcements (TTS)").strong());
                                    ui.add_space(SPACE_XS);
                                    dirty |= ui.checkbox(&mut self.settings.tts_enabled, tr(lang, "tts_enabled")).changed();
                                    dirty |= ui.add(egui::Slider::new(&mut self.settings.tts_rate, -4..=4).text(tr(lang, "tts_rate"))).changed();
                                    ui.add_space(SPACE_XS);
                                    ui.horizontal_wrapped(|ui| {
                                        if ui.button(tr(lang, "test_voice")).clicked() {
                                            self.voice.speak("Knight to f3, check", self.settings.tts_rate);
                                        }
                                        ui.label(RichText::new("Sample: \"Knight to f3, check\"").small().color(TEXT_DIM));
                                    });
                                });
                        }
                        SettingsTab::Engines => {
                            ui.label(RichText::new("Active Engine").strong());
                            let mut picked = self.engine_choice.clone();
                            egui::ComboBox::from_id_salt("engine_box")
                                .selected_text(picked.label())
                                .show_ui(ui, |ui| {
                                    for c in &self.available_engines {
                                        ui.selectable_value(&mut picked, c.clone(), c.label());
                                    }
                                });
                            if picked != self.engine_choice {
                                self.switch_engine(picked);
                            }
                            ui.label(RichText::new(stockfish_dl::engine_description(&self.engine_choice)).small().color(TEXT_DIM));

                            ui.separator();
                            // Advanced UCI Options (#4)
                            let eng_key = self.engine_choice.label();
                            ui.label(RichText::new(format!("Advanced UCI Options ({eng_key})")).strong());
                            let max_t = self.hw.logical_cores.max(1);
                            let ucfg = self.settings.uci_for(&eng_key, if self.hw.is_low_end() { 1 } else { 2 }, if self.hw.is_low_end() { 32 } else { 128 });
                            dirty |= ui.add(egui::Slider::new(&mut ucfg.threads, 1..=max_t).text("Threads")).changed();
                            dirty |= ui.add(egui::Slider::new(&mut ucfg.hash_mb, 16..=2048).text("Hash (MB)")).changed();
                            dirty |= ui.checkbox(&mut ucfg.ponder, "Ponder").changed();
                            dirty |= ui.checkbox(&mut ucfg.use_contempt, "Send Contempt").changed();
                            if ucfg.use_contempt {
                                dirty |= ui.add(egui::Slider::new(&mut ucfg.contempt, -100..=100).text("Contempt")).changed();
                            }
                            ui.horizontal(|ui| {
                                ui.label("SyzygyPath:");
                                let sw = (ui.available_width() - 4.0).max(120.0);
                                dirty |= ui.add(egui::TextEdit::singleline(&mut ucfg.syzygy_path).desired_width(sw)).changed();
                            });
                            dirty |= ui.checkbox(&mut ucfg.limit_strength, "UCI_LimitStrength").changed();
                            if ucfg.limit_strength {
                                dirty |= ui.add(egui::Slider::new(&mut ucfg.uci_elo, 400..=3200).text("UCI_Elo")).changed();
                            }
                            if ui.button("Apply & Restart Active Engine").clicked() {
                                let c = self.engine_choice.clone();
                                self.switch_engine(c);
                                self.settings.save();
                                self.set_toast("Engine restarted with new UCI settings.", false);
                            }

                            ui.separator();
                            // Review Speed Presets (#8)
                            ui.label(RichText::new("Review Preset").strong());
                            ui.horizontal_wrapped(|ui| {
                                for &pr in ReviewPreset::ALL {
                                    if ui.selectable_value(&mut self.settings.review_preset, pr, pr.label()).changed() {
                                        if pr != ReviewPreset::Custom {
                                            let (d, _, m) = pr.params(self.review_depth);
                                            self.review_depth = d;
                                            self.settings.review_depth = d;
                                            self.multipv = m;
                                            self.settings.multipv = m;
                                        }
                                        dirty = true;
                                    }
                                }
                            });
                            if ui.add(egui::Slider::new(&mut self.review_depth, 6..=24).text("Review depth")).changed() {
                                self.settings.review_preset = ReviewPreset::Custom;
                                self.settings.review_depth = self.review_depth;
                                dirty = true;
                            }
                            dirty |= ui.add(egui::Slider::new(&mut self.review_workers, 1..=max_t).text("Parallel workers")).changed();
                            if ui.add(egui::Slider::new(&mut self.multipv, 1..=5).text("Live MultiPV lines")).changed() {
                                self.settings.multipv = self.multipv;
                                dirty = true;
                                self.trigger_live();
                            }

                            ui.separator();
                            // Classification Thresholds (#9)
                            ui.label(RichText::new("Classification Thresholds").strong());
                            let mut cls_dirty = false;
                            ui.horizontal_wrapped(|ui| {
                                if ui.small_button("Expected Points").clicked() {
                                    self.settings.classification = ClassificationConfig::expected_points();
                                    cls_dirty = true;
                                }
                                if ui.small_button("Strict").clicked() {
                                    self.settings.classification = ClassificationConfig::strict();
                                    cls_dirty = true;
                                }
                                if ui.small_button("Standard").clicked() {
                                    self.settings.classification = ClassificationConfig::default();
                                    cls_dirty = true;
                                }
                                if ui.small_button("Lichess (5/10/15)").clicked() {
                                    self.settings.classification = ClassificationConfig::lichess();
                                    cls_dirty = true;
                                }
                                if ui.small_button("Relaxed").clicked() {
                                    self.settings.classification = ClassificationConfig::relaxed();
                                    cls_dirty = true;
                                }
                            });
                            let cc = &mut self.settings.classification;
                            cls_dirty |= ui.add(egui::Slider::new(&mut cc.book_max_loss, 2.0..=12.0).text("Theory (Book) max loss%")).changed();
                            cls_dirty |= ui.add(egui::Slider::new(&mut cc.good_max_loss, 1.5..=10.0).text("Good max loss%")).changed();
                            cls_dirty |= ui.add(egui::Slider::new(&mut cc.inaccuracy_max_loss, 4.0..=18.0).text("Inaccuracy max loss%")).changed();
                            cls_dirty |= ui.add(egui::Slider::new(&mut cc.blunder_min_loss, 10.0..=30.0).text("Blunder min loss%")).changed();
                            cls_dirty |= ui.add(egui::Slider::new(&mut cc.brilliant_min_sharpness, 4.0..=20.0).text("Brilliant min sharpness%")).changed();
                            cls_dirty |= ui.add(egui::Slider::new(&mut cc.great_min_sharpness, 8.0..=25.0).text("Great min sharpness%")).changed();
                            cls_dirty |= ui.add(egui::Slider::new(&mut cc.acc_decay_k, 0.035..=0.075).step_by(0.001).text("Accuracy Decay (k)")).changed();
                            cls_dirty |= ui.add(egui::Slider::new(&mut cc.acc_weighted_ratio, 0.20..=0.80).step_by(0.05).text("Volatility Weight Ratio")).changed();
                            if cls_dirty {
                                dirty = true;
                                self.review.recompute_with_config(&self.game, &self.book, &self.settings.classification);
                            }

                            ui.separator();
                            ui.label(RichText::new("Download Open-Source Engines").strong());
                            if !self.settings.allow_internet {
                                ui.horizontal_wrapped(|ui| {
                                    ui.label(RichText::new("Internet access is disabled. Enable it to download engines.").small().color(Color32::from_rgb(245, 200, 95)));
                                    if ui.button(tr(lang, "enable_internet")).clicked() {
                                        self.settings.allow_internet = true;
                                        dirty = true;
                                    }
                                });
                            }
                            let sf_busy = self.sf_dl_rx.is_some();
                            for entry in stockfish_dl::ENGINE_CATALOG {
                                egui::Frame::new().fill(PANEL_BG_DARK).corner_radius(CornerRadius::same(RADIUS_MD)).inner_margin(SPACE_SM).show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        let desc_w = (ui.available_width() - 96.0).max(140.0);
                                        ui.vertical(|ui| {
                                            ui.set_max_width(desc_w);
                                            ui.label(RichText::new(entry.name).strong().size(13.0));
                                            ui.label(RichText::new(entry.description).small().color(TEXT_DIM));
                                        });
                                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                            if ui.add_enabled(!sf_busy && self.settings.allow_internet, egui::Button::new("Download")).clicked() {
                                                let hw = self.hw.clone();
                                                let eng_dir = self.engines_dir.clone();
                                                let (tx, rx) = mpsc::channel();
                                                let entry_ref = entry;
                                                std::thread::spawn(move || {
                                                    let _ = tx.send(stockfish_dl::download_catalog_engine(
                                                        entry_ref,
                                                        &eng_dir,
                                                        &hw,
                                                    ));
                                                });
                                                self.sf_dl_rx = Some(rx);
                                                self.sf_dl_status = Some(format!("Downloading {}...", entry.name));
                                            }
                                        });
                                    });
                                });
                            }
                            if let Some(s) = &self.sf_dl_status {
                                ui.label(RichText::new(s).small().color(ACCENT));
                            }
                        }
                        SettingsTab::Plugins => {
                            egui::Frame::new()
                                .fill(PANEL_BG_DARK)
                                .stroke(Stroke::new(1.0_f32, Color32::from_gray(55)))
                                .corner_radius(CornerRadius::same(RADIUS_MD))
                                .inner_margin(SPACE_MD)
                                .show(ui, |ui| {
                                    ui.label(RichText::new("Local Plugins & Custom Themes").strong());
                                    ui.add_space(SPACE_XS);
                                    ui.horizontal_wrapped(|ui| {
                                        if ui.button("Rescan plugins/").clicked() {
                                            self.plugins = scan_plugins();
                                            self.set_toast(format!(
                                                "Scanned plugins: {} themes, {} piece sets, {} sound packs.",
                                                self.plugins.themes.len(),
                                                self.plugins.piece_sets.len(),
                                                self.plugins.sound_packs.len()
                                            ), false);
                                        }
                                        if ui.button("Open plugins/ folder").clicked() {
                                            let _ = std::fs::create_dir_all(plugins_root());
                                            #[cfg(windows)]
                                            {
                                                let _ = std::process::Command::new("explorer").arg(plugins_root()).spawn();
                                            }
                                        }
                                    });
                                    ui.add_space(SPACE_XS);
                                    ui.label(
                                        RichText::new(format!(
                                            "Themes: {} | Piece Sets: {} | Sound Packs: {}",
                                            self.plugins.themes.len(),
                                            self.plugins.piece_sets.len(),
                                            self.plugins.sound_packs.len()
                                        ))
                                        .small()
                                        .color(ACCENT),
                                    );
                                    if self.plugins.themes.is_empty()
                                        && self.plugins.piece_sets.is_empty()
                                        && self.plugins.sound_packs.is_empty()
                                    {
                                        ui.label(RichText::new("No external plugins discovered yet.").small().color(TEXT_DIM));
                                    } else {
                                        if !self.plugins.themes.is_empty() {
                                            let names: Vec<&str> = self.plugins.themes.iter().map(|t| t.name.as_str()).collect();
                                            ui.label(RichText::new(format!("Themes: {}", names.join(", "))).small().color(TEXT_DIM));
                                        }
                                        if !self.plugins.piece_sets.is_empty() {
                                            ui.label(RichText::new(format!("Pieces: {}", self.plugins.piece_sets.join(", "))).small().color(TEXT_DIM));
                                        }
                                        if !self.plugins.sound_packs.is_empty() {
                                            ui.label(RichText::new(format!("Sounds: {}", self.plugins.sound_packs.join(", "))).small().color(TEXT_DIM));
                                        }
                                    }
                                });

                            ui.add_space(SPACE_SM);
                            egui::Frame::new()
                                .fill(PANEL_BG_DARK)
                                .stroke(Stroke::new(1.0_f32, Color32::from_gray(55)))
                                .corner_radius(CornerRadius::same(RADIUS_MD))
                                .inner_margin(SPACE_MD)
                                .show(ui, |ui| {
                                    ui.label(RichText::new("Custom Board Theme Builder").strong());
                                    ui.add_space(SPACE_XS);
                                    ui.horizontal(|ui| {
                                        ui.label("Name:");
                                        let nw = (ui.available_width() - 4.0).max(140.0);
                                        ui.add(egui::TextEdit::singleline(&mut self.plugin_new_theme.name).desired_width(nw));
                                    });
                                    ui.add_space(SPACE_XS);
                                    egui::Grid::new("plugin_theme_colors_grid")
                                        .spacing([SPACE_LG, SPACE_SM])
                                        .show(ui, |ui| {
                                            ui.label("Light:");
                                            ui.color_edit_button_srgb(&mut self.plugin_new_theme.light);
                                            ui.label("Dark:");
                                            ui.color_edit_button_srgb(&mut self.plugin_new_theme.dark);
                                            ui.end_row();
                                            ui.label("Last L:");
                                            ui.color_edit_button_srgb(&mut self.plugin_new_theme.last_move_light);
                                            ui.label("Last D:");
                                            ui.color_edit_button_srgb(&mut self.plugin_new_theme.last_move_dark);
                                            ui.end_row();
                                        });
                                    ui.add_space(SPACE_SM);
                                    if ui.button("Save & Activate Custom Theme").clicked() {
                                        let t = CustomBoardTheme {
                                            coord_on_light: self.plugin_new_theme.dark,
                                            coord_on_dark: self.plugin_new_theme.light,
                                            ..self.plugin_new_theme.clone()
                                        };
                                        match save_custom_theme(&t) {
                                            Ok(p) => {
                                                self.plugins = scan_plugins();
                                                self.theme_name = t.name.clone();
                                                self.settings.theme_name = t.name;
                                                dirty = true;
                                                self.set_toast(format!("Saved theme to {}", p.display()), false);
                                            }
                                            Err(e) => {
                                                self.set_toast(e, true);
                                            }
                                        }
                                    }
                                });
                        }
                        SettingsTab::Ai => {
                            let configured = !self.ai_cfg.api_key.trim().is_empty();
                            egui::Frame::new()
                                .fill(PANEL_BG_DARK)
                                .stroke(Stroke::new(1.0_f32, Color32::from_gray(55)))
                                .corner_radius(CornerRadius::same(RADIUS_MD))
                                .inner_margin(SPACE_MD)
                                .show(ui, |ui| {
                                    ui.horizontal_wrapped(|ui| {
                                        ui.label(RichText::new("AI Coach (Groq API)").strong());
                                        let (st_txt, st_col) = if configured {
                                            ("Configured", ACCENT)
                                        } else {
                                            ("Not set", TEXT_DIM)
                                        };
                                        ui.label(RichText::new(format!("• {st_txt}")).small().color(st_col));
                                    });
                                    ui.add_space(SPACE_SM);
                                    ui.horizontal(|ui| {
                                        ui.label("API Key:");
                                        let kw = (ui.available_width() - 4.0).max(160.0);
                                        ui.add(egui::TextEdit::singleline(&mut self.ai_cfg.api_key).password(true).desired_width(kw));
                                    });
                                    ui.add_space(SPACE_SM);
                                    ui.horizontal_wrapped(|ui| {
                                        ui.label("Model:");
                                        egui::ComboBox::from_id_salt("groq_model_box")
                                            .selected_text(&self.ai_cfg.model)
                                            .show_ui(ui, |ui| {
                                                for &m in GROQ_MODELS {
                                                    ui.selectable_value(&mut self.ai_cfg.model, m.to_string(), m);
                                                }
                                            });
                                    });
                                    ui.add_space(SPACE_SM);
                                    if ui.button("Save AI Settings").clicked() {
                                        self.ai_cfg.save();
                                        self.set_toast("Groq AI settings saved.", false);
                                    }
                                });
                            ui.add_space(SPACE_SM);
                            egui::Frame::new()
                                .fill(PANEL_BG_DARK)
                                .corner_radius(CornerRadius::same(RADIUS_MD))
                                .inner_margin(SPACE_MD)
                                .show(ui, |ui| {
                                    ui.label(
                                        RichText::new("Your Groq API key is stored locally on this machine and only sent when you request an AI Coach explanation.")
                                            .small()
                                            .color(TEXT_DIM),
                                    );
                                });
                        }
                    }
                });
            });
        if dirty {
            self.settings.hold_and_release = self.hold_and_release;
            self.settings.allow_premove = self.allow_premove;
            self.settings.allow_multipremove = self.allow_multipremove;
            self.settings.review_depth = self.review_depth;
            self.settings.review_workers = self.review_workers;
            self.settings.sound_enabled = self.sound.enabled;
            self.settings.save();
        }
        if !open {
            self.show_settings = false;
        }
    }
}
