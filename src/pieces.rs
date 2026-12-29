//! Piece SVG loader & high-DPI rasterizer.
//! Downloads piece sets from Lichess (CC BY-SA / open licenses), caches them
//! under `assets/pieces/<set>/`, and rasterizes to exact square pixel size via resvg.

use crate::net;
use eframe::egui::{ColorImage, Context, TextureHandle, TextureOptions};
use shakmaty::{Color, Piece, Role};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};

pub const PIECE_SETS: &[&str] = &[
    "cburnett",
    "merida",
    "california",
    "cardinal",
    "maestro",
    "staunty",
    "alpha",
    "governor",
    "horsey",
    "chessnut",
    "pixel",
];

const PIECE_CODES: [(Color, Role, &str); 12] = [
    (Color::White, Role::King, "wK"),
    (Color::White, Role::Queen, "wQ"),
    (Color::White, Role::Rook, "wR"),
    (Color::White, Role::Bishop, "wB"),
    (Color::White, Role::Knight, "wN"),
    (Color::White, Role::Pawn, "wP"),
    (Color::Black, Role::King, "bK"),
    (Color::Black, Role::Queen, "bQ"),
    (Color::Black, Role::Rook, "bR"),
    (Color::Black, Role::Bishop, "bB"),
    (Color::Black, Role::Knight, "bN"),
    (Color::Black, Role::Pawn, "bP"),
];

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct PieceKey {
    color: Color,
    role: Role,
}

impl From<Piece> for PieceKey {
    fn from(p: Piece) -> Self {
        PieceKey { color: p.color, role: p.role }
    }
}

enum PieceAsset {
    Svg(Vec<u8>),
    Png(Vec<u8>),
}

pub struct PieceAtlas {
    pub current_set: String,
    assets_dir: PathBuf,
    svgs: HashMap<PieceKey, PieceAsset>,
    textures: HashMap<PieceKey, TextureHandle>,
    rendered_px: u32,
    pending: Option<(String, Receiver<Result<HashMap<PieceKey, Vec<u8>>, String>>)>,
    pub status: Option<String>,
}

impl PieceAtlas {
    pub fn new(assets_dir: PathBuf, initial_set: &str) -> Self {
        let mut atlas = PieceAtlas {
            current_set: initial_set.to_string(),
            assets_dir,
            svgs: HashMap::new(),
            textures: HashMap::new(),
            rendered_px: 0,
            pending: None,
            status: None,
        };
        atlas.load_or_fetch(initial_set);
        atlas
    }

    pub fn all_piece_sets(&self, plugin_sets: &[String]) -> Vec<String> {
        let mut out: Vec<String> = PIECE_SETS.iter().map(|s| s.to_string()).collect();
        for p in plugin_sets {
            if !out.iter().any(|x| x == p) {
                out.push(p.clone());
            }
        }
        out
    }

    pub fn load_or_fetch(&mut self, set: &str) {
        self.current_set = set.to_string();
        self.textures.clear();
        self.rendered_px = 0;

        // 1. Check local plugin directory (plugins/pieces/<set>/) supporting SVG or PNG.
        let plugin_dir = crate::plugins::plugins_root().join("pieces").join(set);
        if let Some(local) = load_local_piece_dir(&plugin_dir) {
            self.svgs = local;
            self.status = None;
            return;
        }

        // 2. Check cached assets/pieces/<set>/.
        let dir = self.assets_dir.join("pieces").join(set);
        if let Some(local) = load_local_piece_dir(&dir) {
            self.svgs = local;
            self.status = None;
            return;
        }

        if !crate::net::is_net_allowed() {
            self.svgs.clear();
            self.status = Some(format!("Pieces '{set}' not cached locally (internet disabled)."));
            return;
        }
        self.svgs.clear();
        self.status = Some(format!("Downloading '{set}' pieces..."));
        let set_name = set.to_string();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let res = download_set(&dir, &set_name);
            let _ = tx.send(res);
        });
        self.pending = Some((set.to_string(), rx));
    }

    pub fn poll(&mut self, ctx: &Context) {
        if let Some((set_name, rx)) = &self.pending {
            if let Ok(res) = rx.try_recv() {
                match res {
                    Ok(map) => {
                        if set_name == &self.current_set {
                            self.svgs = map
                                .into_iter()
                                .map(|(k, v)| (k, PieceAsset::Svg(v)))
                                .collect();
                            self.textures.clear();
                            self.rendered_px = 0;
                            self.status = None;
                        }
                    }
                    Err(e) => {
                        self.status = Some(format!("Piece download failed: {e}"));
                    }
                }
                self.pending = None;
                ctx.request_repaint();
            }
        }
    }

    /// Ensure textures are rasterized at `px` (quantized to multiples of 8 to avoid churn on resize).
    pub fn prepare(&mut self, ctx: &Context, raw_px: f32) {
        self.poll(ctx);
        if self.svgs.is_empty() {
            return;
        }
        let px = ((raw_px.round() as u32).max(24) + 7) & !7;
        if px == self.rendered_px && self.textures.len() == 12 {
            return;
        }
        self.textures.clear();
        let opt = resvg::usvg::Options::default();
        for (key, asset) in &self.svgs {
            let img_opt = match asset {
                PieceAsset::Svg(bytes) => rasterize_svg(bytes, px, &opt),
                PieceAsset::Png(bytes) => decode_png_resized(bytes, px),
            };
            if let Some(img) = img_opt {
                let handle = ctx.load_texture(
                    format!("piece-{}-{:?}-{:?}-{px}", self.current_set, key.color, key.role),
                    img,
                    TextureOptions::LINEAR,
                );
                self.textures.insert(*key, handle);
            }
        }
        self.rendered_px = px;
    }

    pub fn texture(&self, piece: Piece) -> Option<&TextureHandle> {
        self.textures.get(&PieceKey::from(piece))
    }
}

