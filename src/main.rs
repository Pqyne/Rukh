#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;

use app::RukhApp;
use eframe::egui;

fn main() -> eframe::Result<()> {
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Rukh - Chess Analyzer")
        .with_inner_size([1180.0, 760.0])
        .with_min_inner_size([840.0, 560.0]);
    if let Some(icon) = rukh::badges::app_icon() {
        viewport = viewport.with_icon(std::sync::Arc::new(icon));
    }
    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };
    eframe::run_native(
        "Rukh",
        options,
        Box::new(|cc| Ok(Box::new(RukhApp::new(cc)))),
    )
}
