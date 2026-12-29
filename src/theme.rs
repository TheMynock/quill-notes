//! Color schemes for the whole window: bars, tabs, the editor, menus, and dialogs.

use std::sync::atomic::{AtomicU8, Ordering};

use eframe::egui::Color32;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThemeId {
    #[default]
    WindowsLight,
    WindowsDark,
    WindowsClassic,
    Midnight,
    HighContrast,
    GruvboxLight,
    GruvboxDark,
    Dracula,
}

impl ThemeId {
    pub const ALL: [ThemeId; 8] = [
        ThemeId::WindowsLight,
        ThemeId::WindowsDark,
        ThemeId::WindowsClassic,
        ThemeId::Midnight,
        ThemeId::HighContrast,
        ThemeId::GruvboxLight,
        ThemeId::GruvboxDark,
        ThemeId::Dracula,
    ];

    pub fn label(self) -> &'static str {
        match self {
            ThemeId::WindowsLight => "Windows Light",
            ThemeId::WindowsDark => "Windows Dark",
            ThemeId::WindowsClassic => "Windows Classic",
            ThemeId::Midnight => "Midnight",
            ThemeId::HighContrast => "High Contrast",
            ThemeId::GruvboxLight => "Gruvbox Light",
            ThemeId::GruvboxDark => "Gruvbox Dark",
            ThemeId::Dracula => "Dracula",
        }
    }
}

pub struct Theme {
    pub dark: bool,
    /// Menu bar, status bar, window background.
    pub chrome: Color32,
    pub menu: Color32,
    pub tab: Color32,
    pub tab_hover: Color32,
    /// Fill of the active tab.
    pub tab_active: Color32,
    pub tab_text: Color32,
    pub border: Color32,
    pub text: Color32,
    pub muted: Color32,
    pub accent: Color32,
    pub accent_dark: Color32,
    /// Fill behind selected items in the Font dialog.
    pub accent_soft: Color32,
    pub on_accent: Color32,
    pub danger: Color32,
    pub warning: Color32,
    pub editor_bg: Color32,
    pub editor_text: Color32,
    pub selection: Color32,
    pub selection_text: Color32,
    /// Dialogs, tooltips, and text field backgrounds.
    pub window: Color32,
    pub faint: Color32,
    pub inactive: Color32,
    pub inactive_weak: Color32,
    pub inactive_stroke: Color32,
    pub hovered: Color32,
    pub hovered_weak: Color32,
    pub hovered_stroke: Color32,
    pub active_bg: Color32,
    pub active_weak: Color32,
    pub link: Color32,
}

const fn rgb(r: u8, g: u8, b: u8) -> Color32 {
    Color32::from_rgb(r, g, b)
}

const WINDOWS_LIGHT: Theme = Theme {
    dark: false,
    chrome: rgb(243, 243, 243),
    menu: rgb(248, 248, 248),
    tab: rgb(234, 235, 237),
    tab_hover: rgb(244, 245, 247),
    tab_active: rgb(255, 255, 255),
    tab_text: rgb(66, 70, 76),
    border: rgb(214, 216, 219),
    text: rgb(27, 27, 27),
    muted: rgb(88, 92, 98),
    accent: rgb(45, 190, 132),
    accent_dark: rgb(28, 143, 97),
    accent_soft: rgb(224, 242, 234),
    on_accent: rgb(255, 255, 255),
    danger: rgb(179, 38, 30),
    warning: rgb(150, 93, 0),
    editor_bg: rgb(255, 255, 255),
    editor_text: rgb(20, 20, 20),
    selection: rgb(0, 120, 215),
    selection_text: rgb(255, 255, 255),
    window: rgb(255, 255, 255),
    faint: rgb(245, 245, 245),
    inactive: rgb(251, 251, 251),
    inactive_weak: rgb(238, 239, 241),
    inactive_stroke: rgb(198, 201, 205),
    hovered: rgb(244, 246, 247),
    hovered_weak: rgb(230, 233, 236),
    hovered_stroke: rgb(160, 166, 172),
    active_bg: rgb(228, 232, 235),
    active_weak: rgb(222, 226, 230),
    link: rgb(15, 108, 189),
};

