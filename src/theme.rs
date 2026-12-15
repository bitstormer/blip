use ratatui::style::Color;

#[derive(Debug, Clone, Copy)]
pub struct ThemePalette {
    pub name: &'static str,
    pub accent: u8,
    pub down: u8,
    pub up: u8,
    pub warn: u8,
    pub muted: u8,
    pub select_fg: u8,
    pub select_bg: u8,
    pub white: u8,
}

pub const THEME_ORDER: [&str; 8] = [
    "default",
    "catppuccin",
    "dracula",
    "tokyo-night",
    "nord",
    "gruvbox",
    "solarized-dark",
    "solarized-light",
];

pub const THEMES: [ThemePalette; 8] = [
    ThemePalette {
        name: "default",
        accent: 39,
        down: 42,
        up: 141,
        warn: 214,
        muted: 244,
        select_fg: 255,
        select_bg: 237,
        white: 255,
    },
    ThemePalette {
        name: "catppuccin",
        accent: 117,
        down: 114,
        up: 183,
        warn: 216,
        muted: 245,
        select_fg: 255,
        select_bg: 238,
        white: 255,
    },
    ThemePalette {
        name: "dracula",
        accent: 117,
        down: 84,
        up: 141,
        warn: 215,
        muted: 103,
        select_fg: 255,
        select_bg: 238,
        white: 255,
    },
    ThemePalette {
        name: "tokyo-night",
        accent: 111,
        down: 114,
        up: 176,
        warn: 215,
        muted: 244,
        select_fg: 255,
        select_bg: 237,
        white: 254,
    },
    ThemePalette {
        name: "nord",
        accent: 110,
        down: 108,
        up: 139,
        warn: 222,
        muted: 244,
        select_fg: 255,
        select_bg: 238,
        white: 255,
    },
    ThemePalette {
        name: "gruvbox",
        accent: 108,
        down: 142,
        up: 175,
        warn: 214,
        muted: 245,
        select_fg: 230,
        select_bg: 239,
        white: 223,
    },
    ThemePalette {
        name: "solarized-dark",
        accent: 33,
        down: 64,
        up: 61,
        warn: 136,
        muted: 242,
        select_fg: 254,
        select_bg: 236,
        white: 247,
    },
    ThemePalette {
        name: "solarized-light",
        accent: 33,
        down: 64,
        up: 61,
        warn: 166,
        muted: 245,
        select_fg: 235,
        select_bg: 254,
        white: 238,
    },
];

pub fn normalize_theme_name(name: &str) -> &'static str {
    let norm = name.trim().to_lowercase();
    for t in &THEME_ORDER {
        if *t == norm {
            return t;
        }
    }
    "default"
}

pub fn get_theme(name: &str) -> ThemePalette {
    let norm = normalize_theme_name(name);
    THEMES
        .iter()
        .copied()
        .find(|t| t.name == norm)
        .unwrap_or(THEMES[0])
}

pub fn next_theme(current: &str) -> &'static str {
    let norm = normalize_theme_name(current);
    let idx = THEME_ORDER.iter().position(|&t| t == norm).unwrap_or(0);
    THEME_ORDER[(idx + 1) % THEME_ORDER.len()]
}

#[derive(Debug, Clone, Copy)]
pub struct TuiColors {
    pub accent: Color,
    pub down: Color,
    pub up: Color,
    pub warn: Color,
    pub muted: Color,
    pub select_fg: Color,
    pub select_bg: Color,
    pub white: Color,
}

impl TuiColors {
    pub fn from_theme(theme: &str, no_color: bool) -> Self {
        if no_color {
            return Self {
                accent: Color::Reset,
                down: Color::Reset,
                up: Color::Reset,
                warn: Color::Reset,
                muted: Color::Reset,
                select_fg: Color::Black,
                select_bg: Color::White,
                white: Color::Reset,
            };
        }
        let p = get_theme(theme);
        Self {
            accent: Color::Indexed(p.accent),
            down: Color::Indexed(p.down),
            up: Color::Indexed(p.up),
            warn: Color::Indexed(p.warn),
            muted: Color::Indexed(p.muted),
            select_fg: Color::Indexed(p.select_fg),
            select_bg: Color::Indexed(p.select_bg),
            white: Color::Indexed(p.white),
        }
    }
}
