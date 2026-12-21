//! Crisp vector (SVG) badges for every move classification, rasterized via resvg.

use crate::review::MoveClass;
use eframe::egui::{ColorImage, Context, TextureHandle, TextureOptions};
use std::collections::HashMap;

pub struct BadgeAtlas {
    textures: HashMap<MoveClass, TextureHandle>,
    rendered_px: u32,
}

impl Default for BadgeAtlas {
    fn default() -> Self {
        Self::new()
    }
}

impl BadgeAtlas {
    pub fn new() -> Self {
        BadgeAtlas {
            textures: HashMap::new(),
            rendered_px: 0,
        }
    }

    pub fn prepare(&mut self, ctx: &Context, raw_px: f32) {
        let px = ((raw_px.round() as u32).max(48) + 7) & !7;
        if px == self.rendered_px && !self.textures.is_empty() {
            return;
        }
        self.textures.clear();
        let opt = resvg::usvg::Options::default();
        for &class in ALL_CLASSES {
            let svg = badge_svg(class);
            if let Some(img) = rasterize_svg(svg, px, &opt) {
                let handle = ctx.load_texture(
                    format!("badge-{:?}-{px}", class),
                    img,
                    TextureOptions::LINEAR,
                );
                self.textures.insert(class, handle);
        }
        }
        self.rendered_px = px;
    }

    pub fn texture(&self, class: MoveClass) -> Option<&TextureHandle> {
        self.textures.get(&class)
    }
}

const ALL_CLASSES: &[MoveClass] = &[
    MoveClass::Brilliant,
    MoveClass::Great,
    MoveClass::Best,
    MoveClass::Excellent,
    MoveClass::Good,
    MoveClass::Book,
    MoveClass::Forced,
    MoveClass::Inaccuracy,
    MoveClass::Mistake,
    MoveClass::Miss,
    MoveClass::Blunder,
];

