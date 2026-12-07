//! Board color themes and classification colors.

use eframe::egui::Color32;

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

pub const ACCENT: Color32 = rgb(129, 182, 76);
pub const PANEL_BG: Color32 = rgb(38, 36, 33);
pub const PANEL_BG_DARK: Color32 = rgb(30, 29, 27);
pub const TEXT_DIM: Color32 = rgb(160, 160, 155);
