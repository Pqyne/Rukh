//! Brilliant Clip Studio: renders short animated GIF clips (9:16 vertical or 1:1)
//! directly using tiny_skia + resvg + gif crate, with optional ffmpeg MP4 conversion.

use crate::game::move_squares;
use crate::game::{GameRecord, GameSource};
use crate::pgn::parse_pgn;
use crate::theme::BoardTheme;
use resvg::tiny_skia::{Color, Paint, PathBuilder, Pixmap, Rect, Stroke, Transform};
use shakmaty::{Color as ChessColor, Piece, Position, Role, Square};
use std::collections::HashMap;
use std::fs::File as StdFile;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClipAspect {
    Vertical9x16,
    Square1x1,
}

impl ClipAspect {
    pub fn dims(self) -> (u32, u32) {
        match self {
            ClipAspect::Vertical9x16 => (360, 640),
            ClipAspect::Square1x1 => (480, 480),
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            ClipAspect::Vertical9x16 => "9:16 Vertical (Shorts/Reels)",
            ClipAspect::Square1x1 => "1:1 Square",
        }
    }
}

#[derive(Clone, Debug)]
pub struct ClipConfig {
    pub pgn: String,
    pub focus_ply: usize,
    pub plies_before: usize,
    pub plies_after: usize,
    pub frame_delay_ms: u16,
    pub aspect: ClipAspect,
    pub theme: BoardTheme,
    pub piece_set: String,
    pub flipped: bool,
    pub show_arrows: bool,
    pub export_mp4_if_available: bool,
}

pub fn ffmpeg_available() -> bool {
    static FFMPEG_OK: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *FFMPEG_OK.get_or_init(|| {
        let mut cmd = std::process::Command::new("ffmpeg");
        cmd.arg("-version")
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000);
        }
        cmd.status().map(|s| s.success()).unwrap_or(false)
    })
}

