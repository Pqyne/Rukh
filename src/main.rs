#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;

use app::RukhApp;
use eframe::egui;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const SINGLE_INSTANCE_ADDR: &str = "127.0.0.1:47821";
const FOCUS_MAGIC: &[u8] = b"RUKH_FOCUS\n";
const FOCUS_ACK: &[u8] = b"RUKH_OK\n";

fn main() -> eframe::Result<()> {
    // Log panics to rukh_crash.log because release builds hide the console window.
    std::panic::set_hook(Box::new(|info| {
        let msg = format!("{info}\n");
        let _ = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open("rukh_crash.log")
            .and_then(|mut f| std::io::Write::write_all(&mut f, msg.as_bytes()));
    }));

    let listener = match TcpListener::bind(SINGLE_INSTANCE_ADDR) {
        Ok(l) => Some(l),
        Err(_) => {
            if let Ok(addr) = SINGLE_INSTANCE_ADDR.parse::<SocketAddr>() {
                if let Ok(mut s) = TcpStream::connect_timeout(&addr, Duration::from_millis(300)) {
                    let _ = s.set_read_timeout(Some(Duration::from_millis(300)));
                    let _ = s.set_write_timeout(Some(Duration::from_millis(300)));
                    let _ = s.write_all(FOCUS_MAGIC);
                    let mut reply = [0u8; 16];
                    if let Ok(n) = s.read(&mut reply) {
                        if reply[..n].starts_with(b"RUKH_OK") {
                            return Ok(());
                        }
                    }
                }
            }
            // Port is held by an unrelated process; continue starting Rukh normally.
            None
        }
    };

    let focus_ctx: Arc<Mutex<Option<egui::Context>>> = Arc::new(Mutex::new(None));
    if let Some(listener) = listener {
        let focus_ctx_bg = Arc::clone(&focus_ctx);
        std::thread::spawn(move || {
            for mut stream in listener.incoming().flatten() {
                let _ = stream.set_read_timeout(Some(Duration::from_millis(300)));
                let _ = stream.set_write_timeout(Some(Duration::from_millis(300)));
                let mut buf = [0u8; 16];
                if let Ok(n) = stream.read(&mut buf) {
                    if buf[..n].starts_with(b"RUKH_FOCUS") {
                        let _ = stream.write_all(FOCUS_ACK);
                        if let Ok(guard) = focus_ctx_bg.lock() {
                            if let Some(ctx) = guard.as_ref() {
                                ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                                ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                                ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                                ctx.request_repaint();
                            }
                        }
                    }
                }
            }
        });
    }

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
