use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::config::{blip_dir, env_truthy};
use crate::constants::VERSION;

pub const REPO: &str = "picogeeks/blip";
pub const RELEASES_URL: &str = "https://github.com/picogeeks/blip/releases";
pub const DEFAULT_UPDATE_INTERVAL: u64 = 24 * 60 * 60;
pub const UPDATE_DISABLE_ENV: &str = "BLIP_NO_UPDATE_CHECK";
pub const UPDATE_INTERVAL_ENV: &str = "BLIP_UPDATE_INTERVAL";
pub const UPDATE_FAKE_LATEST_ENV: &str = "BLIP_UPDATE_FAKE_LATEST";
pub const UPDATE_FAKE_CHANNEL_ENV: &str = "BLIP_UPDATE_FAKE_CHANNEL";
pub const RELEASE_NOTES_ENV: &str = "BLIP_RELEASE_NOTES";
pub const SHOW_RELEASE_NOTES: bool = false;

pub fn default_update_cache_path() -> PathBuf {
    blip_dir().join("update.json")
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedVersion {
    pub parts: [u64; 4],
    pub stable: u8,
    pub prerelease: String,
}

impl Ord for ParsedVersion {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.parts
            .cmp(&other.parts)
            .then_with(|| self.stable.cmp(&other.stable))
            .then_with(|| self.prerelease.cmp(&other.prerelease))
    }
}

