use std::io::IsTerminal;
use std::net::ToSocketAddrs;
use std::path::Path;
use std::time::{Duration, Instant};

use serde::Serialize;

use crate::config::{config_path, ConfigData};
use crate::constants::{use_unicode, USER_AGENT_BROWSER, VERSION};
use crate::history::HistoryStore;
use crate::update::{
    channel_label, default_update_cache_path, detect_install_channel, read_update_cache,
};

#[derive(Debug, Clone, Serialize)]
pub struct DoctorCheck {
    pub name: String,
    pub status: String, // "ok" | "warn" | "fail" | "skip"
    pub detail: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct DoctorReport {
    pub ok: bool,
    pub checks: Vec<DoctorCheck>,
    pub config_issues: Vec<String>,
}

fn check_runtime() -> (&'static str, String) {
    ("ok", format!("Rust binary · blip {VERSION}"))
}

fn check_platform() -> (&'static str, String) {
    let os = std::env::consts::OS;
    let arch = std::env::consts::ARCH;
    let chan = detect_install_channel();
    ("ok", format!("{os} {arch} · {}", channel_label(&chan)))
}

fn check_terminal() -> (&'static str, String) {
    let term = std::env::var("TERM").unwrap_or_default();
    if !std::io::stdout().is_terminal() {
        let t = if term.is_empty() { "unset" } else { &term };
        return ("warn", format!("stdout is not a TTY (TERM={t})"));
    }
    if term.eq_ignore_ascii_case("dumb") || term.is_empty() {
        let t = if term.is_empty() { "unset" } else { &term };
        return ("warn", format!("TERM={t} (limited TUI capabilities)"));
    }
    match crossterm::terminal::size() {
        Ok((cols, rows)) => {
            if cols < 82 || rows < 27 {
                (
                    "warn",
                    format!("TERM={term} · {cols}x{rows} (TUI needs at least 82x27)"),
                )
            } else {
                ("ok", format!("TERM={term} · {cols}x{rows}"))
            }
        }
        Err(_) => ("ok", format!("TERM={term}")),
    }
}

fn check_unicode() -> (&'static str, String) {
    let term = std::env::var("TERM").unwrap_or_default();
    if use_unicode() {
        ("ok", "enabled".to_string())
    } else if term.trim().eq_ignore_ascii_case("dumb") {
        ("warn", "ASCII fallback (TERM=dumb)".to_string())
    } else {
        (
            "ok",
            "ASCII fallback (--no-unicode / BLIP_NO_UNICODE)".to_string(),
        )
    }
}

fn check_tls() -> (&'static str, String) {
    ("ok", "rustls + webpki-roots bundled".to_string())
}

fn check_dns(host: &str) -> (&'static str, String) {
    let t0 = Instant::now();
    match format!("{host}:443").to_socket_addrs() {
        Ok(mut addrs) => {
            let ms = t0.elapsed().as_secs_f64() * 1000.0;
            if let Some(addr) = addrs.next() {
                ("ok", format!("{host} -> {} ({ms:.0} ms)", addr.ip()))
            } else {
                ("fail", format!("{host}: no addresses resolved"))
            }
        }
        Err(e) => ("fail", format!("{host}: {e}")),
    }
}

fn check_endpoint() -> (&'static str, String) {
    let agent = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(5))
        .user_agent(USER_AGENT_BROWSER)
        .build();
    let t0 = Instant::now();
    match agent
        .get("https://speed.cloudflare.com/__down?bytes=0")
        .set("Accept", "*/*")
        .set("Origin", "https://speed.cloudflare.com")
        .set("Referer", "https://speed.cloudflare.com/")
        .call()
    {
        Ok(resp) => {
            let ms = t0.elapsed().as_secs_f64() * 1000.0;
            let status = resp.status();
            let _ = std::io::copy(&mut resp.into_reader(), &mut std::io::sink());
            (
                "ok",
                format!("speed.cloudflare.com HTTP {status} ({ms:.0} ms)"),
            )
        }
        Err(ureq::Error::Status(403, _)) => (
            "warn",
            "speed.cloudflare.com HTTP 403 (WAF block; fallback will be used)".to_string(),
        ),
        Err(ureq::Error::Status(code, _)) => ("warn", format!("speed.cloudflare.com HTTP {code}")),
        Err(e) => ("fail", format!("speed.cloudflare.com: {e}")),
    }
}

