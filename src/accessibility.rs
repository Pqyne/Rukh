//! Accessibility helpers: colorblind-friendly palettes and voice move readout (TTS).

use crate::i18n::Lang;
use crate::review::MoveClass;
use crate::theme::BoardTheme;
use eframe::egui::Color32;
use serde::{Deserialize, Serialize};
use std::sync::mpsc::{self, Sender};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ColorblindMode {
    #[default]
    None,
    Deuteranopia,
    Protanopia,
    Tritanopia,
    HighContrast,
}

impl ColorblindMode {
    pub const ALL: &'static [ColorblindMode] = &[
        ColorblindMode::None,
        ColorblindMode::Deuteranopia,
        ColorblindMode::Protanopia,
        ColorblindMode::Tritanopia,
        ColorblindMode::HighContrast,
    ];

    pub fn label(self) -> &'static str {
        match self {
            ColorblindMode::None => "Standard",
            ColorblindMode::Deuteranopia => "Deuteranopia (Red-Green)",
            ColorblindMode::Protanopia => "Protanopia (Red-Weak)",
            ColorblindMode::Tritanopia => "Tritanopia (Blue-Yellow)",
            ColorblindMode::HighContrast => "High Contrast",
        }
    }
}

pub fn class_color(class: MoveClass, mode: ColorblindMode) -> Color32 {
    match mode {
        ColorblindMode::None => class.color(),
        ColorblindMode::Deuteranopia | ColorblindMode::Protanopia => match class {
            MoveClass::Brilliant => Color32::from_rgb(0, 180, 235),
            MoveClass::Great => Color32::from_rgb(86, 155, 225),
            MoveClass::Best | MoveClass::Excellent => Color32::from_rgb(45, 145, 215),
            MoveClass::Good => Color32::from_rgb(100, 170, 225),
            MoveClass::Book => Color32::from_rgb(175, 145, 110),
            MoveClass::Forced => Color32::from_rgb(155, 160, 170),
            MoveClass::Inaccuracy => Color32::from_rgb(245, 215, 70),
            MoveClass::Mistake => Color32::from_rgb(240, 155, 30),
            MoveClass::Miss => Color32::from_rgb(215, 115, 20),
            MoveClass::Blunder => Color32::from_rgb(185, 85, 0),
        },
        ColorblindMode::Tritanopia => match class {
            MoveClass::Brilliant => Color32::from_rgb(25, 195, 190),
            MoveClass::Great => Color32::from_rgb(65, 165, 175),
            MoveClass::Best | MoveClass::Excellent => Color32::from_rgb(40, 175, 155),
            MoveClass::Good => Color32::from_rgb(110, 190, 175),
            MoveClass::Book => Color32::from_rgb(155, 130, 150),
            MoveClass::Forced => Color32::from_rgb(150, 150, 155),
            MoveClass::Inaccuracy => Color32::from_rgb(250, 170, 185),
            MoveClass::Mistake => Color32::from_rgb(235, 105, 120),
            MoveClass::Miss => Color32::from_rgb(220, 75, 95),
            MoveClass::Blunder => Color32::from_rgb(195, 30, 55),
        },
        ColorblindMode::HighContrast => match class {
            MoveClass::Brilliant => Color32::from_rgb(0, 255, 255),
            MoveClass::Great => Color32::from_rgb(100, 190, 255),
            MoveClass::Best | MoveClass::Excellent => Color32::from_rgb(120, 255, 100),
            MoveClass::Good => Color32::from_rgb(190, 255, 160),
            MoveClass::Book => Color32::from_rgb(210, 180, 255),
            MoveClass::Forced => Color32::from_rgb(220, 220, 220),
            MoveClass::Inaccuracy => Color32::from_rgb(255, 240, 0),
            MoveClass::Mistake => Color32::from_rgb(255, 145, 0),
            MoveClass::Miss => Color32::from_rgb(255, 90, 50),
            MoveClass::Blunder => Color32::from_rgb(255, 45, 95),
        },
    }
}