impl PartialOrd for ParsedVersion {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

pub fn parse_version(tag: &str) -> Option<ParsedVersion> {
    let s = tag.trim();
    if s.is_empty() {
        return None;
    }
    let s = s.strip_prefix('v').unwrap_or(s);
    // Strip build metadata (+...)
    let s = s.split('+').next().unwrap_or(s);
    let (ver_part, pre_part) = match s.split_once('-') {
        Some((v, p)) => (v, Some(p)),
        None => (s, None),
    };
    if let Some(p) = pre_part {
        if p.is_empty()
            || !p
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-')
        {
            return None;
        }
    }
    let raw_parts: Vec<&str> = ver_part.split('.').collect();
    if raw_parts.is_empty()
        || raw_parts
            .iter()
            .any(|p| p.is_empty() || !p.chars().all(|c| c.is_ascii_digit()))
    {
        return None;
    }
    let mut parts = [0u64; 4];
    for (i, p) in raw_parts.iter().take(4).enumerate() {
        parts[i] = p.parse().ok()?;
    }
    let (stable, prerelease) = match pre_part {
        Some(p) => (0u8, p.to_string()),
        None => (1u8, String::new()),
    };
    Some(ParsedVersion {
        parts,
        stable,
        prerelease,
    })
}

pub fn is_newer(latest: &str, current: &str) -> bool {
    match (parse_version(latest), parse_version(current)) {
        (Some(n), Some(c)) => n > c,
        _ => false,
    }
}

pub fn parse_update_interval(raw: Option<&str>) -> u64 {
    let Some(raw) = raw else {
        return DEFAULT_UPDATE_INTERVAL;
    };
    let s = raw.trim().to_lowercase();
    if s.is_empty() {
        return DEFAULT_UPDATE_INTERVAL;
    }
    let (digits, mult) = if let Some(d) = s.strip_suffix('s') {
        (d.trim(), 1u64)
    } else if let Some(d) = s.strip_suffix('m') {
        (d.trim(), 60u64)
    } else if let Some(d) = s.strip_suffix('h') {
        (d.trim(), 3600u64)
    } else if let Some(d) = s.strip_suffix('d') {
        (d.trim(), 86400u64)
    } else {
        (s.as_str(), 1u64)
    };
    if digits.is_empty() || !digits.chars().all(|c| c.is_ascii_digit()) {
        return DEFAULT_UPDATE_INTERVAL;
    }
    let n: u64 = digits.parse().unwrap_or(DEFAULT_UPDATE_INTERVAL);
    n.saturating_mul(mult).min(30 * 86400)
}

pub fn updates_disabled() -> bool {
    env_truthy(UPDATE_DISABLE_ENV)
}

pub fn auto_update_check_enabled() -> bool {
    if updates_disabled() {
        return false;
    }
    detect_install_channel() != "source"
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateCache {
    pub checked_at: u64,
    pub latest: String,
    #[serde(default)]
    pub url: Option<String>,
    #[serde(default)]
    pub prompted: Option<String>,
    #[serde(default)]
    pub dismissed: Option<String>,
    #[serde(default)]
    pub remind: Option<bool>,
}

pub fn read_update_cache(path: &Path) -> Option<UpdateCache> {
    let raw = std::fs::read_to_string(path).ok()?;
    let cache: UpdateCache = serde_json::from_str(&raw).ok()?;
    if cache.latest.is_empty() {
        return None;
    }
    Some(cache)
}

pub fn write_update_cache(cache: &UpdateCache, path: &Path) {
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let tmp = path.with_file_name(format!(
        "{}.tmp",
        path.file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("update.json")
    ));
    if let Ok(json) = serde_json::to_string_pretty(cache) {
        if std::fs::write(&tmp, format!("{json}\n")).is_ok() {
            let _ = std::fs::rename(&tmp, path);
        }
    }
}

pub fn fetch_latest_release(timeout_secs: u64) -> Option<(String, String)> {
    if let Ok(fake) = std::env::var(UPDATE_FAKE_LATEST_ENV) {
        let fake = fake.trim();
        if !fake.is_empty() {
            return Some((fake.to_string(), format!("{RELEASES_URL}/tag/{fake}")));
        }
    }

    let agent = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(timeout_secs))
        .redirects(0)
        .user_agent(&format!("blip/{VERSION}"))
        .build();

    if let Ok(resp) = agent
        .get(&format!("https://github.com/{REPO}/releases/latest"))
        .set("Accept", "text/html")
        .call()
    {
        let status = resp.status();
        if matches!(status, 301 | 302 | 303 | 307 | 308) {
            if let Some(location) = resp.header("Location") {
                if location.contains("/releases/tag/") {
                    if let Some(tag) = location.trim_end_matches('/').rsplit('/').next() {
                        if parse_version(tag).is_some() {
                            return Some((tag.to_string(), format!("{RELEASES_URL}/tag/{tag}")));
                        }
                    }
                }
            }
        }
    }

    if let Ok(resp) = agent
        .get(&format!(
            "https://api.github.com/repos/{REPO}/releases/latest"
        ))
        .set("Accept", "application/vnd.github+json")
        .call()
    {
        if resp.status() == 200 {
            if let Ok(data) = resp.into_json::<Value>() {
                if let Some(tag) = data.get("tag_name").and_then(|v| v.as_str()) {
                    if parse_version(tag).is_some() {
                        let url = data
                            .get("html_url")
                            .and_then(|v| v.as_str())
                            .map(|s| s.to_string())
                            .unwrap_or_else(|| format!("{RELEASES_URL}/tag/{tag}"));
                        return Some((tag.to_string(), url));
                    }
                }
            }
        }
    }

    None
}

#[derive(Debug, Clone, Serialize)]
pub struct UpdateInfo {
    pub installed: String,
    pub latest: Option<String>,
    pub url: Option<String>,
    pub update_available: bool,
    pub checked_at: Option<u64>,
    pub stale: bool,
    pub cached: bool,
    pub prompted: Option<String>,
    pub remind: bool,
    pub error: Option<String>,
}

fn now_epoch() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub fn check_for_update(
    force: bool,
    network: bool,
    cache_path: &Path,
    interval_override: Option<u64>,
) -> UpdateInfo {
    let now = now_epoch();
    if let Ok(fake) = std::env::var(UPDATE_FAKE_LATEST_ENV) {
        let fake = fake.trim();
        if !fake.is_empty() {
            return UpdateInfo {
                installed: VERSION.to_string(),
                latest: Some(fake.to_string()),
                url: Some(format!("{RELEASES_URL}/tag/{fake}")),
                update_available: is_newer(fake, VERSION),
                checked_at: Some(now),
                stale: false,
                cached: false,
                prompted: None,
                remind: false,
                error: None,
            };
        }
    }

    let ttl = interval_override.unwrap_or_else(|| {
        let env_val = std::env::var(UPDATE_INTERVAL_ENV).ok();
        parse_update_interval(env_val.as_deref())
    });

    let mut cached = read_update_cache(cache_path);
    let fresh = cached
        .as_ref()
        .map(|c| now >= c.checked_at && (now - c.checked_at) < ttl)
        .unwrap_or(false);
    let mut fetched = false;

    if network && (force || !fresh) {
        if let Some((tag, url)) = fetch_latest_release(5) {
            let prev_prompted = cached
                .as_ref()
                .and_then(|c| c.prompted.clone().or_else(|| c.dismissed.clone()));
            let prev_remind = cached.as_ref().and_then(|c| c.remind).unwrap_or(false);
            let same_tag = prev_prompted.as_deref() == Some(tag.as_str());
            let new_cache = UpdateCache {
                checked_at: now,
                latest: tag.clone(),
                url: Some(url),
                prompted: if same_tag { prev_prompted } else { None },
                dismissed: None,
                remind: if same_tag && prev_remind {
                    Some(true)
                } else {
                    None
                },
            };
            write_update_cache(&new_cache, cache_path);
            cached = Some(new_cache);
            fetched = true;
        }
    }

    let mut info = UpdateInfo {
        installed: VERSION.to_string(),
        latest: None,
        url: None,
        update_available: false,
        checked_at: None,
        stale: false,
        cached: false,
        prompted: None,
        remind: false,
        error: None,
    };

    if let Some(ref c) = cached {
        info.latest = Some(c.latest.clone());
        info.url = Some(
            c.url
                .clone()
                .unwrap_or_else(|| format!("{RELEASES_URL}/tag/{}", c.latest)),
        );
        info.checked_at = Some(c.checked_at);
        info.update_available = is_newer(&c.latest, VERSION);
        info.cached = !fetched;
        info.stale = !fetched && !fresh;
        info.prompted = c.prompted.clone().or_else(|| c.dismissed.clone());
        info.remind = c.remind.unwrap_or(false);
    }

    if network && !fetched && (force || !fresh) {
        info.error = Some("could not reach github.com".to_string());
    }
    info
}

pub fn channel_label(channel: &str) -> &'static str {
    match channel {
        "standalone" => "standalone binary",
        "homebrew" => "Homebrew",
        "pipx" => "pipx",
        "aur" => "Arch (AUR)",
        "pip" => "pip / PyPI",
        "cargo" => "Cargo",
        "source" => "source checkout",
        _ => "standalone binary",
    }
}