fn check_database(db_path: &Path) -> (&'static str, String) {
    if !db_path.exists() {
        if let Some(parent) = db_path.parent() {
            if !parent.exists() {
                return (
                    "ok",
                    format!("{} (will be created on first run)", db_path.display()),
                );
            }
        }
    }
    match HistoryStore::open(db_path) {
        Ok(store) => match store.count() {
            Ok(n) => ("ok", format!("{} ({n} runs)", db_path.display())),
            Err(e) => ("fail", format!("{}: {e}", db_path.display())),
        },
        Err(e) => ("fail", format!("{}: {e}", db_path.display())),
    }
}

fn check_config(_config: &ConfigData, issues: &[String]) -> (&'static str, String) {
    let path = config_path();
    if issues.is_empty() {
        if path.exists() {
            ("ok", format!("{} (valid)", path.display()))
        } else {
            (
                "ok",
                format!("{} (not present, using defaults)", path.display()),
            )
        }
    } else {
        ("warn", format!("{}: {}", path.display(), issues.join("; ")))
    }
}

fn check_update_cache(path: &Path) -> (&'static str, String) {
    match read_update_cache(path) {
        Some(c) => ("ok", format!("latest cached: {}", c.latest)),
        None => ("ok", "not cached yet".to_string()),
    }
}

pub fn run_doctor(
    db_path: &Path,
    config: &ConfigData,
    config_issues: &[String],
    offline: bool,
    as_json: bool,
    no_color: bool,
) -> i32 {
    let mut checks: Vec<DoctorCheck> = Vec::new();
    let mut push = |name: &str, (status, detail): (&str, String)| {
        checks.push(DoctorCheck {
            name: name.to_string(),
            status: status.to_string(),
            detail,
        });
    };

    push("Runtime", check_runtime());
    push("Platform", check_platform());
    push("Terminal", check_terminal());
    push("Unicode", check_unicode());
    push("TLS", check_tls());

    if offline {
        push("DNS", ("skip", "skipped (--offline)".to_string()));
        push("Endpoint", ("skip", "skipped (--offline)".to_string()));
    } else {
        push("DNS", check_dns("speed.cloudflare.com"));
        push("Endpoint", check_endpoint());
    }

    push("Database", check_database(db_path));
    push("Config", check_config(config, config_issues));
    push(
        "Update cache",
        check_update_cache(&default_update_cache_path()),
    );

    let ok = !checks.iter().any(|c| c.status == "fail");

    if as_json {
        let report = DoctorReport {
            ok,
            checks,
            config_issues: config_issues.to_vec(),
        };
        if let Ok(s) = serde_json::to_string_pretty(&report) {
            println!("{s}");
        }
    } else {
        for c in &checks {
            let tag = match c.status.as_str() {
                "ok" => {
                    if no_color {
                        "[ ok ]".to_string()
                    } else {
                        "\x1b[38;5;42m[ ok ]\x1b[0m".to_string()
                    }
                }
                "warn" => {
                    if no_color {
                        "[warn]".to_string()
                    } else {
                        "\x1b[38;5;214m[warn]\x1b[0m".to_string()
                    }
                }
                "fail" => {
                    if no_color {
                        "[fail]".to_string()
                    } else {
                        "\x1b[38;5;196m[fail]\x1b[0m".to_string()
                    }
                }
                _ => {
                    if no_color {
                        "[skip]".to_string()
                    } else {
                        "\x1b[38;5;244m[skip]\x1b[0m".to_string()
                    }
                }
            };
            println!("{tag} {:<13} {}", c.name, c.detail);
        }
    }

    if ok {
        0
    } else {
        1
    }
}
