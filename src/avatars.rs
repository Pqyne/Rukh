//! Player avatar loader: fetches real profile pictures from Chess.com PubAPI
//! in the background and caches them as egui textures.

use crate::net;
use eframe::egui::{ColorImage, Context, TextureHandle, TextureOptions};
use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{self, Receiver, Sender};

pub struct AvatarCache {
    textures: HashMap<String, TextureHandle>,
    requested: HashSet<String>,
    tx: Sender<(String, Option<ColorImage>)>,
    rx: Receiver<(String, Option<ColorImage>)>,
}

impl Default for AvatarCache {
    fn default() -> Self {
        Self::new()
    }
}

impl AvatarCache {
    pub fn new() -> Self {
        let (tx, rx) = mpsc::channel();
        AvatarCache {
            textures: HashMap::new(),
            requested: HashSet::new(),
            tx,
            rx,
        }
    }

    pub fn poll(&mut self, ctx: &Context) {
        while let Ok((key, img_opt)) = self.rx.try_recv() {
            if let Some(img) = img_opt {
                let handle = ctx.load_texture(format!("avatar-{key}"), img, TextureOptions::LINEAR);
                self.textures.insert(key, handle);
                ctx.request_repaint();
            }
        }
    }

    pub fn get(&mut self, username: &str, try_chesscom: bool) -> Option<&TextureHandle> {
        let key = username.trim().to_lowercase();
        if key.is_empty() || key == "?" || key == "white" || key == "black" {
            return None;
        }
        if try_chesscom && net::is_net_allowed() && !self.requested.contains(&key) {
            if !key.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
                return None;
            }
            self.requested.insert(key.clone());
            let tx = self.tx.clone();
            let u = key.clone();
            std::thread::spawn(move || {
                let img = fetch_chesscom_avatar(&u);
                let _ = tx.send((u, img));
            });
        }
        self.textures.get(&key)
    }
}

fn fetch_chesscom_avatar(username: &str) -> Option<ColorImage> {
    if !net::is_net_allowed() {
        return None;
    }
    let url = format!("https://api.chess.com/pub/player/{username}");
    let json = net::get_string_limited(&url, Some("application/json"), 512 * 1024).ok()?;
    let v: serde_json::Value = serde_json::from_str(&json).ok()?;
    let avatar_url = v.get("avatar")?.as_str()?;
    if !avatar_url.starts_with("https://") {
        return None;
    }
    let bytes = net::get_bytes_limited(avatar_url, 2 * 1024 * 1024).ok()?;
    let dyn_img = image::load_from_memory(&bytes).ok()?;
    let rgba = dyn_img.resize_exact(64, 64, image::imageops::FilterType::Triangle).to_rgba8();
    Some(ColorImage::from_rgba_unmultiplied([64, 64], rgba.as_raw()))
}
