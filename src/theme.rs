//! Board color themes and classification colors.

use eframe::egui::{Color32, CornerRadius, Frame, Margin, Stroke};

#[derive(Debug, Clone, Copy)]
pub struct BoardTheme {
    pub name: &'static str,
    pub light: Color32,
    pub dark: Color32,
    pub last_move_light: Color32,
    pub last_move_dark: Color32,
    pub coord_on_light: Color32,
    pub coord_on_dark: Color32,
}

const fn rgb(r: u8, g: u8, b: u8) -> Color32 {
    Color32::from_rgb(r, g, b)
}

pub const THEMES: &[BoardTheme] = &[
    BoardTheme {
        name: "Green",
        light: rgb(235, 236, 208),
        dark: rgb(115, 149, 82),
        last_move_light: rgb(245, 246, 130),
        last_move_dark: rgb(185, 202, 67),
        coord_on_light: rgb(115, 149, 82),
        coord_on_dark: rgb(235, 236, 208),
    },
    BoardTheme {
        name: "Brown",
        light: rgb(240, 217, 181),
        dark: rgb(181, 136, 99),
        last_move_light: rgb(205, 210, 106),
        last_move_dark: rgb(170, 162, 58),
        coord_on_light: rgb(181, 136, 99),
        coord_on_dark: rgb(240, 217, 181),
    },
    BoardTheme {
        name: "Blue",
        light: rgb(222, 227, 230),
        dark: rgb(140, 162, 173),
        last_move_light: rgb(195, 216, 135),
        last_move_dark: rgb(146, 177, 104),
        coord_on_light: rgb(120, 140, 152),
        coord_on_dark: rgb(222, 227, 230),
    },
    BoardTheme {
        name: "Ice",
        light: rgb(232, 237, 249),
        dark: rgb(124, 150, 198),
        last_move_light: rgb(182, 213, 241),
        last_move_dark: rgb(96, 140, 210),
        coord_on_light: rgb(124, 150, 198),
        coord_on_dark: rgb(232, 237, 249),
    },
    BoardTheme {
        name: "Purple",
        light: rgb(239, 236, 247),
        dark: rgb(136, 119, 183),
        last_move_light: rgb(222, 200, 120),
        last_move_dark: rgb(170, 140, 90),
        coord_on_light: rgb(136, 119, 183),
        coord_on_dark: rgb(239, 236, 247),
    },
    BoardTheme {
        name: "Walnut",
        light: rgb(231, 205, 160),
        dark: rgb(139, 94, 60),
        last_move_light: rgb(220, 196, 96),
        last_move_dark: rgb(168, 130, 46),
        coord_on_light: rgb(139, 94, 60),
        coord_on_dark: rgb(231, 205, 160),
    },
    BoardTheme {
        name: "Night",
        light: rgb(150, 156, 170),
        dark: rgb(70, 78, 96),
        last_move_light: rgb(170, 175, 110),
        last_move_dark: rgb(110, 120, 70),
        coord_on_light: rgb(70, 78, 96),
        coord_on_dark: rgb(150, 156, 170),
    },
];

pub fn theme_by_name(name: &str) -> BoardTheme {
    THEMES
        .iter()
        .copied()
        .find(|t| t.name == name)
        .unwrap_or(THEMES[0])
}

pub fn theme_by_name_with_plugins(
    name: &str,
    customs: &[crate::plugins::CustomBoardTheme],
) -> BoardTheme {
    if let Some(t) = THEMES.iter().copied().find(|t| t.name == name) {
        return t;
    }
    if let Some(c) = customs.iter().find(|c| c.name == name) {
        let name_static: &'static str = "Custom";
        return BoardTheme {
            name: name_static,
            light: rgb(c.light[0], c.light[1], c.light[2]),
            dark: rgb(c.dark[0], c.dark[1], c.dark[2]),
            last_move_light: rgb(c.last_move_light[0], c.last_move_light[1], c.last_move_light[2]),
            last_move_dark: rgb(c.last_move_dark[0], c.last_move_dark[1], c.last_move_dark[2]),
            coord_on_light: rgb(c.coord_on_light[0], c.coord_on_light[1], c.coord_on_light[2]),
            coord_on_dark: rgb(c.coord_on_dark[0], c.coord_on_dark[1], c.coord_on_dark[2]),
        };
    }
    THEMES[0]
}

