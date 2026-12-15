use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::constants::terminal_supports_unicode;
use crate::theme::{normalize_theme_name, THEME_ORDER};

pub const CONFIG_ENV: &str = "BLIP_CONFIG";
pub const THEME_ENV: &str = "BLIP_THEME";
pub const CONFIG_KEYS: [&str; 7] = [
    "size",
    "privacy",
    "color",
    "unicode",
    "db",
    "update_interval",
    "theme",
];

#[derive(Debug, Clone, Default)]
pub struct ConfigData {
    pub size: Option<u32>,
    pub privacy: Option<bool>,
    pub color: Option<bool>,
    pub unicode: Option<bool>,
    pub db: Option<String>,
    pub update_interval: Option<String>,
    pub theme: Option<String>,
}

#[derive(Debug, Clone)]
pub struct ResolvedSettings {
    pub size: u32,
    pub db: PathBuf,
    pub privacy: bool,
    pub no_color: bool,
    pub unicode: bool,
    pub theme: String,
}

#[derive(Debug, Clone, Default)]
pub struct CliOverrides {
    pub size: Option<u32>,
    pub db: Option<PathBuf>,
    pub privacy: Option<bool>,
    pub no_color: Option<bool>,
    pub unicode: Option<bool>,
    pub theme: Option<String>,
}

pub fn blip_dir() -> PathBuf {
    dirs::home_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join(".blip")
}

pub fn default_db_path() -> PathBuf {
    blip_dir().join("history.db")
}

pub fn config_path() -> PathBuf {
    if let Ok(raw) = std::env::var(CONFIG_ENV) {
        let trimmed = raw.trim();
        if !trimmed.is_empty() {
            return expand_tilde(trimmed);
        }
    }
    blip_dir().join("config.json")
}

pub fn expand_tilde(raw: &str) -> PathBuf {
    if let Some(rest) = raw.strip_prefix("~/") {
        if let Some(home) = dirs::home_dir() {
            return home.join(rest);
        }
    } else if raw == "~" {
        if let Some(home) = dirs::home_dir() {
            return home;
        }
    }
    PathBuf::from(raw)
}

pub fn load_config(path: Option<&Path>) -> (ConfigData, Vec<String>) {
    let target = path.map(|p| p.to_path_buf()).unwrap_or_else(config_path);

    let raw = match std::fs::read_to_string(&target) {
        Ok(s) => s,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return (ConfigData::default(), vec![])
        }
        Err(e) => {
            return (
                ConfigData::default(),
                vec![format!("could not read {}: {e}", target.display())],
            )
        }
    };

    let data: Value = match serde_json::from_str(&raw) {
        Ok(v) => v,
        Err(e) => {
            return (
                ConfigData::default(),
                vec![format!("{} is not valid JSON: {e}", target.display())],
            )
        }
    };

    let Some(obj) = data.as_object() else {
        return (
            ConfigData::default(),
            vec![format!("{} must contain a JSON object", target.display())],
        );
    };

    let mut settings = ConfigData::default();
    let mut issues = Vec::new();

    for (key, value) in obj {
        if !CONFIG_KEYS.contains(&key.as_str()) {
            issues.push(format!("unknown key '{key}'"));
            continue;
        }
        match key.as_str() {
            "size" => {
                if let Some(n) = value.as_u64() {
                    if matches!(n, 25 | 50 | 100) {
                        settings.size = Some(n as u32);
                    } else {
                        issues.push("size must be 25, 50, or 100".to_string());
                    }
                } else {
                    issues.push("size must be 25, 50, or 100".to_string());
                }
            }
            "privacy" => match value.as_bool() {
                Some(b) => settings.privacy = Some(b),
                None => issues.push("privacy must be true or false".to_string()),
            },
            "color" => match value.as_bool() {
                Some(b) => settings.color = Some(b),
                None => issues.push("color must be true or false".to_string()),
            },
            "unicode" => match value.as_bool() {
                Some(b) => settings.unicode = Some(b),
                None => issues.push("unicode must be true or false".to_string()),
            },
            "db" => match value.as_str() {
                Some(s) if !s.trim().is_empty() => settings.db = Some(s.trim().to_string()),
                _ => issues.push("db must be a non-empty path string".to_string()),
            },
            "update_interval" => {
                if let Some(n) = value.as_i64() {
                    if n >= 0 {
                        settings.update_interval = Some(n.to_string());
                    } else {
                        issues
                            .push("update_interval must be seconds or 30s/15m/24h/7d".to_string());
                    }
                } else if let Some(s) = value.as_str() {
                    let norm = s.trim().to_lowercase();
                    if is_valid_interval_str(&norm) {
                        settings.update_interval = Some(norm);
                    } else {
                        issues
                            .push("update_interval must be seconds or 30s/15m/24h/7d".to_string());
                    }
                } else {
                    issues.push("update_interval must be seconds or 30s/15m/24h/7d".to_string());
                }
            }
            "theme" => match value.as_str() {
                Some(s) if THEME_ORDER.contains(&s.trim().to_lowercase().as_str()) => {
                    settings.theme = Some(s.trim().to_lowercase());
                }
                _ => issues.push(format!("theme must be one of {}", THEME_ORDER.join(", "))),
            },
            _ => {}
        }
    }

    (settings, issues)
}

fn is_valid_interval_str(s: &str) -> bool {
    if s.is_empty() {
        return false;
    }
    let bytes = s.as_bytes();
    let last = *bytes.last().unwrap();
    let digits = if matches!(last, b's' | b'm' | b'h' | b'd') {
        s[..s.len() - 1].trim()
    } else {
        s
    };
    !digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit())
}

pub fn resolve_settings(cli: &CliOverrides, config: &ConfigData) -> ResolvedSettings {
    let use_unicode = if let Some(u) = cli.unicode {
        u
    } else if env_truthy("BLIP_NO_UNICODE") {
        false
    } else if let Some(u) = config.unicode {
        u
    } else {
        terminal_supports_unicode()
    };

    let env_theme = std::env::var(THEME_ENV)
        .unwrap_or_default()
        .trim()
        .to_lowercase();
    let theme = if let Some(ref t) = cli.theme {
        normalize_theme_name(t).to_string()
    } else if THEME_ORDER.contains(&env_theme.as_str()) {
        env_theme
    } else if let Some(ref t) = config.theme {
        normalize_theme_name(t).to_string()
    } else {
        "default".to_string()
    };

    let size = cli.size.or(config.size).unwrap_or(25);
    let db = cli
        .db
        .clone()
        .or_else(|| config.db.as_deref().map(expand_tilde))
        .unwrap_or_else(default_db_path);
    let privacy = cli.privacy.or(config.privacy).unwrap_or(false);
    let no_color = cli
        .no_color
        .unwrap_or_else(|| !config.color.unwrap_or(true));

    ResolvedSettings {
        size,
        db,
        privacy,
        no_color,
        unicode: use_unicode,
        theme,
    }
}

pub fn env_truthy(key: &str) -> bool {
    matches!(
        std::env::var(key)
            .unwrap_or_default()
            .trim()
            .to_lowercase()
            .as_str(),
        "1" | "true" | "yes" | "on"
    )
}