const WINDOWS_DARK: Theme = Theme {
    dark: true,
    chrome: rgb(32, 32, 32),
    menu: rgb(38, 38, 38),
    tab: rgb(25, 25, 25),
    tab_hover: rgb(50, 50, 50),
    tab_active: rgb(24, 24, 24),
    tab_text: rgb(196, 196, 196),
    border: rgb(62, 62, 62),
    text: rgb(235, 235, 235),
    muted: rgb(160, 160, 160),
    accent: rgb(96, 205, 255),
    accent_dark: rgb(0, 120, 212),
    accent_soft: rgb(30, 58, 86),
    on_accent: rgb(255, 255, 255),
    danger: rgb(255, 120, 110),
    warning: rgb(240, 180, 90),
    editor_bg: rgb(24, 24, 24),
    editor_text: rgb(232, 232, 232),
    selection: rgb(0, 120, 215),
    selection_text: rgb(255, 255, 255),
    window: rgb(40, 40, 40),
    faint: rgb(44, 44, 44),
    inactive: rgb(52, 52, 52),
    inactive_weak: rgb(46, 46, 46),
    inactive_stroke: rgb(72, 72, 72),
    hovered: rgb(64, 64, 64),
    hovered_weak: rgb(58, 58, 58),
    hovered_stroke: rgb(100, 100, 100),
    active_bg: rgb(70, 70, 70),
    active_weak: rgb(62, 62, 62),
    link: rgb(96, 180, 255),
};

const WINDOWS_CLASSIC: Theme = Theme {
    dark: false,
    chrome: rgb(192, 192, 192),
    menu: rgb(192, 192, 192),
    tab: rgb(192, 192, 192),
    tab_hover: rgb(213, 213, 213),
    tab_active: rgb(255, 255, 255),
    tab_text: rgb(0, 0, 0),
    border: rgb(128, 128, 128),
    text: rgb(0, 0, 0),
    muted: rgb(64, 64, 64),
    accent: rgb(0, 0, 128),
    accent_dark: rgb(0, 0, 128),
    accent_soft: rgb(176, 196, 222),
    on_accent: rgb(255, 255, 255),
    danger: rgb(160, 0, 0),
    warning: rgb(128, 64, 0),
    editor_bg: rgb(255, 255, 255),
    editor_text: rgb(0, 0, 0),
    selection: rgb(0, 0, 128),
    selection_text: rgb(255, 255, 255),
    window: rgb(192, 192, 192),
    faint: rgb(208, 208, 208),
    inactive: rgb(192, 192, 192),
    inactive_weak: rgb(192, 192, 192),
    inactive_stroke: rgb(128, 128, 128),
    hovered: rgb(210, 210, 210),
    hovered_weak: rgb(210, 210, 210),
    hovered_stroke: rgb(0, 0, 0),
    active_bg: rgb(180, 180, 180),
    active_weak: rgb(180, 180, 180),
    link: rgb(0, 0, 238),
};

const MIDNIGHT: Theme = Theme {
    dark: true,
    chrome: rgb(16, 24, 48),
    menu: rgb(20, 30, 58),
    tab: rgb(11, 17, 36),
    tab_hover: rgb(32, 46, 86),
    tab_active: rgb(10, 16, 32),
    tab_text: rgb(190, 200, 225),
    border: rgb(42, 58, 100),
    text: rgb(232, 236, 245),
    muted: rgb(150, 165, 200),
    accent: rgb(90, 160, 255),
    accent_dark: rgb(40, 100, 210),
    accent_soft: rgb(30, 52, 100),
    on_accent: rgb(255, 255, 255),
    danger: rgb(255, 120, 120),
    warning: rgb(240, 190, 100),
    editor_bg: rgb(10, 16, 32),
    editor_text: rgb(236, 240, 248),
    selection: rgb(40, 100, 210),
    selection_text: rgb(255, 255, 255),
    window: rgb(22, 32, 62),
    faint: rgb(26, 38, 72),
    inactive: rgb(32, 46, 86),
    inactive_weak: rgb(28, 40, 76),
    inactive_stroke: rgb(56, 76, 128),
    hovered: rgb(44, 62, 112),
    hovered_weak: rgb(38, 54, 98),
    hovered_stroke: rgb(86, 120, 190),
    active_bg: rgb(54, 76, 136),
    active_weak: rgb(44, 62, 112),
    link: rgb(120, 190, 255),
};

