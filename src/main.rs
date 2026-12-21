#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;

use app::RukhApp;
use eframe::egui;
use std::io::Write;
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};

const SINGLE_INSTANCE_ADDR: &str = "127.0.0.1:47821";

fn main() -> eframe::Result<()> {
    let listener = match TcpListener::bind(SINGLE_INSTANCE_ADDR) {
        Ok(l) => l,
        Err(_) => {
            if let Ok(mut s) = TcpStream::connect(SINGLE_INSTANCE_ADDR) {
                let _ = s.write_all(b"focus");
            }
            return Ok(());
        }
    };

    let focus_ctx: Arc<Mutex<Option<egui::Context>>> = Arc::new(Mutex::new(None));
    let focus_ctx_bg = Arc::clone(&focus_ctx);
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            drop(stream);
            if let Ok(guard) = focus_ctx_bg.lock() {
                if let Some(ctx) = guard.as_ref() {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                    ctx.request_repaint();
                }
            }
        }
    });

    let lite_mode = std::env::args().any(|a| a == "--lite");
    let mut viewport = egui::ViewportBuilder::default()
        .with_title(if lite_mode { "Rukh Lite - Quick Review" } else { "Rukh - Chess Analyzer" })
        .with_inner_size(if lite_mode { [540.0, 420.0] } else { [1180.0, 760.0] })
        .with_min_inner_size(if lite_mode { [420.0, 320.0] } else { [840.0, 560.0] });
    if lite_mode {
        viewport = viewport.with_always_on_top();
    }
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
        Box::new(move |cc| {
            if let Ok(mut guard) = focus_ctx.lock() {
                *guard = Some(cc.egui_ctx.clone());
            }
            Ok(Box::new(RukhApp::new(cc)))
        }),
    )
}