/// Returns (best_arrow, compare_engine_arrow, threat_arrow).
pub fn arrow_colors(mode: ColorblindMode) -> (Color32, Color32, Color32) {
    match mode {
        ColorblindMode::None => (
            Color32::from_rgba_unmultiplied(70, 175, 90, 210),
            Color32::from_rgba_unmultiplied(55, 175, 225, 205),
            Color32::from_rgba_unmultiplied(220, 60, 55, 195),
        ),
        ColorblindMode::Deuteranopia | ColorblindMode::Protanopia => (
            Color32::from_rgba_unmultiplied(0, 130, 225, 220),
            Color32::from_rgba_unmultiplied(150, 95, 235, 210),
            Color32::from_rgba_unmultiplied(240, 145, 0, 215),
        ),
        ColorblindMode::Tritanopia => (
            Color32::from_rgba_unmultiplied(0, 170, 160, 220),
            Color32::from_rgba_unmultiplied(120, 205, 195, 205),
            Color32::from_rgba_unmultiplied(235, 55, 95, 215),
        ),
        ColorblindMode::HighContrast => (
            Color32::from_rgba_unmultiplied(0, 255, 140, 230),
            Color32::from_rgba_unmultiplied(0, 210, 255, 230),
            Color32::from_rgba_unmultiplied(255, 45, 100, 230),
        ),
    }
}

/// Returns (white_control_rgb, black_control_rgb).
pub fn heatmap_colors(mode: ColorblindMode) -> ((u8, u8, u8), (u8, u8, u8)) {
    match mode {
        ColorblindMode::None => ((60, 175, 225), (230, 75, 65)),
        ColorblindMode::Deuteranopia | ColorblindMode::Protanopia => ((35, 145, 235), (240, 150, 20)),
        ColorblindMode::Tritanopia => ((25, 185, 175), (225, 65, 95)),
        ColorblindMode::HighContrast => ((0, 225, 255), (255, 55, 120)),
    }
}

pub fn adjust_board_theme(theme: BoardTheme, mode: ColorblindMode) -> BoardTheme {
    match mode {
        ColorblindMode::None => theme,
        ColorblindMode::HighContrast => BoardTheme {
            name: "High Contrast",
            light: Color32::from_rgb(245, 245, 245),
            dark: Color32::from_rgb(52, 56, 68),
            last_move_light: Color32::from_rgb(255, 240, 90),
            last_move_dark: Color32::from_rgb(200, 180, 30),
            coord_on_light: Color32::from_rgb(30, 30, 35),
            coord_on_dark: Color32::from_rgb(245, 245, 245),
        },
        ColorblindMode::Deuteranopia | ColorblindMode::Protanopia => BoardTheme {
            name: "Deuteranopia",
            light: Color32::from_rgb(236, 238, 242),
            dark: Color32::from_rgb(108, 134, 170),
            last_move_light: Color32::from_rgb(250, 224, 135),
            last_move_dark: Color32::from_rgb(205, 165, 65),
            coord_on_light: Color32::from_rgb(80, 105, 140),
            coord_on_dark: Color32::from_rgb(236, 238, 242),
        },
        ColorblindMode::Tritanopia => BoardTheme {
            name: "Tritanopia",
            light: Color32::from_rgb(240, 236, 238),
            dark: Color32::from_rgb(112, 138, 142),
            last_move_light: Color32::from_rgb(248, 196, 206),
            last_move_dark: Color32::from_rgb(198, 118, 132),
            coord_on_light: Color32::from_rgb(84, 110, 114),
            coord_on_dark: Color32::from_rgb(240, 236, 238),
        },
    }
}