fn badge_svg(class: MoveClass) -> &'static str {
    match class {
        // Sacrifice (!!): bright teal disc with soft top highlight & bold slanted !! + spark
        MoveClass::Brilliant => r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64">
  <defs><linearGradient id="g" x1="0" y1="0" x2="0" y2="1"><stop offset="0%" stop-color="#2ad6cf"/><stop offset="100%" stop-color="#159691"/></linearGradient></defs>
  <circle cx="32" cy="32" r="30" fill="url(#g)"/>
  <path d="M12 20 A24 24 0 0 1 52 20" fill="none" stroke="#ffffff" stroke-width="2" opacity="0.28" stroke-linecap="round"/>
  <g transform="skewX(-7) translate(4,0)">
    <rect x="20" y="14" width="7.5" height="24" rx="3.7" fill="#ffffff"/>
    <circle cx="23.75" cy="46" r="4.2" fill="#ffffff"/>
    <rect x="34.5" y="14" width="7.5" height="24" rx="3.7" fill="#ffffff"/>
    <circle cx="38.25" cy="46" r="4.2" fill="#ffffff"/>
  </g>
  <path d="M51 11 L52.4 15 L56.5 16.4 L52.4 17.8 L51 21.8 L49.6 17.8 L45.5 16.4 L49.6 15 Z" fill="#ffffff" opacity="0.9"/>
</svg>"##,
        // Critical (!): steel-blue disc with bold slanted !
        MoveClass::Great => r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64">
  <defs><linearGradient id="g" x1="0" y1="0" x2="0" y2="1"><stop offset="0%" stop-color="#6da7db"/><stop offset="100%" stop-color="#4578a8"/></linearGradient></defs>
  <circle cx="32" cy="32" r="30" fill="url(#g)"/>
  <path d="M12 20 A24 24 0 0 1 52 20" fill="none" stroke="#ffffff" stroke-width="2" opacity="0.28" stroke-linecap="round"/>
  <g transform="skewX(-6) translate(3,0)">
    <rect x="28" y="14" width="8.5" height="24" rx="4.2" fill="#ffffff"/>
    <circle cx="32.25" cy="46.5" r="4.6" fill="#ffffff"/>
  </g>
</svg>"##,
        // Top Move (Star): crisp lime-green disc with rounded 5-point star
        MoveClass::Best => r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64">
  <defs><linearGradient id="g" x1="0" y1="0" x2="0" y2="1"><stop offset="0%" stop-color="#9fd14b"/><stop offset="100%" stop-color="#76a32e"/></linearGradient></defs>
  <circle cx="32" cy="32" r="30" fill="url(#g)"/>
  <path d="M12 20 A24 24 0 0 1 52 20" fill="none" stroke="#ffffff" stroke-width="2" opacity="0.28" stroke-linecap="round"/>
  <path d="M32 13 L37.6 24.6 L50.4 26.4 L41.1 35.4 L43.4 48 L32 42 L20.6 48 L22.9 35.4 L13.6 26.4 L26.4 24.6 Z" fill="#ffffff" stroke="#ffffff" stroke-width="2" stroke-linejoin="round"/>
</svg>"##,
        // Strong / Solid: soft sage-green disc with bold check
        MoveClass::Excellent | MoveClass::Good => r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64">
  <defs><linearGradient id="g" x1="0" y1="0" x2="0" y2="1"><stop offset="0%" stop-color="#96c468"/><stop offset="100%" stop-color="#6c9643"/></linearGradient></defs>
  <circle cx="32" cy="32" r="30" fill="url(#g)"/>
  <path d="M12 20 A24 24 0 0 1 52 20" fill="none" stroke="#ffffff" stroke-width="2" opacity="0.25" stroke-linecap="round"/>
  <path d="M18 33 L27.5 43 L46.5 22" fill="none" stroke="#ffffff" stroke-width="7.5" stroke-linecap="round" stroke-linejoin="round"/>
</svg>"##,
        // Theory (Book): deep royal blue disc with clean open book
        MoveClass::Book => r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64">
  <defs><linearGradient id="g" x1="0" y1="0" x2="0" y2="1"><stop offset="0%" stop-color="#3c94ed"/><stop offset="100%" stop-color="#1e62ad"/></linearGradient></defs>
  <circle cx="32" cy="32" r="30" fill="url(#g)"/>
  <path d="M12 20 A24 24 0 0 1 52 20" fill="none" stroke="#ffffff" stroke-width="2" opacity="0.25" stroke-linecap="round"/>
  <path d="M15 21 C21.5 18.5 28 19.5 32 23 C36 19.5 42.5 18.5 49 21 L49 44 C42.5 41.5 36 42.5 32 46 C28 42.5 21.5 41.5 15 44 Z" fill="#ffffff" fill-opacity="0.18" stroke="#ffffff" stroke-width="3.6" stroke-linejoin="round"/>
  <line x1="32" y1="23" x2="32" y2="46" stroke="#ffffff" stroke-width="3.4" stroke-linecap="round"/>
</svg>"##,
        // Only Move (Forced): slate disc with clean arrow
        MoveClass::Forced => r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64">
  <circle cx="32" cy="32" r="30" fill="#7d828a"/>
  <path d="M17 32 L43 32 M33 21 L45 32 L33 43" fill="none" stroke="#ffffff" stroke-width="6.5" stroke-linecap="round" stroke-linejoin="round"/>
</svg>"##,
        // Slip (?!): warm amber-gold disc with ?!
        MoveClass::Inaccuracy => r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64">
  <defs><linearGradient id="g" x1="0" y1="0" x2="0" y2="1"><stop offset="0%" stop-color="#f7ce46"/><stop offset="100%" stop-color="#d49c13"/></linearGradient></defs>
  <circle cx="32" cy="32" r="30" fill="url(#g)"/>
  <path d="M12 20 A24 24 0 0 1 52 20" fill="none" stroke="#ffffff" stroke-width="2" opacity="0.28" stroke-linecap="round"/>
  <path d="M17 24 C17 17.5 27 17.5 27 24 C27 28 22 29 22 34.5" fill="none" stroke="#ffffff" stroke-width="5.8" stroke-linecap="round"/>
  <circle cx="22" cy="44.5" r="3.7" fill="#ffffff"/>
  <rect x="37" y="15.5" width="6.8" height="21" rx="3.4" fill="#ffffff"/>
  <circle cx="40.4" cy="44.5" r="3.7" fill="#ffffff"/>
</svg>"##,
        // Error (?): vivid orange disc with ?
        MoveClass::Mistake => r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64">
  <defs><linearGradient id="g" x1="0" y1="0" x2="0" y2="1"><stop offset="0%" stop-color="#f29d38"/><stop offset="100%" stop-color="#cc6d10"/></linearGradient></defs>
  <circle cx="32" cy="32" r="30" fill="url(#g)"/>
  <path d="M12 20 A24 24 0 0 1 52 20" fill="none" stroke="#ffffff" stroke-width="2" opacity="0.28" stroke-linecap="round"/>
  <path d="M22.5 24 C22.5 16 41.5 16 41.5 24.5 C41.5 30 32 30.5 32 37.5" fill="none" stroke="#ffffff" stroke-width="6.8" stroke-linecap="round"/>
  <circle cx="32" cy="47" r="4.4" fill="#ffffff"/>
</svg>"##,
        // Missed (X): coral-red disc with X
        MoveClass::Miss => r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64">
  <defs><linearGradient id="g" x1="0" y1="0" x2="0" y2="1"><stop offset="0%" stop-color="#eb7860"/><stop offset="100%" stop-color="#c44731"/></linearGradient></defs>
  <circle cx="32" cy="32" r="30" fill="url(#g)"/>
  <path d="M20.5 20.5 L43.5 43.5 M43.5 20.5 L20.5 43.5" fill="none" stroke="#ffffff" stroke-width="7" stroke-linecap="round"/>
</svg>"##,
        // Fatal (??): deep crimson disc with ??
        MoveClass::Blunder => r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64">
  <defs><linearGradient id="g" x1="0" y1="0" x2="0" y2="1"><stop offset="0%" stop-color="#e0433f"/><stop offset="100%" stop-color="#9e1b18"/></linearGradient></defs>
  <circle cx="32" cy="32" r="30" fill="url(#g)"/>
  <path d="M12 20 A24 24 0 0 1 52 20" fill="none" stroke="#ffffff" stroke-width="2" opacity="0.24" stroke-linecap="round"/>
  <path d="M15.5 24 C15.5 17.5 26.5 17.5 26.5 24 C26.5 28 21.2 29 21.2 34.5" fill="none" stroke="#ffffff" stroke-width="5.4" stroke-linecap="round"/>
  <circle cx="21.2" cy="44.5" r="3.5" fill="#ffffff"/>
  <path d="M35.5 24 C35.5 17.5 46.5 17.5 46.5 24 C46.5 28 41.2 29 41.2 34.5" fill="none" stroke="#ffffff" stroke-width="5.4" stroke-linecap="round"/>
  <circle cx="41.2" cy="44.5" r="3.5" fill="#ffffff"/>
</svg>"##,
    }
}

