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
const OPEN_PREFIX: &str = "RUKH_OPEN ";
const FOCUS_ACK: &[u8] = b"RUKH_OK\n";

fn main() -> eframe::Result<()> {
    std::panic::set_hook(Box::new(|info| {
        let bt = std::backtrace::Backtrace::force_capture();
        let msg = format!("PANIC: {info}\n{bt}\n");
        let _ = std::fs::write("rukh_panic.log", msg);
    }));
    let launch_uri = std::env::args()
        .skip(1)
        .find_map(|arg| rukh::protocol::parse_rukh_uri(&arg).map(|_| arg));

    let listener = match TcpListener::bind(SINGLE_INSTANCE_ADDR) {
        Ok(l) => Some(l),
        Err(_) => {
            if let Ok(addr) = SINGLE_INSTANCE_ADDR.parse::<SocketAddr>() {
                if let Ok(mut s) = TcpStream::connect_timeout(&addr, Duration::from_millis(300)) {
                    let _ = s.set_read_timeout(Some(Duration::from_millis(300)));
                    let _ = s.set_write_timeout(Some(Duration::from_millis(300)));
                    if let Some(ref uri) = launch_uri {
                        let msg = format!("{OPEN_PREFIX}{uri}\n");
                        let _ = s.write_all(msg.as_bytes());
                    } else {
                        let _ = s.write_all(FOCUS_MAGIC);
                    }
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
    let pending_uris: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
    if let Some(uri) = launch_uri {
        if let Some(target) = rukh::protocol::parse_rukh_uri(&uri) {
            if let Ok(mut q) = pending_uris.lock() {
                q.push(target);
            }
        }
    }
    if let Some(listener) = listener {
        let focus_ctx_bg = Arc::clone(&focus_ctx);
        let pending_uris_bg = Arc::clone(&pending_uris);
        std::thread::spawn(move || {
            for mut stream in listener.incoming().flatten() {
                let _ = stream.set_read_timeout(Some(Duration::from_millis(300)));
                let _ = stream.set_write_timeout(Some(Duration::from_millis(300)));
                let mut buf = [0u8; 4096];
                if let Ok(n) = stream.read(&mut buf) {
                    let msg = String::from_utf8_lossy(&buf[..n]);
                    let mut handled = false;
                    if let Some(raw_uri) = msg.strip_prefix(OPEN_PREFIX) {
                        if let Some(target) = rukh::protocol::parse_rukh_uri(raw_uri.trim()) {
                            if let Ok(mut q) = pending_uris_bg.lock() {
                                q.push(target);
                            }
                        }
                        handled = true;
                    } else if msg.starts_with("RUKH_FOCUS") {
                        handled = true;
                    }
                    if handled {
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

    let session = rukh::session::SessionState::load();
    let size = match session.window_size {
        Some([w, h]) if w >= 800.0 && h >= 520.0 => [w, h],
        _ => [1180.0, 760.0],
    };
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Rukh - Chess Analyzer")
        .with_decorations(false)
        .with_resizable(true)
        .with_min_inner_size([800.0, 520.0])
        .with_inner_size(size)
        .with_maximized(session.window_maximized.unwrap_or(true));
    if let Some([x, y]) = session.window_pos {
        if x > -1000.0 && y > -1000.0 && x < 10000.0 && y < 10000.0 {
            viewport = viewport.with_position([x, y]);
        }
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
            Ok(Box::new(RukhApp::new(cc, Arc::clone(&pending_uris))))
        }),
    )
}