/// Converts SAN notation into clear spoken text for TTS engines.
pub fn san_to_spoken(san: &str, lang: Lang) -> String {
    let clean = san.trim();
    if clean.is_empty() {
        return String::new();
    }
    let _is_ar = lang.is_ar();
    if clean.starts_with("O-O-O") || clean.starts_with("0-0-0") {
        let mut s = "castles queenside".to_string();
        if clean.ends_with('#') {
            s.push_str(", checkmate");
        } else if clean.ends_with('+') {
            s.push_str(", check");
        }
        return s;
    }
    if clean.starts_with("O-O") || clean.starts_with("0-0") {
        let mut s = "castles kingside".to_string();
        if clean.ends_with('#') {
            s.push_str(", checkmate");
        } else if clean.ends_with('+') {
            s.push_str(", check");
        }
        return s;
    }

    let check = if clean.ends_with('#') {
        ", checkmate"
    } else if clean.ends_with('+') {
        ", check"
    } else {
        ""
    };
    let core = clean.trim_end_matches(['+', '#', '!', '?']);
    let (body, promo) = if let Some((b, p)) = core.split_once('=') {
        (b, p.chars().next())
    } else {
        (core, None)
    };
    let is_capture = body.contains('x');
    let piece_name = |c: char| match c {
        'K' => "King",
        'Q' => "Queen",
        'R' => "Rook",
        'B' => "Bishop",
        'N' => "Knight",
        _ => "Pawn",
    };
    let mut chars = body.chars();
    let first = chars.next().unwrap_or(' ');
    let (piece, rest) = if matches!(first, 'K' | 'Q' | 'R' | 'B' | 'N') {
        (piece_name(first), chars.as_str())
    } else {
        ("Pawn", body)
    };
    let dest: String = {
        let mut rev: Vec<char> = rest.chars().rev().take(2).collect();
        rev.reverse();
        rev.into_iter().collect()
    };
    let mut out = if is_capture {
        format!("{piece} takes {dest}")
    } else {
        format!("{piece} to {dest}")
    };
    if let Some(pr) = promo {
        out.push_str(&format!(", promotes to {}", piece_name(pr)));
    }
    out.push_str(check);
    out
}

struct SpeakCmd {
    text: String,
    rate: i32,
}

pub struct VoiceAnnouncer {
    tx: Option<Sender<SpeakCmd>>,
}

impl Default for VoiceAnnouncer {
    fn default() -> Self {
        Self::new()
    }
}

impl VoiceAnnouncer {
    pub fn new() -> Self {
        let (tx, rx) = mpsc::channel::<SpeakCmd>();
        std::thread::Builder::new()
            .name("tts-thread".into())
            .spawn(move || tts_loop(rx))
            .ok();
        VoiceAnnouncer { tx: Some(tx) }
    }

    pub fn speak(&self, text: impl Into<String>, rate: i32) {
        let raw = text.into();
        let clean: String = raw
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || matches!(c, ' ' | ',' | '.' | '-'))
            .collect();
        if clean.trim().is_empty() {
            return;
        }
        if let Some(tx) = &self.tx {
            let _ = tx.send(SpeakCmd {
                text: clean,
                rate: rate.clamp(-4, 4),
            });
        }
    }
}

#[cfg(windows)]
fn tts_loop(rx: mpsc::Receiver<SpeakCmd>) {
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    while let Ok(first) = rx.recv() {
        let mut latest = first;
        while let Ok(next) = rx.try_recv() {
            latest = next;
        }
        let escaped = latest.text.replace('\'', " ");
        let script = format!(
            "Add-Type -AssemblyName System.Speech; $s = New-Object System.Speech.Synthesis.SpeechSynthesizer; $s.Rate = {}; $s.Speak('{}'); $s.Dispose()",
            latest.rate, escaped
        );
        let _ = Command::new("powershell.exe")
            .args(["-NoProfile", "-NonInteractive", "-Command", &script])
            .creation_flags(CREATE_NO_WINDOW)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
}

#[cfg(not(windows))]
fn tts_loop(rx: mpsc::Receiver<SpeakCmd>) {
    while rx.recv().is_ok() {}
}
