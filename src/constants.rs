use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

pub const UNICODE_LOGO_DOTS: [&str; 4] = ["·", "▪", "■", "▪"];
pub const ASCII_LOGO_DOTS: [&str; 4] = ["*", "o", "O", "o"];

pub const UNICODE_PULSE_BARS: [[&str; 3]; 4] = [
    ["  ▁", " ▃▅", "▂▆█"],
    [" ▁ ", "▃▅▂", "▆█▄"],
    ["▁  ", "▅▂▄", "█▄▆"],
    [" ▁ ", "▂▄▆", "▄▆█"],
];

pub const ASCII_PULSE_BARS: [[&str; 3]; 4] = [
    ["  #", " ##", "###"],
    [" # ", "## ", "###"],
    ["#  ", "# #", "###"],
    [" # ", " ##", "###"],
];

pub const H_EIGHTHS: [&str; 9] = [" ", "▏", "▎", "▍", "▌", "▋", "▊", "▉", "█"];
pub const ASCII_SPARK_BARS: [&str; 8] = [".", ":", "-", "=", "+", "*", "#", "@"];

const BRAILLE_LEFT: [u32; 5] = [0x00, 0x40, 0x44, 0x46, 0x47];
const BRAILLE_RIGHT: [u32; 5] = [0x00, 0x80, 0xA0, 0xB0, 0xB8];

pub const LOGO_UNICODE: [&str; 5] = [
    "██╗     ██╗ {dot}        ",
    "██║     ██║██╗██████╗ ",
    "██████╗ ██║██║██╔══██╗",
    "██████╔╝██║██║██████╔╝",
    "╚═════╝ ╚═╝╚═╝██╔═══╝ ",
];

pub const LOGO_ASCII: [&str; 5] = [
    " _     _ _      {dot}",
    "| |__ | (_)_ __   ",
    "| '_ \\| | | '_ \\  ",
    "| |_) | | | |_) | ",
    "|_.__/|_|_| .__/  ",
];

static USE_UNICODE: AtomicBool = AtomicBool::new(true);

pub fn use_unicode() -> bool {
    USE_UNICODE.load(Ordering::Relaxed)
}

pub fn set_unicode(enabled: bool) {
    USE_UNICODE.store(enabled, Ordering::Relaxed);
}

pub fn logo_dots() -> &'static [&'static str; 4] {
    if use_unicode() {
        &UNICODE_LOGO_DOTS
    } else {
        &ASCII_LOGO_DOTS
    }
}

pub fn pulse_bars() -> &'static [[&'static str; 3]; 4] {
    if use_unicode() {
        &UNICODE_PULSE_BARS
    } else {
        &ASCII_PULSE_BARS
    }
}

pub fn to_ascii(text: &str) -> String {
    if use_unicode() {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '╭' | '╮' | '╰' | '╯' | '╔' | '╗' | '╚' | '╝' => out.push('+'),
            '─' | '—' | '░' => out.push('-'),
            '│' | '║' | '•' => out.push('|'),
            '═' => out.push('='),
            '·' | '▁' => out.push('.'),
            '▪' | '◉' => out.push('o'),
            '■' => out.push('O'),
            '█' | '▏' | '▎' | '▍' | '▌' | '▋' | '▊' | '▉' | '▇' => out.push('#'),
            '▂' => out.push(':'),
            '▃' => out.push('-'),
            '▄' => out.push('='),
            '▅' => out.push('+'),
            '▆' | '●' => out.push('*'),
            '↑' | '▲' => out.push('^'),
            '↓' => out.push('v'),
            '←' => out.push('<'),
            '→' | '▸' => out.push('>'),
            '✖' => out.push('x'),
            '♥' => out.push_str("<3"),
            '🔒' => out.push_str("[LOCK]"),
            _ => out.push(ch),
        }
    }
    out
}

pub fn glyph(name: &str) -> &'static str {
    if use_unicode() {
        match name {
            "heart" => "♥",
            "lock" => "🔒",
            "theme" => "🎨",
            _ => "",
        }
    } else {
        match name {
            "heart" => "<3",
            "lock" => "[LOCK]",
            "theme" => "[THEME]",
            _ => "",
        }
    }
}