fn load_local_piece_dir(dir: &Path) -> Option<HashMap<PieceKey, PieceAsset>> {
    if !dir.exists() {
        return None;
    }
    let mut local = HashMap::new();
    for (c, r, code) in PIECE_CODES {
        let svg = dir.join(format!("{code}.svg"));
        if let Ok(bytes) = std::fs::read(&svg) {
            if !bytes.is_empty() {
                local.insert(PieceKey { color: c, role: r }, PieceAsset::Svg(bytes));
                continue;
            }
        }
        let png = dir.join(format!("{code}.png"));
        if let Ok(bytes) = std::fs::read(&png) {
            if !bytes.is_empty() {
                local.insert(PieceKey { color: c, role: r }, PieceAsset::Png(bytes));
                continue;
            }
        }
        return None;
    }
    Some(local)
}

fn decode_png_resized(bytes: &[u8], px: u32) -> Option<ColorImage> {
    let img = image::load_from_memory(bytes).ok()?;
    let resized = img.resize_exact(px, px, image::imageops::FilterType::Lanczos3);
    let rgba = resized.to_rgba8();
    Some(ColorImage::from_rgba_unmultiplied(
        [px as usize, px as usize],
        rgba.as_raw(),
    ))
}

fn download_set(dir: &Path, set: &str) -> Result<HashMap<PieceKey, Vec<u8>>, String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let mut map = HashMap::new();
    for (c, r, code) in PIECE_CODES {
        let url = format!("https://raw.githubusercontent.com/lichess-org/lila/master/public/piece/{set}/{code}.svg");
        let bytes = net::get_bytes(&url)?;
        let _ = std::fs::write(dir.join(format!("{code}.svg")), &bytes);
        map.insert(PieceKey { color: c, role: r }, bytes);
    }
    Ok(map)
}

fn rasterize_svg(bytes: &[u8], px: u32, opt: &resvg::usvg::Options) -> Option<ColorImage> {
    let tree = resvg::usvg::Tree::from_data(bytes, opt).ok()?;
    let size = tree.size();
    let sx = px as f32 / size.width().max(1.0);
    let sy = px as f32 / size.height().max(1.0);
    let scale = sx.min(sy);
    let mut pixmap = resvg::tiny_skia::Pixmap::new(px, px)?;
    let dx = (px as f32 - size.width() * scale) * 0.5;
    let dy = (px as f32 - size.height() * scale) * 0.5;
    let tf = resvg::tiny_skia::Transform::from_scale(scale, scale).post_translate(dx, dy);
    resvg::render(&tree, tf, &mut pixmap.as_mut());
    // tiny_skia stores premultiplied RGBA; unpremultiply for egui ColorImage.
    let mut rgba = pixmap.take();
    for chunk in rgba.chunks_exact_mut(4) {
        let a = chunk[3];
        if a > 0 && a < 255 {
            let af = 255.0 / a as f32;
            chunk[0] = ((chunk[0] as f32 * af).min(255.0)) as u8;
            chunk[1] = ((chunk[1] as f32 * af).min(255.0)) as u8;
            chunk[2] = ((chunk[2] as f32 * af).min(255.0)) as u8;
        }
    }
    Some(ColorImage::from_rgba_unmultiplied([px as usize, px as usize], &rgba))
}