const HIGH_CONTRAST: Theme = Theme {
    dark: true,
    chrome: rgb(0, 0, 0),
    menu: rgb(0, 0, 0),
    tab: rgb(0, 0, 0),
    tab_hover: rgb(40, 40, 40),
    tab_active: rgb(0, 0, 0),
    tab_text: rgb(255, 255, 255),
    border: rgb(255, 255, 255),
    text: rgb(255, 255, 255),
    muted: rgb(210, 210, 210),
    accent: rgb(255, 255, 255),
    accent_dark: rgb(255, 255, 255),
    accent_soft: rgb(0, 0, 0),
    on_accent: rgb(0, 0, 0),
    danger: rgb(255, 130, 130),
    warning: rgb(255, 220, 100),
    editor_bg: rgb(0, 0, 0),
    editor_text: rgb(255, 255, 255),
    selection: rgb(255, 255, 255),
    selection_text: rgb(0, 0, 0),
    window: rgb(0, 0, 0),
    faint: rgb(16, 16, 16),
    inactive: rgb(0, 0, 0),
    inactive_weak: rgb(20, 20, 20),
    inactive_stroke: rgb(255, 255, 255),
    hovered: rgb(40, 40, 40),
    hovered_weak: rgb(40, 40, 40),
    hovered_stroke: rgb(255, 255, 255),
    active_bg: rgb(60, 60, 60),
    active_weak: rgb(60, 60, 60),
    link: rgb(120, 200, 255),
};

const GRUVBOX_LIGHT: Theme = Theme {
    dark: false,
    chrome: rgb(251, 241, 199),
    menu: rgb(251, 241, 199),
    tab: rgb(235, 219, 178),
    tab_hover: rgb(242, 229, 188),
    tab_active: rgb(251, 241, 199),
    tab_text: rgb(80, 73, 69),
    border: rgb(213, 196, 161),
    text: rgb(60, 56, 54),
    muted: rgb(124, 111, 100),
    accent: rgb(152, 151, 26),
    accent_dark: rgb(121, 116, 14),
    accent_soft: rgb(235, 219, 178),
    on_accent: rgb(251, 241, 199),
    danger: rgb(157, 0, 6),
    warning: rgb(181, 118, 20),
    editor_bg: rgb(251, 241, 199),
    editor_text: rgb(60, 56, 54),
    selection: rgb(7, 102, 120),
    selection_text: rgb(251, 241, 199),
    window: rgb(251, 241, 199),
    faint: rgb(242, 229, 188),
    inactive: rgb(241, 229, 190),
    inactive_weak: rgb(235, 219, 178),
    inactive_stroke: rgb(200, 184, 150),
    hovered: rgb(235, 219, 178),
    hovered_weak: rgb(226, 209, 170),
    hovered_stroke: rgb(160, 145, 120),
    active_bg: rgb(224, 206, 166),
    active_weak: rgb(218, 200, 160),
    link: rgb(7, 102, 120),
};