pub fn build_logo_lines(dot: &str) -> Vec<String> {
    let template = if use_unicode() {
        &LOGO_UNICODE
    } else {
        &LOGO_ASCII
    };
    let rendered_dot = if use_unicode() {
        dot.to_string()
    } else {
        to_ascii(dot)
    };
    template
        .iter()
        .map(|line| line.replace("{dot}", &rendered_dot))
        .collect()
}

pub fn terminal_supports_unicode() -> bool {
    !std::env::var("TERM")
        .unwrap_or_default()
        .trim()
        .eq_ignore_ascii_case("dumb")
}

#[derive(Debug, Clone, Copy)]
pub struct SizePreset {
    pub label: &'static str,
    pub down_bytes: u64,
    pub up_bytes: u64,
}

pub const SIZE_PRESETS: [SizePreset; 3] = [
    SizePreset {
        label: "25 MB",
        down_bytes: 25_000_000,
        up_bytes: 10_000_000,
    },
    SizePreset {
        label: "50 MB",
        down_bytes: 50_000_000,
        up_bytes: 20_000_000,
    },
    SizePreset {
        label: "100 MB",
        down_bytes: 100_000_000,
        up_bytes: 25_000_000,
    },
];

pub fn size_preset_for_mb(mb: u32) -> usize {
    match mb {
        50 => 1,
        100 => 2,
        _ => 0,
    }
}

pub const VPN_PREFIXES: [&str; 11] = [
    "utun",
    "tun",
    "tap",
    "wg",
    "tailscale",
    "ppp",
    "ipsec",
    "zt",
    "nordlynx",
    "proton",
    "mullvad",
];

pub const USER_AGENT_BROWSER: &str = "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";

pub fn iata_city(code: &str) -> Option<&'static str> {
    match code {
        // India
        "AMD" => Some("Ahmedabad, IN"),
        "BBI" => Some("Bhubaneswar, IN"),
        "BLR" => Some("Bengaluru, IN"),
        "BOM" => Some("Mumbai, IN"),
        "CCU" => Some("Kolkata, IN"),
        "COK" => Some("Kochi, IN"),
        "DEL" => Some("New Delhi, IN"),
        "GAU" => Some("Guwahati, IN"),
        "HYD" => Some("Hyderabad, IN"),
        "IXC" => Some("Chandigarh, IN"),
        "JAI" => Some("Jaipur, IN"),
        "LKO" => Some("Lucknow, IN"),
        "MAA" => Some("Chennai, IN"),
        "NAG" => Some("Nagpur, IN"),
        "PAT" => Some("Patna, IN"),
        "PNQ" => Some("Pune, IN"),
        "VTZ" => Some("Visakhapatnam, IN"),
        // Asia-Pacific & Middle East
        "BKK" => Some("Bangkok, TH"),
        "CGK" => Some("Jakarta, ID"),
        "DOH" => Some("Doha, QA"),
        "DXB" => Some("Dubai, AE"),
        "HKG" => Some("Hong Kong, HK"),
        "ICN" => Some("Seoul, KR"),
        "KUL" => Some("Kuala Lumpur, MY"),
        "MNL" => Some("Manila, PH"),
        "NRT" => Some("Tokyo, JP"),
        "SIN" => Some("Singapore, SG"),
        "SYD" => Some("Sydney, AU"),
        "TPE" => Some("Taipei, TW"),
        // Europe
        "AMS" => Some("Amsterdam, NL"),
        "ARN" => Some("Stockholm, SE"),
        "CDG" => Some("Paris, FR"),
        "DUB" => Some("Dublin, IE"),
        "FRA" => Some("Frankfurt, DE"),
        "LHR" => Some("London, GB"),
        "MAD" => Some("Madrid, ES"),
        "MRS" => Some("Marseille, FR"),
        "MXP" => Some("Milan, IT"),
        "WAW" => Some("Warsaw, PL"),
        "ZRH" => Some("Zurich, CH"),
        // Americas & Africa
        "ATL" => Some("Atlanta, US"),
        "DFW" => Some("Dallas, US"),
        "EWR" => Some("Newark, US"),
        "GRU" => Some("São Paulo, BR"),
        "IAD" => Some("Ashburn, US"),
        "JNB" => Some("Johannesburg, ZA"),
        "LAX" => Some("Los Angeles, US"),
        "MIA" => Some("Miami, US"),
        "ORD" => Some("Chicago, US"),
        "SEA" => Some("Seattle, US"),
        "SJC" => Some("San Jose, US"),
        "YYZ" => Some("Toronto, CA"),
        _ => None,
    }
}