pub fn convert_gif_to_mp4(gif_path: &Path) -> Result<PathBuf, String> {
    let mp4_path = gif_path.with_extension("mp4");
    let mut cmd = std::process::Command::new("ffmpeg");
    cmd.args([
        "-y",
        "-i",
        &gif_path.to_string_lossy(),
        "-movflags",
        "faststart",
        "-pix_fmt",
        "yuv420p",
        "-vf",
        "scale=trunc(iw/2)*2:trunc(ih/2)*2",
        &mp4_path.to_string_lossy(),
    ]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let st = cmd.status().map_err(|e| format!("ffmpeg error: {e}"))?;
    if !st.success() {
        return Err("ffmpeg failed to convert GIF to MP4.".into());
    }
    Ok(mp4_path)
}

fn load_piece_pixmaps(piece_set: &str, sq_px: u32) -> HashMap<(ChessColor, Role), Pixmap> {
    let mut out = HashMap::new();
    let codes = [
        (ChessColor::White, Role::King, "wK"),
        (ChessColor::White, Role::Queen, "wQ"),
        (ChessColor::White, Role::Rook, "wR"),
        (ChessColor::White, Role::Bishop, "wB"),
        (ChessColor::White, Role::Knight, "wN"),
        (ChessColor::White, Role::Pawn, "wP"),
        (ChessColor::Black, Role::King, "bK"),
        (ChessColor::Black, Role::Queen, "bQ"),
        (ChessColor::Black, Role::Rook, "bR"),
        (ChessColor::Black, Role::Bishop, "bB"),
        (ChessColor::Black, Role::Knight, "bN"),
        (ChessColor::Black, Role::Pawn, "bP"),
    ];
    let opt = resvg::usvg::Options::default();
    let candidates = [
        crate::plugins::plugins_root().join("pieces").join(piece_set),
        PathBuf::from("assets").join("pieces").join(piece_set),
        PathBuf::from("assets").join("pieces").join("cburnett"),
    ];
    for (c, r, code) in codes {
        for dir in &candidates {
            let svg_path = dir.join(format!("{code}.svg"));
            if let Ok(bytes) = std::fs::read(&svg_path) {
                if let Ok(tree) = resvg::usvg::Tree::from_data(&bytes, &opt) {
                    let sz = tree.size();
                    let sc = (sq_px as f32 / sz.width().max(1.0)).min(sq_px as f32 / sz.height().max(1.0));
                    if let Some(mut pm) = Pixmap::new(sq_px, sq_px) {
                        let dx = (sq_px as f32 - sz.width() * sc) * 0.5;
                        let dy = (sq_px as f32 - sz.height() * sc) * 0.5;
                        resvg::render(
                            &tree,
                            Transform::from_scale(sc, sc).post_translate(dx, dy),
                            &mut pm.as_mut(),
                        );
                        out.insert((c, r), pm);
                        break;
                    }
                }
            }
            let png_path = dir.join(format!("{code}.png"));
            if let Ok(bytes) = std::fs::read(&png_path) {
                if let Ok(img) = image::load_from_memory(&bytes) {
                    let rgba = img
                        .resize_exact(sq_px, sq_px, image::imageops::FilterType::Lanczos3)
                        .to_rgba8();
                    if let Some(mut pm) = Pixmap::new(sq_px, sq_px) {
                        let dst = pm.data_mut();
                        for (i, ch) in rgba.as_raw().chunks_exact(4).enumerate() {
                            let a = ch[3] as f32 / 255.0;
                            dst[i * 4] = (ch[0] as f32 * a) as u8;
                            dst[i * 4 + 1] = (ch[1] as f32 * a) as u8;
                            dst[i * 4 + 2] = (ch[2] as f32 * a) as u8;
                            dst[i * 4 + 3] = ch[3];
                        }
                        out.insert((c, r), pm);
                        break;
                    }
                }
            }
        }
    }
    out
}

fn fill_rect(pm: &mut Pixmap, x: f32, y: f32, w: f32, h: f32, r: u8, g: u8, b: u8, a: u8) {
    if let Some(rect) = Rect::from_xywh(x, y, w, h) {
        let mut paint = Paint::default();
        paint.set_color(Color::from_rgba8(r, g, b, a));
        paint.anti_alias = true;
        pm.fill_rect(rect, &paint, Transform::identity(), None);
    }
}

fn knight_elbow_xy(x1: f32, y1: f32, x2: f32, y2: f32, sq_px: f32) -> Option<(f32, f32)> {
    if sq_px <= 0.0 {
        return None;
    }
    let dx = x2 - x1;
    let dy = y2 - y1;
    let gx = (dx / sq_px).round().abs();
    let gy = (dy / sq_px).round().abs();
    let eps = sq_px * 0.15;
    if (dx.abs() - gx * sq_px).abs() >= eps || (dy.abs() - gy * sq_px).abs() >= eps {
        return None;
    }
    if (gx - 2.0).abs() < 0.01 && (gy - 1.0).abs() < 0.01 {
        Some((x2, y1))
    } else if (gx - 1.0).abs() < 0.01 && (gy - 2.0).abs() < 0.01 {
        Some((x1, y2))
    } else {
        None
    }
}

fn draw_arrow_pm(pm: &mut Pixmap, x1: f32, y1: f32, x2: f32, y2: f32, sq_px: f32) {
    let dx = x2 - x1;
    let dy = y2 - y1;
    let len = (dx * dx + dy * dy).sqrt();
    if len < 4.0 {
        return;
    }
    if let Some((ex, ey)) = knight_elbow_xy(x1, y1, x2, y2, sq_px) {
        let l1 = ((ex - x1).powi(2) + (ey - y1).powi(2)).sqrt();
        let l2 = ((x2 - ex).powi(2) + (y2 - ey).powi(2)).sqrt();
        if l1 > 0.0 && l2 > 0.0 {
            let d1x = (ex - x1) / l1;
            let d1y = (ey - y1) / l1;
            let d2x = (x2 - ex) / l2;
            let d2y = (y2 - ey) / l2;
            let w = sq_px * 0.085;
            let head_len = sq_px * 0.34;
            let head_w = sq_px * 0.22;
            let sx = x1 + d1x * (sq_px * 0.14);
            let sy = y1 + d1y * (sq_px * 0.14);
            let tx = x2 - d2x * (sq_px * 0.08);
            let ty = y2 - d2y * (sq_px * 0.08);
            let nx = tx - d2x * head_len;
            let ny = ty - d2y * head_len;

            let mut pb = PathBuilder::new();
            pb.move_to(sx - d2x * w, sy - d2y * w);
            pb.line_to(ex + d1x * w - d2x * w, ey + d1y * w - d2y * w);
            pb.line_to(nx + d1x * w, ny + d1y * w);
            pb.line_to(nx + d1x * head_w, ny + d1y * head_w);
            pb.line_to(tx, ty);
            pb.line_to(nx - d1x * head_w, ny - d1y * head_w);
            pb.line_to(nx - d1x * w, ny - d1y * w);
            pb.line_to(ex - d1x * w + d2x * w, ey - d1y * w + d2y * w);
            pb.line_to(sx + d2x * w, sy + d2y * w);
            pb.close();
            if let Some(path) = pb.finish() {
                let mut paint = Paint::default();
                paint.set_color(Color::from_rgba8(70, 195, 115, 225));
                paint.anti_alias = true;
                pm.fill_path(
                    &path,
                    &paint,
                    resvg::tiny_skia::FillRule::Winding,
                    Transform::identity(),
                    None,
                );
            }
            return;
        }
    }
    let ux = dx / len;
    let uy = dy / len;
    let px = -uy;
    let py = ux;
    let head = sq_px * 0.32;
    let neck_x = x2 - ux * head;
    let neck_y = y2 - uy * head;
    let mut pb = PathBuilder::new();
    pb.move_to(x1, y1);
    pb.line_to(neck_x, neck_y);
    if let Some(path) = pb.finish() {
        let mut paint = Paint::default();
        paint.set_color(Color::from_rgba8(70, 195, 115, 220));
        paint.anti_alias = true;
        let stroke = Stroke {
            width: sq_px * 0.16,
            ..Default::default()
        };
        pm.stroke_path(&path, &paint, &stroke, Transform::identity(), None);
    }
    let mut hpb = PathBuilder::new();
    hpb.move_to(x2, y2);
    hpb.line_to(neck_x + px * head * 0.65, neck_y + py * head * 0.65);
    hpb.line_to(neck_x - px * head * 0.65, neck_y - py * head * 0.65);
    hpb.close();
    if let Some(path) = hpb.finish() {
        let mut paint = Paint::default();
        paint.set_color(Color::from_rgba8(70, 195, 115, 235));
        paint.anti_alias = true;
        pm.fill_path(&path, &paint, resvg::tiny_skia::FillRule::Winding, Transform::identity(), None);
    }
}

pub fn render_clip_gif(cfg: &ClipConfig) -> Result<PathBuf, String> {
    let parsed = parse_pgn(&cfg.pgn);
    let first = parsed.first().ok_or("No valid game found in PGN")?;
    let game = GameRecord::from_pgn(first, GameSource::Pgn)?;
    if game.is_empty() {
        return Err("Game has no moves to render.".into());
    }
    let focus_ply = cfg.focus_ply.min(game.len());
    let start_ply = focus_ply.saturating_sub(cfg.plies_before);
    let end_ply = (focus_ply + cfg.plies_after).min(game.len());

    let (w, h) = cfg.aspect.dims();
    let board_px = (w.min(h) as f32 * 0.92 / 8.0).floor() * 8.0;
    let sq_px = board_px / 8.0;
    let ox = (w as f32 - board_px) * 0.5;
    let oy = (h as f32 - board_px) * 0.5;

    let piece_pms = load_piece_pixmaps(&cfg.piece_set, (sq_px * 0.92).round().max(16.0) as u32);

    let _ = std::fs::create_dir_all("exports");
    let ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let out_path = PathBuf::from(format!("exports/rukh_clip_{ts}.gif"));
    let mut file = StdFile::create(&out_path).map_err(|e| format!("Cannot create GIF: {e}"))?;
    let mut encoder = gif::Encoder::new(&mut file, w as u16, h as u16, &[])
        .map_err(|e| format!("GIF init error: {e}"))?;
    encoder
        .set_repeat(gif::Repeat::Infinite)
        .map_err(|e| format!("GIF repeat error: {e}"))?;

    for ply in start_ply..=end_ply {
        let mut pm = Pixmap::new(w, h).ok_or("Cannot allocate frame")?;
        fill_rect(&mut pm, 0.0, 0.0, w as f32, h as f32, 22, 21, 19, 255);
        // Subtle accent bars at top & bottom for Reels/Shorts polish.
        fill_rect(&mut pm, 0.0, 0.0, w as f32, 6.0, 129, 182, 76, 255);
        fill_rect(&mut pm, ox - 4.0, oy - 4.0, board_px + 8.0, board_px + 8.0, 48, 46, 42, 255);

        let last_mv = (ply > 0).then(|| move_squares(&game.moves[ply - 1]));
        for idx in 0..64u32 {
            let sq = Square::new(idx);
            let f = u32::from(sq.file()) as f32;
            let r = u32::from(sq.rank()) as f32;
            let col = if cfg.flipped { 7.0 - f } else { f };
            let row = if cfg.flipped { r } else { 7.0 - r };
            let x = ox + col * sq_px;
            let y = oy + row * sq_px;
            let is_last = last_mv.map(|(a, b)| a == sq || b == sq).unwrap_or(false);
            let c = match (sq.is_light(), is_last) {
                (true, false) => cfg.theme.light,
                (false, false) => cfg.theme.dark,
                (true, true) => cfg.theme.last_move_light,
                (false, true) => cfg.theme.last_move_dark,
            };
            fill_rect(&mut pm, x, y, sq_px, sq_px, c.r(), c.g(), c.b(), 255);
        }

        let pos = &game.positions[ply];
        let margin = sq_px * 0.04;
        for (sq, piece) in pos.board().iter() {
            let Piece { color, role } = piece;
            if let Some(p_pm) = piece_pms.get(&(color, role)) {
                let f = u32::from(sq.file()) as f32;
                let r = u32::from(sq.rank()) as f32;
                let col = if cfg.flipped { 7.0 - f } else { f };
                let row = if cfg.flipped { r } else { 7.0 - r };
                let x = (ox + col * sq_px + margin).round() as i32;
                let y = (oy + row * sq_px + margin).round() as i32;
                pm.draw_pixmap(
                    x,
                    y,
                    p_pm.as_ref(),
                    &resvg::tiny_skia::PixmapPaint::default(),
                    Transform::identity(),
                    None,
                );
            }
        }

        if cfg.show_arrows {
            if let Some((a, b)) = last_mv {
                let center = |sq: Square| {
                    let f = u32::from(sq.file()) as f32;
                    let r = u32::from(sq.rank()) as f32;
                    let col = if cfg.flipped { 7.0 - f } else { f };
                    let row = if cfg.flipped { r } else { 7.0 - r };
                    (ox + (col + 0.5) * sq_px, oy + (row + 0.5) * sq_px)
                };
                let (x1, y1) = center(a);
                let (x2, y2) = center(b);
                draw_arrow_pm(&mut pm, x1, y1, x2, y2, sq_px);
            }
        }

        // Convert premultiplied RGBA to unpremultiplied RGBA for gif crate.
        let mut rgba = pm.take();
        for ch in rgba.chunks_exact_mut(4) {
            let a = ch[3];
            if a > 0 && a < 255 {
                let af = 255.0 / a as f32;
                ch[0] = ((ch[0] as f32 * af).min(255.0)) as u8;
                ch[1] = ((ch[1] as f32 * af).min(255.0)) as u8;
                ch[2] = ((ch[2] as f32 * af).min(255.0)) as u8;
            }
            ch[3] = 255;
        }
        let mut frame = gif::Frame::from_rgba_speed(w as u16, h as u16, &mut rgba, 10);
        let delay_cs = if ply == cfg.focus_ply {
            (cfg.frame_delay_ms as u32 * 2 / 10).max(60) as u16
        } else {
            (cfg.frame_delay_ms / 10).max(20)
        };
        frame.delay = delay_cs;
        encoder
            .write_frame(&frame)
            .map_err(|e| format!("GIF write error: {e}"))?;
    }
    drop(encoder);

    if cfg.export_mp4_if_available && ffmpeg_available() {
        return convert_gif_to_mp4(&out_path);
    }
    Ok(out_path)
}