fn rasterize_svg(svg: &str, px: u32, opt: &resvg::usvg::Options) -> Option<ColorImage> {
    let tree = resvg::usvg::Tree::from_data(svg.as_bytes(), opt).ok()?;
    let size = tree.size();
    let sx = px as f32 / size.width().max(1.0);
    let sy = px as f32 / size.height().max(1.0);
    let scale = sx.min(sy);
    let mut pixmap = resvg::tiny_skia::Pixmap::new(px, px)?;
    let tf = resvg::tiny_skia::Transform::from_scale(scale, scale);
    resvg::render(&tree, tf, &mut pixmap.as_mut());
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

/// Crisp surreal/mythic Rukh rook vector icon for the application window.
pub fn app_icon() -> Option<eframe::egui::IconData> {
    const ICON_SVG: &str = include_str!("../assets/rukh_icon.svg");
    let opt = resvg::usvg::Options::default();
    let img = rasterize_svg(ICON_SVG, 128, &opt)?;
    let rgba: Vec<u8> = img.pixels.iter().flat_map(|p| [p.r(), p.g(), p.b(), p.a()]).collect();
    Some(eframe::egui::IconData {
        rgba,
        width: 128,
        height: 128,
    })
}

pub fn app_icon_texture(ctx: &Context) -> Option<TextureHandle> {
    const ICON_SVG: &str = include_str!("../assets/rukh_icon.svg");
    let opt = resvg::usvg::Options::default();
    let img = rasterize_svg(ICON_SVG, 128, &opt)?;
    Some(ctx.load_texture("rukh-app-icon", img, TextureOptions::LINEAR))
}

pub struct MenuIcons {
    pub play_engine: Option<TextureHandle>,
    pub analyze: Option<TextureHandle>,
    pub review: Option<TextureHandle>,
    pub custom_pos: Option<TextureHandle>,
    pub engine_match: Option<TextureHandle>,
    pub stockfish: Option<TextureHandle>,
    pub settings: Option<TextureHandle>,
    pub resign: Option<TextureHandle>,
    pub draw: Option<TextureHandle>,
    pub home: Option<TextureHandle>,
    pub back: Option<TextureHandle>,
    pub flip: Option<TextureHandle>,
    pub history: Option<TextureHandle>,
    pub takeback: Option<TextureHandle>,
    pub result: Option<TextureHandle>,
}

impl MenuIcons {
    pub fn load(ctx: &Context) -> Self {
        let opt = resvg::usvg::Options::default();
        let make = |name: &str, svg: &str| -> Option<TextureHandle> {
            let img = rasterize_svg(svg, 64, &opt)?;
            Some(ctx.load_texture(name, img, TextureOptions::LINEAR))
        };
        MenuIcons {
            play_engine: make("menu-play", r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64"><circle cx="32" cy="32" r="28" fill="#2e5a36"/><path d="M20 44 L44 20 M38 18 L46 18 L46 26 M22 20 L42 40 M18 38 L26 46" stroke="#ffffff" stroke-width="4.5" stroke-linecap="round" stroke-linejoin="round" fill="none"/></svg>"##),
            analyze: make("menu-analyze", r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64"><circle cx="32" cy="32" r="28" fill="#4f7a2d"/><circle cx="28" cy="28" r="11" fill="none" stroke="#ffffff" stroke-width="4.5"/><line x1="36" y1="36" x2="47" y2="47" stroke="#ffffff" stroke-width="5" stroke-linecap="round"/></svg>"##),
            review: make("menu-review", r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64"><circle cx="32" cy="32" r="28" fill="#2b5a91"/><path d="M32 15 L37 25 L48 26.5 L40 34.5 L42 45.5 L32 40 L22 45.5 L24 34.5 L16 26.5 L27 25 Z" fill="#ffffff"/></svg>"##),
            custom_pos: make("menu-custom", r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64"><circle cx="32" cy="32" r="28" fill="#6b4a8c"/><rect x="18" y="18" width="12" height="12" rx="2" fill="#ffffff"/><rect x="34" y="18" width="12" height="12" rx="2" fill="#ffffff" opacity="0.45"/><rect x="18" y="34" width="12" height="12" rx="2" fill="#ffffff" opacity="0.45"/><rect x="34" y="34" width="12" height="12" rx="2" fill="#ffffff"/></svg>"##),
            engine_match: make("menu-eve", r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64"><circle cx="32" cy="32" r="28" fill="#945a22"/><polygon points="26,18 46,32 26,46" fill="#ffffff"/></svg>"##),
            stockfish: make("menu-sf", r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64"><rect x="4" y="4" width="56" height="56" rx="14" fill="#18201b" stroke="#53a548" stroke-width="2.5"/><path d="M18 32 L28 19 L44 21 L53 32 L44 43 L28 45 Z" fill="#53a548"/><path d="M28 19 L37 32 L28 45 L44 43 L53 32 L44 21 Z" fill="#76c442"/><path d="M18 32 L10 22 L12 32 L10 42 Z" fill="#53a548"/><path d="M31 19 L36 12 L42 20 Z" fill="#76c442"/><circle cx="44" cy="29" r="2.6" fill="#101512"/><circle cx="44.8" cy="28.2" r="0.9" fill="#ffffff"/></svg>"##),
            settings: make("menu-settings", r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64"><circle cx="32" cy="32" r="28" fill="#2c333a"/><path d="M32 18 L36 18 L37.5 23 L41.5 24.5 L46 21.5 L48.8 24.3 L45.8 28.8 L47.3 32.8 L52.3 34.3 L52.3 38.3 L47.3 39.8 L45.8 43.8 L48.8 48.3 L46 51.1 L41.5 48.1 L37.5 49.6 L36 54.6 L32 54.6 L30.5 49.6 L26.5 48.1 L22 51.1 L19.2 48.3 L22.2 43.8 L20.7 39.8 L15.7 38.3 L15.7 34.3 L20.7 32.8 L22.2 28.8 L19.2 24.3 L22 21.5 L26.5 24.5 L30.5 23 Z" transform="translate(0,-4.3)" fill="#d0d7de"/><circle cx="32" cy="32" r="7.5" fill="#2c333a"/></svg>"##),
            resign: make("menu-resign", r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64"><circle cx="32" cy="32" r="28" fill="#4a1f22"/><rect x="19" y="14" width="4.5" height="36" rx="2" fill="#ffffff"/><path d="M23.5 16 L46 22 L42 29 L46 36 L23.5 34 Z" fill="#ef5350"/></svg>"##),
            draw: make("menu-draw", r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64"><circle cx="32" cy="32" r="28" fill="#2d4054"/><path d="M32 14 A18 18 0 0 0 32 50 Z" fill="#f0f0f0"/><path d="M32 14 A18 18 0 0 1 32 50 Z" fill="#4c6b8a"/><text x="32" y="38" text-anchor="middle" font-family="sans-serif" font-weight="bold" font-size="18" fill="#18222c">=</text></svg>"##),
            home: make("menu-home", r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64"><circle cx="32" cy="32" r="28" fill="#3a3f2b"/><path d="M32 15 L50 31 L45 31 L45 47 L37 47 L37 36 L27 36 L27 47 L19 47 L19 31 L14 31 Z" fill="#e9eddc"/></svg>"##),
            back: make("menu-back", r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64"><circle cx="32" cy="32" r="28" fill="#2a3b4d"/><path d="M38 17 L23 32 L38 47" stroke="#ffffff" stroke-width="6" stroke-linecap="round" stroke-linejoin="round" fill="none"/></svg>"##),
            flip: make("menu-flip", r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64"><circle cx="32" cy="32" r="28" fill="#2f3a46"/><path d="M18 26 L44 26 M38 19 L45 26 L38 33" stroke="#9ad06a" stroke-width="4.5" stroke-linecap="round" stroke-linejoin="round" fill="none"/><path d="M46 40 L20 40 M26 33 L19 40 L26 47" stroke="#ffffff" stroke-width="4.5" stroke-linecap="round" stroke-linejoin="round" fill="none"/></svg>"##),
            history: make("menu-history", r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64"><circle cx="32" cy="32" r="28" fill="#4a3a63"/><circle cx="32" cy="33" r="14" fill="none" stroke="#ffffff" stroke-width="4.5"/><path d="M32 24 L32 33 L39 37" stroke="#ffffff" stroke-width="4" stroke-linecap="round" stroke-linejoin="round" fill="none"/><path d="M12 24 L18 22 L16 29" stroke="#ffffff" stroke-width="3.5" stroke-linecap="round" stroke-linejoin="round" fill="none"/></svg>"##),
            takeback: make("menu-takeback", r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64"><circle cx="32" cy="32" r="28" fill="#7a4a1c"/><path d="M26 20 L16 29 L26 38" stroke="#ffffff" stroke-width="5" stroke-linecap="round" stroke-linejoin="round" fill="none"/><path d="M17 29 L37 29 C45 29 49 34 49 40 C49 46 45 49 40 49 L34 49" stroke="#ffffff" stroke-width="5" stroke-linecap="round" stroke-linejoin="round" fill="none"/></svg>"##),
            result: make("menu-result", r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64"><circle cx="32" cy="32" r="28" fill="#2b5a91"/><path d="M21 16 L43 16 L43 26 C43 33 38 38 32 38 C26 38 21 33 21 26 Z" fill="#f4c542"/><path d="M21 19 L14 19 C14 27 17 30 22 31 M43 19 L50 19 C50 27 47 30 42 31" stroke="#f4c542" stroke-width="3" fill="none"/><rect x="29" y="38" width="6" height="7" fill="#f4c542"/><rect x="23" y="45" width="18" height="4.5" rx="2" fill="#f4c542"/></svg>"##),
        }
    }
}