pub fn parse_colo_info(colo_raw: Option<&serde_json::Value>) -> (String, String) {
    let Some(val) = colo_raw else {
        return ("--".to_string(), "Detecting...".to_string());
    };
    if val.is_null() {
        return ("--".to_string(), "Detecting...".to_string());
    }

    let mut map_data: Option<HashMap<String, serde_json::Value>> = None;
    if let Some(obj) = val.as_object() {
        map_data = Some(obj.iter().map(|(k, v)| (k.clone(), v.clone())).collect());
    } else if let Some(s) = val.as_str() {
        let trimmed = s.trim();
        if trimmed.is_empty() || matches!(trimmed, "--" | "None" | "null") {
            return ("--".to_string(), "Detecting...".to_string());
        }
        if trimmed.starts_with('{') && trimmed.ends_with('}') {
            if let Ok(parsed) = serde_json::from_str::<serde_json::Value>(trimmed) {
                if let Some(obj) = parsed.as_object() {
                    map_data = Some(obj.iter().map(|(k, v)| (k.clone(), v.clone())).collect());
                }
            } else {
                // Handle single-quoted Python dict strings if present in legacy DB rows
                let jsonish = trimmed.replace('\'', "\"");
                if let Ok(parsed) = serde_json::from_str::<serde_json::Value>(&jsonish) {
                    if let Some(obj) = parsed.as_object() {
                        map_data = Some(obj.iter().map(|(k, v)| (k.clone(), v.clone())).collect());
                    }
                }
            }
        }
    }

    if let Some(data) = map_data {
        let iata = data
            .get("iata")
            .or_else(|| data.get("code"))
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_uppercase();
        let city = data
            .get("city")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        let cca2 = data
            .get("cca2")
            .or_else(|| data.get("country"))
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_uppercase();
        if !iata.is_empty() {
            if !city.is_empty() && !cca2.is_empty() {
                return (iata.clone(), format!("{iata} ({city}, {cca2})"));
            }
            if !city.is_empty() {
                return (iata.clone(), format!("{iata} ({city})"));
            }
            if let Some(mapped) = iata_city(&iata) {
                return (iata.clone(), format!("{iata} ({mapped})"));
            }
            return (iata.clone(), iata);
        }
    }

    let code = match val.as_str() {
        Some(s) => s.trim().to_string(),
        None => val.to_string(),
    };
    let upper = code.to_uppercase();
    if upper == "FALLBACK" {
        return ("Fallback".to_string(), "Fallback (ipinfo.io)".to_string());
    }
    if upper == "HETZNER" {
        return ("HETZNER".to_string(), "NBG1 (Nuremberg, DE)".to_string());
    }
    if upper.len() > 4 && upper.as_bytes()[3] == b' ' && code.contains('(') {
        return (upper[..3].to_string(), code);
    }
    if let Some(mapped) = iata_city(&upper) {
        return (upper.clone(), format!("{upper} ({mapped})"));
    }
    (upper, code)
}

pub fn parse_colo_str(raw: &str) -> (String, String) {
    parse_colo_info(Some(&serde_json::Value::String(raw.to_string())))
}

pub fn format_edge_node(raw: &str, privacy: bool) -> String {
    if privacy {
        return "░░░ (░░░░░░░░░░)".to_string();
    }
    let (_, display) = parse_colo_str(raw);
    display
}