// ---------------------------------------------------------------------------
// Centralized Desktop Design System (8pt Grid + Semantic Tokens)
// ---------------------------------------------------------------------------

// Color tokens (WCAG-friendly dark palette)
pub const ACCENT: Color32 = rgb(129, 182, 76);
pub const COLOR_INFO: Color32 = rgb(66, 128, 198);
pub const COLOR_TEAL: Color32 = rgb(70, 145, 165);
pub const COLOR_WARN: Color32 = rgb(235, 185, 72);
pub const COLOR_DANGER: Color32 = rgb(208, 68, 62);

pub const SURFACE_BG: Color32 = rgb(24, 23, 21);
pub const SIDEBAR_BG: Color32 = rgb(19, 18, 16);
pub const PANEL_BG: Color32 = rgb(36, 34, 31);
pub const PANEL_BG_DARK: Color32 = rgb(28, 27, 25);

pub const BORDER_SUBTLE: Color32 = rgb(48, 46, 42);
pub const BORDER_STRONG: Color32 = rgb(74, 72, 66);

pub const TEXT_PRIMARY: Color32 = rgb(236, 236, 232);
pub const TEXT_DIM: Color32 = rgb(164, 164, 158);
pub const CARD_HOVER: Color32 = rgb(44, 42, 38);
pub const STARRED_BG: Color32 = rgb(44, 42, 36);
pub const DISABLED_BG: Color32 = rgb(34, 33, 30);
pub const DISABLED_FG: Color32 = rgb(118, 118, 112);
pub const BACKDROP_DIM: Color32 = Color32::from_rgba_premultiplied(6, 6, 5, 145);

// 8pt/4pt spacing scale
pub const SPACE_XS: f32 = 4.0;
pub const SPACE_SM: f32 = 8.0;
pub const SPACE_MD: f32 = 12.0;
pub const SPACE_LG: f32 = 16.0;
pub const SPACE_XL: f32 = 24.0;
pub const SPACE_2XL: f32 = 32.0;

// Corner radii (4px grid)
pub const RADIUS_SM: u8 = 4;
pub const RADIUS_MD: u8 = 8;
pub const RADIUS_LG: u8 = 12;

// Control heights (4px/8px grid)
pub const BTN_SM: f32 = 28.0;
pub const BTN_MD: f32 = 32.0;
pub const BTN_LG: f32 = 48.0;

// Typography scale
pub const FONT_TITLE: f32 = 22.0;
pub const FONT_SECTION: f32 = 15.0;
pub const FONT_BODY: f32 = 13.5;
pub const FONT_SMALL: f32 = 12.0;

/// Standard page container matching the 16px outer margin grid.
pub fn page_frame() -> Frame {
    Frame::new()
        .fill(SURFACE_BG)
        .inner_margin(Margin::same(SPACE_LG as i8))
}

/// Standard elevated card container matching the 8pt design system.
pub fn card_frame() -> Frame {
    Frame::new()
        .fill(PANEL_BG)
        .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
        .corner_radius(CornerRadius::same(RADIUS_MD))
        .inner_margin(Margin::same(SPACE_LG as i8))
}

/// Recessed sub-card container for nested groups or rows.
pub fn sub_card_frame() -> Frame {
    Frame::new()
        .fill(PANEL_BG_DARK)
        .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
        .corner_radius(CornerRadius::same(RADIUS_MD))
        .inner_margin(Margin::symmetric(SPACE_MD as i8, SPACE_SM as i8))
}

/// Paints a translucent backdrop behind open modal windows.
pub fn draw_backdrop_dim(_ctx: &eframe::egui::Context) {
    // Intentionally kept behind modals; layer_painter(Order::Middle) overlaps egui::Window in egui 0.31.
}

/// Draws a subtle loading skeleton bar for async network/import states.
pub fn skeleton_bar(ui: &mut eframe::egui::Ui, width: f32, height: f32) {
    let (rect, _) = ui.allocate_exact_size(
        eframe::egui::Vec2::new(width.max(24.0), height.max(6.0)),
        eframe::egui::Sense::hover(),
    );
    ui.painter().rect_filled(
        rect,
        CornerRadius::same(RADIUS_SM),
        rgb(48, 46, 42),
    );
}