const GRUVBOX_DARK: Theme = Theme {
    dark: true,
    chrome: rgb(40, 40, 40),
    menu: rgb(40, 40, 40),
    tab: rgb(29, 32, 33),
    tab_hover: rgb(60, 56, 54),
    tab_active: rgb(40, 40, 40),
    tab_text: rgb(213, 196, 161),
    border: rgb(80, 73, 69),
    text: rgb(235, 219, 178),
    muted: rgb(168, 153, 132),
    accent: rgb(184, 187, 38),
    accent_dark: rgb(184, 187, 38),
    accent_soft: rgb(80, 73, 69),
    on_accent: rgb(40, 40, 40),
    danger: rgb(251, 73, 52),
    warning: rgb(250, 189, 47),
    editor_bg: rgb(40, 40, 40),
    editor_text: rgb(235, 219, 178),
    selection: rgb(80, 73, 69),
    selection_text: rgb(251, 241, 199),
    window: rgb(50, 48, 47),
    faint: rgb(50, 48, 47),
    inactive: rgb(60, 56, 54),
    inactive_weak: rgb(50, 48, 47),
    inactive_stroke: rgb(80, 73, 69),
    hovered: rgb(80, 73, 69),
    hovered_weak: rgb(69, 64, 61),
    hovered_stroke: rgb(124, 111, 100),
    active_bg: rgb(92, 84, 79),
    active_weak: rgb(80, 73, 69),
    link: rgb(131, 165, 152),
};

const DRACULA: Theme = Theme {
    dark: true,
    chrome: rgb(36, 38, 50),
    menu: rgb(40, 42, 54),
    tab: rgb(30, 32, 42),
    tab_hover: rgb(68, 71, 90),
    tab_active: rgb(40, 42, 54),
    tab_text: rgb(200, 205, 220),
    border: rgb(68, 71, 90),
    text: rgb(248, 248, 242),
    muted: rgb(160, 168, 200),
    accent: rgb(189, 147, 249),
    accent_dark: rgb(145, 105, 235),
    accent_soft: rgb(68, 71, 90),
    on_accent: rgb(248, 248, 242),
    danger: rgb(255, 85, 85),
    warning: rgb(255, 184, 108),
    editor_bg: rgb(40, 42, 54),
    editor_text: rgb(248, 248, 242),
    selection: rgb(68, 71, 90),
    selection_text: rgb(248, 248, 242),
    window: rgb(48, 50, 64),
    faint: rgb(48, 50, 64),
    inactive: rgb(52, 54, 68),
    inactive_weak: rgb(46, 48, 62),
    inactive_stroke: rgb(80, 84, 106),
    hovered: rgb(68, 71, 90),
    hovered_weak: rgb(62, 65, 84),
    hovered_stroke: rgb(110, 118, 150),
    active_bg: rgb(78, 82, 104),
    active_weak: rgb(68, 71, 90),
    link: rgb(139, 233, 253),
};

fn theme_for(id: ThemeId) -> &'static Theme {
    match id {
        ThemeId::WindowsLight => &WINDOWS_LIGHT,
        ThemeId::WindowsDark => &WINDOWS_DARK,
        ThemeId::WindowsClassic => &WINDOWS_CLASSIC,
        ThemeId::Midnight => &MIDNIGHT,
        ThemeId::HighContrast => &HIGH_CONTRAST,
        ThemeId::GruvboxLight => &GRUVBOX_LIGHT,
        ThemeId::GruvboxDark => &GRUVBOX_DARK,
        ThemeId::Dracula => &DRACULA,
    }
}

static CURRENT: AtomicU8 = AtomicU8::new(0);

pub fn set(id: ThemeId) {
    CURRENT.store(id as u8, Ordering::Relaxed);
}

pub fn current() -> &'static Theme {
    let index = CURRENT.load(Ordering::Relaxed) as usize;
    let id = ThemeId::ALL.get(index).copied().unwrap_or_default();
    theme_for(id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn theme_ids_round_trip_through_json() {
        for id in ThemeId::ALL {
            let json = serde_json::to_string(&id).unwrap();
            let parsed: ThemeId = serde_json::from_str(&json).unwrap();
            assert_eq!(parsed, id);
        }
        assert_eq!(ThemeId::ALL.len(), 8);
    }
}