pub fn detect_install_channel() -> String {
    if let Ok(fake) = std::env::var(UPDATE_FAKE_CHANNEL_ENV) {
        let norm = fake.trim().to_lowercase();
        if matches!(
            norm.as_str(),
            "standalone" | "homebrew" | "pipx" | "aur" | "pip" | "cargo" | "source"
        ) {
            return norm;
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        let text = exe.to_string_lossy();
        if text.contains("/Cellar/") || text.contains("/homebrew/") || text.contains("/linuxbrew/")
        {
            return "homebrew".to_string();
        }
        if text.contains("/pipx/venvs/") {
            return "pipx".to_string();
        }
        if text == "/usr/bin/blip" && Path::new("/var/lib/pacman").is_dir() {
            return "aur".to_string();
        }
        if text.contains("/.cargo/bin/") {
            return "cargo".to_string();
        }
        if text.contains("/target/debug/") || text.contains("/target/release/") {
            return "source".to_string();
        }
    }
    "standalone".to_string()
}

pub fn upgrade_command(channel: &str) -> String {
    match channel {
        "standalone" => format!("curl -fsSL {RELEASES_URL}/latest/download/install.sh | bash"),
        "homebrew" => "brew upgrade blip-speedtest".to_string(),
        "pipx" => "pipx upgrade blip-speedtest".to_string(),
        "aur" => "yay -Syu blip-speedtest".to_string(),
        "pip" => "python3 -m pip install --user --upgrade blip-speedtest".to_string(),
        "cargo" => "cargo install blip --force".to_string(),
        "source" => "git pull && cargo build --release".to_string(),
        _ => format!("See {RELEASES_URL}/latest"),
    }
}

pub fn update_badge_text(info: Option<&UpdateInfo>) -> String {
    if let Some(i) = info {
        if i.update_available {
            if let Some(ref latest) = i.latest {
                return format!("↑ {latest} available · [U] upgrade");
            }
        }
    }
    String::new()
}

pub fn should_auto_prompt_update(
    info: Option<&UpdateInfo>,
    prompted: bool,
    testing: bool,
    modal_open: bool,
    max_y: u16,
    max_x: u16,
) -> bool {
    if prompted || testing || modal_open {
        return false;
    }
    let Some(i) = info else {
        return false;
    };
    if !i.update_available {
        return false;
    }
    let Some(ref latest) = i.latest else {
        return false;
    };
    if i.prompted.as_deref() == Some(latest.as_str()) && !i.remind {
        return false;
    }
    if max_y < 16 || (max_x as i32 - 6).min(76) < 48 {
        return false;
    }
    true
}

pub fn release_notes_enabled() -> bool {
    SHOW_RELEASE_NOTES || env_truthy(RELEASE_NOTES_ENV)
}

pub fn copy_to_clipboard(text: &str) -> bool {
    let cmds: &[(&str, &[&str])] = &[
        ("pbcopy", &[]),
        ("wl-copy", &[]),
        ("xclip", &["-selection", "clipboard"]),
        ("xsel", &["--clipboard", "--input"]),
    ];
    for (bin, args) in cmds {
        if let Ok(mut child) = Command::new(bin)
            .args(*args)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        {
            if let Some(mut stdin) = child.stdin.take() {
                let _ = stdin.write_all(text.as_bytes());
            }
            if let Ok(status) = child.wait() {
                if status.success() {
                    return true;
                }
            }
        }
    }
    false
}

pub fn open_url(url: &str) -> bool {
    let opener = if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    Command::new(opener)
        .arg(url)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .is_ok()
}

pub fn remember_update_prompt(version: &str, remind: bool, cache_path: &Path) {
    if version.is_empty() {
        return;
    }
    let mut cache = read_update_cache(cache_path).unwrap_or(UpdateCache {
        checked_at: now_epoch(),
        latest: version.to_string(),
        url: None,
        prompted: None,
        dismissed: None,
        remind: None,
    });
    cache.prompted = Some(version.to_string());
    cache.remind = if remind { Some(true) } else { None };
    write_update_cache(&cache, cache_path);
}