fn braille_level(val: Option<f64>, scale: f64, floor: f64) -> usize {
    let Some(v) = val else {
        return 0;
    };
    if v <= 0.0 {
        return 0;
    }
    if floor > 0.0 && scale > floor {
        let ratio = ((v - floor) / (scale - floor)).clamp(0.0, 1.0);
        return 1 + ((ratio * 3.0).round() as usize).min(3);
    }
    (((v / scale) * 4.0).round() as usize).clamp(1, 4)
}

pub fn render_sparkline(vals: &[f64], peak: Option<f64>, floor: f64) -> String {
    render_sparkline_inner(vals, peak, floor, false)
}

pub fn render_sparkline_live(vals: &[f64], peak: Option<f64>, floor: f64) -> String {
    render_sparkline_inner(vals, peak, floor, true)
}

fn render_sparkline_inner(
    vals: &[f64],
    peak: Option<f64>,
    floor: f64,
    pad_end: bool,
) -> String {
    if vals.is_empty() {
        return String::new();
    }
    let max_val = vals.iter().copied().fold(0.0_f64, f64::max);
    let mut scale = peak.filter(|&p| p > 0.0).unwrap_or(max_val);
    if scale <= 0.0 {
        scale = 1.0;
    }

    if !use_unicode() {
        let mut out = String::with_capacity(vals.len());
        for &v in vals {
            let idx = if floor > 0.0 && scale > floor {
                (((v - floor) / (scale - floor)) * 7.0).round() as isize
            } else {
                ((v / scale) * 7.0).round() as isize
            };
            let idx = idx.clamp(0, 7) as usize;
            out.push_str(ASCII_SPARK_BARS[idx]);
        }
        return out;
    }

    let mut padded: Vec<Option<f64>> = Vec::with_capacity(vals.len() + 1);
    if !pad_end && vals.len() % 2 == 1 {
        padded.push(None);
    }
    for &v in vals {
        padded.push(Some(v));
    }
    if pad_end && vals.len() % 2 == 1 {
        padded.push(None);
    }

    let mut out = String::with_capacity(padded.len() / 2);
    for &[c0, c1] in padded.as_chunks::<2>().0 {
        let left = BRAILLE_LEFT[braille_level(c0, scale, floor)];
        let right = BRAILLE_RIGHT[braille_level(c1, scale, floor)];
        if let Some(ch) = char::from_u32(0x2800 | left | right) {
            out.push(ch);
        }
    }
    out
}

pub fn render_thick_bar(width: usize, progress: f64) -> String {
    let clamped = progress.clamp(0.0, 1.0);
    if !use_unicode() {
        let filled = ((width as f64) * clamped).round().clamp(0.0, width as f64) as usize;
        return format!("{}{}", "#".repeat(filled), "-".repeat(width - filled));
    }
    let total_eighths = ((width as f64) * 8.0 * clamped).round() as usize;
    let full_cells = total_eighths / 8;
    let rem_eighths = total_eighths % 8;

    if full_cells >= width {
        return "█".repeat(width);
    }
    let partial = if rem_eighths > 0 {
        H_EIGHTHS[rem_eighths]
    } else {
        ""
    };
    let empty_cells = width
        .saturating_sub(full_cells)
        .saturating_sub(if partial.is_empty() { 0 } else { 1 });
    format!(
        "{}{}{}",
        "█".repeat(full_cells),
        partial,
        "░".repeat(empty_cells)
    )
}

pub fn split_legacy_iface_vpn(raw_iface: &str, raw_vpn: &str) -> (String, String) {
    let iface_s = if raw_iface.is_empty() {
        "Unknown"
    } else {
        raw_iface
    };
    let vpn_s = raw_vpn.trim();
    if vpn_s.is_empty() && iface_s.contains(" + VPN(") && iface_s.ends_with(')') {
        if let Some((base, tail)) = iface_s.split_once(" + VPN(") {
            return (
                base.trim().to_string(),
                tail.trim_end_matches(')').trim().to_string(),
            );
        }
    }
    (iface_s.to_string(), vpn_s.to_string())
}

pub fn mask_iface(iface: &str) -> String {
    if let Some((prefix, _)) = iface.split_once('(') {
        format!("{} (░░░)", prefix.trim())
    } else {
        "░░░".to_string()
    }
}
