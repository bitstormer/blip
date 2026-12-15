use std::io::{IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::Duration;

use chrono::Local;
use clap::{ArgAction, Parser, ValueEnum};
use serde::Serialize;

use crate::constants::{
    build_logo_lines, format_edge_node, render_thick_bar, split_legacy_iface_vpn, to_ascii,
    SIZE_PRESETS, VERSION,
};
use crate::engine::{SpeedTestRunner, TestError, TestPhase};
use crate::history::HistoryStore;
use crate::theme::{get_theme, THEME_ORDER};
use crate::update::{
    auto_update_check_enabled, channel_label, check_for_update, copy_to_clipboard,
    default_update_cache_path, detect_install_channel, upgrade_command, RELEASES_URL,
};

#[derive(ValueEnum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum OutputFormat {
    Pretty,
    Simple,
    Json,
    Csv,
}

#[derive(Parser, Debug)]
#[command(
    name = "blip",
    version = VERSION,
    about = "blip — terminal bandwidth & latency monitor",
    disable_version_flag = true
)]
pub struct CliArgs {
    #[arg(short = 'v', long = "version", action = ArgAction::Version, help = "Print version")]
    pub version: (),

    #[arg(long = "man", help = "Print the roff manual page to stdout and exit")]
    pub man: bool,

    #[arg(
        long = "check-update",
        help = "Check GitHub Releases for a newer version and exit"
    )]
    pub check_update: bool,

    #[arg(
        short = 'c',
        long = "copy",
        help = "Copy the upgrade command to the clipboard (implies --check-update)"
    )]
    pub copy: bool,

    #[arg(
        long = "doctor",
        help = "Diagnose runtime, terminal, TLS, DNS, endpoint, SQLite, and config; exit"
    )]
    pub doctor: bool,

    #[arg(long = "offline", help = "Skip network checks in --doctor")]
    pub offline: bool,

    #[arg(
        long = "no-update-check",
        help = "Skip the passive update notice for this run"
    )]
    pub no_update_check: bool,

    #[arg(
        long = "cli",
        help = "Run speed test in non-TUI CLI mode and print output to stdout"
    )]
    pub cli: bool,

    #[arg(
        long = "simple",
        conflicts_with_all = ["csv", "json"],
        help = "Output CLI test result in simple format (implies --cli)"
    )]
    pub simple: bool,

    #[arg(
        long = "csv",
        conflicts_with_all = ["simple", "json"],
        help = "Output CLI test result as CSV (implies --cli)"
    )]
    pub csv: bool,

    #[arg(long = "history", num_args = 0..=1, default_missing_value = "20", value_name = "N", help = "Print saved test history from SQLite to stdout (default: 20 runs, 0 for all)")]
    pub history: Option<usize>,

    #[arg(short = 's', long = "size", value_parser = clap::value_parser!(u32).range(25..=100), help = "Download payload size preset in MB: 25 (default), 50, or 100")]
    pub size: Option<u32>,

    #[arg(
        short = 'p',
        long = "privacy",
        overrides_with = "no_privacy",
        help = "Enable Privacy Mode (redact PII)"
    )]
    pub privacy: bool,

    #[arg(
        long = "no-privacy",
        overrides_with = "privacy",
        help = "Disable Privacy Mode even when the config file enables it"
    )]
    pub no_privacy: bool,

    #[arg(
        long = "no-save",
        help = "Do not save CLI test result to SQLite history (CLI mode only)"
    )]
    pub no_save: bool,

    #[arg(
        long = "db",
        value_name = "PATH",
        help = "Path to SQLite history database"
    )]
    pub db: Option<PathBuf>,

    #[arg(
        long = "json",
        conflicts_with_all = ["simple", "csv"],
        help = "Output CLI test result as JSON (implies --cli)"
    )]
    pub json: bool,

    #[arg(
        long = "format",
        value_enum,
        value_name = "FMT",
        help = "Output format for CLI mode (pretty, simple, json, or csv)"
    )]
    pub format: Option<OutputFormat>,

    #[arg(long = "theme", value_parser = THEME_ORDER, help = "Color theme")]
    pub theme: Option<String>,

    #[arg(
        long = "no-color",
        overrides_with = "color",
        help = "Disable ANSI colors in CLI mode"
    )]
    pub no_color: bool,

    #[arg(
        long = "color",
        overrides_with = "no_color",
        help = "Force ANSI colors even when the config file disables them"
    )]
    pub color: bool,

    #[arg(
        long = "unicode",
        overrides_with = "no_unicode",
        help = "Force Unicode box-drawing and glyphs"
    )]
    pub unicode: bool,

    #[arg(
        long = "no-unicode",
        overrides_with = "unicode",
        help = "Use ASCII-only boxes, bars, and glyphs"
    )]
    pub no_unicode: bool,
}

pub const MAN_PAGE_TEMPLATE: &str = include_str!("../man/blip.1");

pub fn render_man_page() -> String {
    MAN_PAGE_TEMPLATE.replace("@VERSION@", VERSION)
}

pub struct CliPrinter {
    pub use_color: bool,
    pub is_tty: bool,
    pub theme: String,
    has_inline: bool,
}

impl CliPrinter {
    pub fn new(use_color: bool, is_tty: bool, theme: &str) -> Self {
        Self {
            use_color,
            is_tty,
            theme: theme.to_string(),
            has_inline: false,
        }
    }

    pub fn style(&self, text: &str, tokens: &[&str]) -> String {
        let ascii = to_ascii(text);
        if !self.use_color || tokens.is_empty() {
            return ascii;
        }
        let palette = get_theme(&self.theme);
        let mut prefix = String::new();
        for &tok in tokens {
            match tok {
                "accent" => prefix.push_str(&format!("\x1b[38;5;{}m", palette.accent)),
                "down" => prefix.push_str(&format!("\x1b[38;5;{}m", palette.down)),
                "up" => prefix.push_str(&format!("\x1b[38;5;{}m", palette.up)),
                "warn" => prefix.push_str(&format!("\x1b[38;5;{}m", palette.warn)),
                "muted" => prefix.push_str(&format!("\x1b[38;5;{}m", palette.muted)),
                "white" => prefix.push_str(&format!("\x1b[38;5;{}m", palette.white)),
                "bold" => prefix.push_str("\x1b[1m"),
                _ => {}
            }
        }
        if prefix.is_empty() {
            ascii
        } else {
            format!("{prefix}{ascii}\x1b[0m")
        }
    }

    pub fn ts(&self) -> String {
        let now = Local::now().format("%H:%M:%S");
        self.style(&format!("[{now}]"), &["muted"])
    }

    pub fn clear_inline(&mut self) {
        if self.has_inline && self.is_tty {
            print!("\r\x1b[2K");
            let _ = std::io::stdout().flush();
            self.has_inline = false;
        }
    }

    pub fn log(&mut self, msg: &str) {
        self.clear_inline();
        println!("{} {}", self.ts(), msg);
    }

    pub fn inline(&mut self, msg: &str) {
        if !self.is_tty {
            return;
        }
        print!("\r\x1b[2K{msg}");
        let _ = std::io::stdout().flush();
        self.has_inline = true;
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct ProfileFields {
    pub isp: String,
    pub location: String,
    pub ip: String,
    pub lan_ip: String,
    pub iface: String,
    pub vpn: String,
    pub edge: String,
    pub server: String,
    pub protocol: String,
}

pub fn format_profile_fields(runner: &SpeedTestRunner, privacy: bool) -> ProfileFields {
    let st = runner.snapshot();
    if privacy {
        ProfileFields {
            isp: if st.asn.is_empty() {
                "░░░░░░░░░░░░".to_string()
            } else {
                "░░░░░░░░░░░░ (AS░░░░░)".to_string()
            },
            location: "░░░░░░░░░░░░".to_string(),
            ip: "░░░.░░░.░░░.░░░".to_string(),
            lan_ip: "░░░.░░░.░░░.░░░".to_string(),
            iface: format!("{} (░░░)", st.iface_type),
            vpn: if st.vpn_name.is_empty() {
                String::new()
            } else {
                "░░░".to_string()
            },
            edge: "░░░ (░░░░░░░░░░)".to_string(),
            server: st.edge_server,
            protocol: format!("HTTP/1.1  •  {}", st.tls_version),
        }
    } else {
        let isp = if !st.asn.is_empty() && !st.isp.contains(&st.asn) {
            format!("{} ({})", st.isp, st.asn)
        } else {
            st.isp
        };
        ProfileFields {
            isp,
            location: st.location,
            ip: st.ip,
            lan_ip: st.lan_ip,
            iface: st.iface_summary,
            vpn: st.vpn_name,
            edge: st.colo_display,
            server: st.edge_server,
            protocol: format!("HTTP/1.1  •  {}", st.tls_version),
        }
    }
}

pub fn resolve_cli_format(args: &CliArgs) -> OutputFormat {
    if args.json {
        OutputFormat::Json
    } else if args.simple {
        OutputFormat::Simple
    } else if args.csv {
        OutputFormat::Csv
    } else if let Some(fmt) = args.format {
        fmt
    } else {
        OutputFormat::Pretty
    }
}

pub fn format_simple_result(ping_ms: f64, down_mbps: f64, up_mbps: f64) -> String {
    format!(
        "Ping: {:.1} ms\nDownload: {:.2} Mbps\nUpload: {:.2} Mbps",
        ping_ms, down_mbps, up_mbps
    )
}

fn csv_escape(field: &str) -> String {
    if field.contains(',') || field.contains('"') || field.contains('\n') || field.contains('\r') {
        format!("\"{}\"", field.replace('"', "\"\""))
    } else {
        field.to_string()
    }
}

#[allow(clippy::too_many_arguments)]
pub fn format_csv_result(
    tested_at: &str,
    ping_ms: f64,
    down_mbps: f64,
    up_mbps: f64,
    down_mb: f64,
    up_mb: f64,
    profile: &ProfileFields,
) -> String {
    let header = "tested_at,ping_ms,download_mbps,upload_mbps,down_mb,up_mb,isp,location,ip,iface,vpn,edge";
    let row = [
        csv_escape(tested_at),
        format!("{:.1}", ping_ms),
        format!("{:.2}", down_mbps),
        format!("{:.2}", up_mbps),
        format!("{:.1}", down_mb),
        format!("{:.1}", up_mb),
        csv_escape(&profile.isp),
        csv_escape(&profile.location),
        csv_escape(&profile.ip),
        csv_escape(&profile.iface),
        csv_escape(&profile.vpn),
        csv_escape(&profile.edge),
    ]
    .join(",");
    format!("{header}\n{row}")
}

#[allow(clippy::too_many_arguments)]
pub fn run_cli_test(
    size_preset_idx: usize,
    privacy: bool,
    save_history: bool,
    db_path: &Path,
    format: OutputFormat,
    no_color: bool,
    theme: &str,
    check_updates: bool,
) -> i32 {
    let is_pretty = format == OutputFormat::Pretty;
    let is_json = format == OutputFormat::Json;
    let is_tty = std::io::stdout().is_terminal();
    let use_color = is_tty && !no_color && std::env::var("NO_COLOR").is_err() && is_pretty;
    let mut out = CliPrinter::new(use_color, is_tty, theme);

    let preset = SIZE_PRESETS[size_preset_idx];
    let runner = SpeedTestRunner::new();

    if is_pretty {
        for line in build_logo_lines("●") {
            println!("{}", out.style(&line, &["white", "bold"]));
        }
        let dot = out.style("●", &["accent", "bold"]);
        let title = out.style(&format!("blip v{VERSION}"), &["white", "bold"]);
        let sub = out.style("terminal bandwidth & latency monitor", &["muted"]);
        println!("{}", to_ascii(&format!("{dot} {title} — {sub}")));
        if privacy {
            println!(
                "{}",
                out.style("🔒 PRIVACY MODE ACTIVE (PII redacted)", &["warn", "bold"])
            );
        }
        println!(
            "{}",
            out.style(
                &format!(
                    "   Payload: {} ({} MB ↓ / {} MB ↑)",
                    preset.label,
                    preset.down_bytes / 1_000_000,
                    preset.up_bytes / 1_000_000
                ),
                &["muted"],
            )
        );
        out.log(&out.style(
            "Detecting local interface & network metadata...",
            &["white"],
        ));
    }

    runner.fetch_network_meta();
    let meta = format_profile_fields(&runner, privacy);

    if is_pretty {
        out.log(&out.style("Connection Profile & Edge Route:", &["accent", "bold"]));
        let mut rows: Vec<(&str, String, &str)> = vec![
            ("ISP", meta.isp.clone(), "white"),
            ("Location", meta.location.clone(), "white"),
            (
                "Interface",
                format!("{}  •  LAN: {}", meta.iface, meta.lan_ip),
                "accent",
            ),
        ];
        if !meta.vpn.is_empty() {
            rows.push(("VPN", meta.vpn.clone(), "accent"));
        }
        let edge_col = if privacy { "warn" } else { "accent" };
        let ip_col = if privacy { "warn" } else { "white" };
        rows.push(("Edge Node", meta.edge.clone(), edge_col));
        rows.push(("Server", meta.server.clone(), "white"));
        rows.push(("Protocol", meta.protocol.clone(), "white"));
        rows.push(("Public IP", meta.ip.clone(), ip_col));
        for (lbl, val, col) in rows {
            println!(
                "           {} {}",
                out.style(&format!("{lbl:<10}:"), &["muted"]),
                out.style(&val, &[col])
            );
        }
    }

    let cancel_runner = runner.clone();
    let _ = ctrlc::set_handler(move || {
        cancel_runner.cancel();
    });

    let (tx, rx) = mpsc::channel();
    let worker_runner = runner.clone();
    std::thread::spawn(move || {
        let res = worker_runner.run_test(preset.down_bytes, preset.up_bytes);
        let _ = tx.send(res);
    });

    let mut last_phase = String::new();
    let test_result = loop {
        match rx.recv_timeout(Duration::from_millis(80)) {
            Ok(res) => break res,
            Err(mpsc::RecvTimeoutError::Timeout) => {
                if runner.is_cancelled() {
                    break Err(TestError::Cancelled);
                }
                let st = runner.snapshot();
                if is_pretty {
                    let phase_str = st.phase.as_str();
                    let phase_col = match st.phase {
                        TestPhase::Ping => Some("warn"),
                        TestPhase::Download => Some("down"),
                        TestPhase::Upload => Some("up"),
                        _ => None,
                    };
                    if let Some(col) = phase_col {
                        if phase_str != last_phase {
                            if last_phase == "ping" && st.ping_val != "--" && st.ping_val != "..." {
                                out.log(&format!(
                                    "{} {}",
                                    out.style("Latency  :", &["muted"]),
                                    out.style(&format!("{} ms", st.ping_val), &["warn", "bold"])
                                ));
                            } else if last_phase == "download"
                                && st.down_val != "--"
                                && st.down_val != "..."
                            {
                                out.log(&format!(
                                    "{} {}",
                                    out.style("Download :", &["muted"]),
                                    out.style(&format!("{} Mbps", st.down_val), &["down", "bold"])
                                ));
                            }
                            out.log(&out.style(&format!("▸ {}", st.status), &[col, "bold"]));
                            last_phase = phase_str.to_string();
                        }
                        if is_tty {
                            let bar = render_thick_bar(24, st.progress);
                            let pct = format!("{:>3}%", (st.progress * 100.0) as i32);
                            let live_metric = if st.phase == TestPhase::Download
                                && st.down_val != "--"
                                && st.down_val != "..."
                            {
                                format!("  {} Mbps", st.down_val)
                            } else if st.phase == TestPhase::Upload
                                && st.up_val != "--"
                                && st.up_val != "..."
                            {
                                format!("  {} Mbps", st.up_val)
                            } else {
                                String::new()
                            };
                            out.inline(&format!(
                                "           {} {}{}",
                                out.style(&bar, &[col]),
                                out.style(&pct, &[col, "bold"]),
                                out.style(&live_metric, &[col])
                            ));
                        }
                    }
                }
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                break Err(TestError::Other("worker thread disconnected".to_string()));
            }
        }
    };

    out.clear_inline();

    let res = match test_result {
        Ok(r) => r,
        Err(TestError::Cancelled) => {
            if is_json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&serde_json::json!({
                        "ok": false,
                        "error": "cancelled"
                    }))
                    .unwrap()
                );
            } else {
                eprintln!(
                    "{} {}",
                    out.ts(),
                    out.style("Test cancelled — nothing saved", &["warn", "bold"])
                );
            }
            return 130;
        }
        Err(e) => {
            if is_json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&serde_json::json!({
                        "ok": false,
                        "error": e.to_string()
                    }))
                    .unwrap()
                );
            } else {
                eprintln!(
                    "{} {}",
                    out.ts(),
                    out.style(&format!("✖ Test failed: {e}"), &["warn", "bold"])
                );
            }
            return 1;
        }
    };

    if is_pretty {
        match last_phase.as_str() {
            "ping" => out.log(&format!(
                "{} {}",
                out.style("Latency  :", &["muted"]),
                out.style(&format!("{:.1} ms", res.ping_ms), &["warn", "bold"])
            )),
            "download" => out.log(&format!(
                "{} {}",
                out.style("Download :", &["muted"]),
                out.style(&format!("{:.2} Mbps", res.down_mbps), &["down", "bold"])
            )),
            "upload" => out.log(&format!(
                "{} {}",
                out.style("Upload   :", &["muted"]),
                out.style(&format!("{:.2} Mbps", res.up_mbps), &["up", "bold"])
            )),
            _ => {}
        }
    }

    if save_history {
        let st = runner.snapshot();
        if let Ok(store) = HistoryStore::open(db_path) {
            let _ = store.save(
                res.ping_ms,
                res.down_mbps,
                res.up_mbps,
                &st.isp,
                &st.location,
                &st.ip,
                &st.iface_summary,
                &st.vpn_name,
                res.actual_down_mb,
                res.actual_up_mb,
                &st.colo_display,
            );
        }
    }

    let final_meta = format_profile_fields(&runner, privacy);
    let tested_at = Local::now().format("%Y-%m-%d %H:%M").to_string();

    match format {
        OutputFormat::Json => {
            let payload = serde_json::json!({
                "ok": true,
                "version": VERSION,
                "tested_at": tested_at,
                "privacy_mode": privacy,
                "saved": save_history,
                "db_path": if save_history { Some(db_path.to_string_lossy().to_string()) } else { None },
                "ping_ms": (res.ping_ms * 10.0).round() / 10.0,
                "download_mbps": (res.down_mbps * 100.0).round() / 100.0,
                "upload_mbps": (res.up_mbps * 100.0).round() / 100.0,
                "down_mb": (res.actual_down_mb * 10.0).round() / 10.0,
                "up_mb": (res.actual_up_mb * 10.0).round() / 10.0,
                "profile": final_meta,
            });
            println!("{}", serde_json::to_string_pretty(&payload).unwrap());
            return 0;
        }
        OutputFormat::Simple => {
            println!(
                "{}",
                format_simple_result(res.ping_ms, res.down_mbps, res.up_mbps)
            );
            return 0;
        }
        OutputFormat::Csv => {
            println!(
                "{}",
                format_csv_result(
                    &tested_at,
                    res.ping_ms,
                    res.down_mbps,
                    res.up_mbps,
                    res.actual_down_mb,
                    res.actual_up_mb,
                    &final_meta,
                )
            );
            return 0;
        }
        OutputFormat::Pretty => {}
    }

    let box_w = 58usize;
    let title_txt = " BLIP SUMMARY ";
    let top_border = format!(
        "╭─{}{}╮",
        title_txt,
        "─".repeat(box_w.saturating_sub(3 + title_txt.len()))
    );
    let bot_border = format!("╰{}╯", "─".repeat(box_w - 2));
    println!("{}", out.style(&top_border, &["accent"]));

    let summary_lines = [
        ("Latency", format!("{:.1} ms", res.ping_ms), "warn"),
        (
            "Download",
            format!("{:.2} Mbps ({:.0} MB)", res.down_mbps, res.actual_down_mb),
            "down",
        ),
        (
            "Upload",
            format!("{:.2} Mbps ({:.0} MB)", res.up_mbps, res.actual_up_mb),
            "up",
        ),
        (
            "Edge",
            format!("{} • {}", final_meta.edge, final_meta.server),
            "accent",
        ),
    ];
    for (lbl, val, col) in summary_lines {
        let prefix = format!(" {lbl:<9}: ");
        let max_val_w = (box_w - 2).saturating_sub(prefix.len());
        let disp_val = if val.chars().count() <= max_val_w {
            val
        } else {
            let cut: String = val.chars().take(max_val_w.saturating_sub(3)).collect();
            format!("{cut}...")
        };
        let pad = " ".repeat(max_val_w.saturating_sub(disp_val.chars().count()));
        println!(
            "{}{}{}{}{}",
            out.style("│", &["accent"]),
            out.style(&prefix, &["muted"]),
            out.style(&disp_val, &[col, "bold"]),
            pad,
            out.style("│", &["accent"])
        );
    }
    println!("{}", out.style(&bot_border, &["accent"]));

    if save_history {
        out.log(&out.style(
            &format!("● Saved result to {}", db_path.display()),
            &["down"],
        ));
    } else {
        out.log(&out.style("● Skipped saving (--no-save)", &["muted"]));
    }

    println!(
        "{}{}{}",
        out.style("made with ", &["muted"]),
        out.style("♥", &["muted"]),
        out.style(" by picogeeks", &["muted"])
    );

    if check_updates {
        print_update_hint();
    }

    0
}

fn print_update_hint() {
    if !auto_update_check_enabled() {
        return;
    }
    let info = check_for_update(false, false, &default_update_cache_path(), None);
    if info.update_available {
        if let Some(latest) = info.latest {
            let channel = detect_install_channel();
            eprintln!(
                "{}",
                to_ascii(&format!(
                    "↑ {latest} is available (installed v{VERSION}) — upgrade: {}",
                    upgrade_command(&channel)
                ))
            );
        }
    }
}

pub fn run_cli_check_update(as_json: bool, no_color: bool, theme: &str, copy: bool) -> i32 {
    let info = check_for_update(true, true, &default_update_cache_path(), None);
    let channel = detect_install_channel();
    let command = upgrade_command(&channel);
    let latest = info.latest.clone();
    let copied = if copy && latest.is_some() {
        copy_to_clipboard(&command)
    } else {
        false
    };

    if as_json {
        let mut payload = serde_json::json!({
            "installed": info.installed,
            "latest": latest,
            "update_available": info.update_available,
            "url": info.url,
            "channel": channel,
            "upgrade_command": command,
            "stale": info.stale,
            "error": info.error,
        });
        if copy {
            payload["copied"] = serde_json::json!(copied);
        }
        println!("{}", serde_json::to_string_pretty(&payload).unwrap());
        return if latest.is_some() { 0 } else { 1 };
    }

    let is_tty = std::io::stdout().is_terminal();
    let use_color = is_tty && !no_color && std::env::var("NO_COLOR").is_err();
    let out = CliPrinter::new(use_color, is_tty, theme);

    let Some(latest_ver) = latest else {
        println!(
            "{}",
            out.style("Could not check for updates.", &["warn", "bold"])
        );
        println!(
            "{}",
            out.style(&format!("  See {RELEASES_URL}/latest"), &["muted"])
        );
        return 1;
    };

    if info.update_available {
        println!(
            "{}",
            out.style(
                &format!("Update available: v{VERSION} → {latest_ver}"),
                &["warn", "bold"]
            )
        );
        if let Some(url) = info.url {
            println!("{}", out.style(&format!("  Release : {url}"), &["accent"]));
        }
        println!(
            "{}",
            out.style(
                &format!("  Channel : {}", channel_label(&channel)),
                &["muted"]
            )
        );
        println!(
            "{}",
            out.style(&format!("  Upgrade : {command}"), &["white", "bold"])
        );
    } else {
        println!(
            "{}",
            out.style(
                &format!("blip v{VERSION} is up to date (latest {latest_ver})"),
                &["down", "bold"]
            )
        );
    }
    if copy {
        if copied {
            println!(
                "{}",
                out.style("  Copied upgrade command to clipboard.", &["down"])
            );
        } else {
            println!(
                "{}",
                out.style(
                    "  Clipboard unavailable; copy the command above.",
                    &["warn"]
                )
            );
        }
    }
    if info.stale {
        println!(
            "{}",
            out.style("  (cached result; github.com was unreachable)", &["muted"])
        );
    }
    0
}

pub fn run_cli_history(
    limit: usize,
    privacy: bool,
    db_path: &Path,
    as_json: bool,
    no_color: bool,
    theme: &str,
) -> i32 {
    let is_tty = std::io::stdout().is_terminal();
    let use_color = is_tty && !no_color && std::env::var("NO_COLOR").is_err() && !as_json;
    let out = CliPrinter::new(use_color, is_tty, theme);

    let all_rows = HistoryStore::open(db_path)
        .and_then(|s| s.fetch_all())
        .unwrap_or_default();
    let shown_rows = if limit > 0 {
        &all_rows[..all_rows.len().min(limit)]
    } else {
        &all_rows[..]
    };

    let avg_d = if all_rows.is_empty() {
        0.0
    } else {
        all_rows.iter().map(|r| r.download_mbps).sum::<f64>() / all_rows.len() as f64
    };
    let avg_u = if all_rows.is_empty() {
        0.0
    } else {
        all_rows.iter().map(|r| r.upload_mbps).sum::<f64>() / all_rows.len() as f64
    };
    let peak_d = all_rows
        .iter()
        .map(|r| r.download_mbps)
        .fold(0.0_f64, f64::max);

    #[derive(Serialize)]
    struct FormattedRow {
        id: i64,
        tested_at: String,
        ping_ms: f64,
        download_mbps: f64,
        upload_mbps: f64,
        down_mb: f64,
        up_mb: f64,
        iface: String,
        vpn: String,
        edge: String,
        isp: String,
        location: String,
        ip: String,
    }

    let formatted: Vec<FormattedRow> = shown_rows
        .iter()
        .map(|r| {
            let (clean_iface, clean_vpn) = split_legacy_iface_vpn(&r.iface, &r.vpn);
            if privacy {
                let disp_iface = if let Some((prefix, _)) = clean_iface.split_once(" (") {
                    format!("{prefix} (░░░)")
                } else {
                    clean_iface
                };
                FormattedRow {
                    id: r.id,
                    tested_at: r.tested_at.clone(),
                    ping_ms: (r.ping_ms * 10.0).round() / 10.0,
                    download_mbps: (r.download_mbps * 100.0).round() / 100.0,
                    upload_mbps: (r.upload_mbps * 100.0).round() / 100.0,
                    down_mb: (r.down_mb * 10.0).round() / 10.0,
                    up_mb: (r.up_mb * 10.0).round() / 10.0,
                    iface: disp_iface,
                    vpn: if clean_vpn.is_empty() {
                        String::new()
                    } else {
                        "░░░".to_string()
                    },
                    edge: "░░░ (░░░░░░░░░░)".to_string(),
                    isp: "░░░░░░░░░░░░".to_string(),
                    location: "░░░░░░░░░░░░".to_string(),
                    ip: "░░░.░░░.░░░.░░░".to_string(),
                }
            } else {
                FormattedRow {
                    id: r.id,
                    tested_at: r.tested_at.clone(),
                    ping_ms: (r.ping_ms * 10.0).round() / 10.0,
                    download_mbps: (r.download_mbps * 100.0).round() / 100.0,
                    upload_mbps: (r.upload_mbps * 100.0).round() / 100.0,
                    down_mb: (r.down_mb * 10.0).round() / 10.0,
                    up_mb: (r.up_mb * 10.0).round() / 10.0,
                    iface: clean_iface,
                    vpn: clean_vpn,
                    edge: format_edge_node(&r.edge, false),
                    isp: r.isp.clone(),
                    location: r.location.clone(),
                    ip: r.ip.clone(),
                }
            }
        })
        .collect();

    if as_json {
        let payload = serde_json::json!({
            "ok": true,
            "version": VERSION,
            "db_path": db_path.to_string_lossy(),
            "privacy_mode": privacy,
            "total_runs": all_rows.len(),
            "shown_runs": formatted.len(),
            "stats": {
                "avg_download_mbps": (avg_d * 100.0).round() / 100.0,
                "avg_upload_mbps": (avg_u * 100.0).round() / 100.0,
                "peak_download_mbps": (peak_d * 100.0).round() / 100.0,
            },
            "runs": formatted,
        });
        println!("{}", serde_json::to_string_pretty(&payload).unwrap());
        return 0;
    }

    for line in build_logo_lines("●") {
        println!("{}", out.style(&line, &["white", "bold"]));
    }
    let dot = out.style("●", &["accent", "bold"]);
    let title = out.style(&format!("blip v{VERSION}"), &["white", "bold"]);
    let sub = out.style("test history", &["muted"]);
    println!("{}", to_ascii(&format!("{dot} {title} — {sub}")));
    if privacy {
        println!(
            "{}",
            out.style("🔒 PRIVACY MODE ACTIVE (PII redacted)", &["warn", "bold"])
        );
    }

    if all_rows.is_empty() {
        println!(
            "{}",
            out.style(
                &format!("No test history found in {}.", db_path.display()),
                &["muted"]
            )
        );
        return 0;
    }

    let stats_line = format!(
        "{}{}{}{}{}{}{}{}{}",
        out.style(&format!("Runs: {}", all_rows.len()), &["white", "bold"]),
        out.style("  •  ", &["muted"]),
        out.style(&format!("Showing: {}", formatted.len()), &["muted"]),
        out.style("  •  ", &["muted"]),
        out.style(&format!("Avg ↓: {avg_d:.2} Mbps"), &["down", "bold"]),
        out.style("  •  ", &["muted"]),
        out.style(&format!("Avg ↑: {avg_u:.2} Mbps"), &["up", "bold"]),
        out.style("  •  ", &["muted"]),
        out.style(&format!("Peak ↓: {peak_d:.2} Mbps"), &["down"]),
    );
    println!("{stats_line}");
    println!("{}", out.style(&"─".repeat(102), &["muted"]));

    let header = format!(
        "{:>4}  {:<16}  {:>8}  {:>11}  {:>11}  {:>7}  {:<14}  {:<8}  {}",
        "#", "Date & Time", "Ping", "Down", "Up", "Size", "Interface", "VPN", "ISP & Location"
    );
    println!("{}", out.style(&header, &["muted", "bold"]));
    println!("{}", out.style(&"─".repeat(102), &["muted"]));

    for item in &formatted {
        let size_str = format!("{:.0}/{:.0}M", item.down_mb, item.up_mb);
        let iface_str: String = item.iface.chars().take(14).collect();
        let vpn_str: String = item.vpn.chars().take(8).collect();
        let mut isp_loc = format!("{} ({})", item.isp, item.location);
        if isp_loc.chars().count() > 30 {
            let cut: String = isp_loc.chars().take(27).collect();
            isp_loc = format!("{cut}...");
        }
        println!(
            "{}  {}  {}  {}  {}  {}  {}  {}  {}",
            out.style(&format!("{:>4}", item.id), &["muted"]),
            out.style(&format!("{:<16}", item.tested_at), &["white"]),
            out.style(&format!("{:>5.1} ms", item.ping_ms), &["warn"]),
            out.style(
                &format!("{:>6.2} Mbps", item.download_mbps),
                &["down", "bold"]
            ),
            out.style(&format!("{:>6.2} Mbps", item.upload_mbps), &["up", "bold"]),
            out.style(&format!("{size_str:>7}"), &["muted"]),
            out.style(&format!("{iface_str:<14}"), &["accent"]),
            out.style(&format!("{vpn_str:<8}"), &["accent"]),
            out.style(&isp_loc, &["white"]),
        );
    }

    println!("{}", out.style(&"─".repeat(102), &["muted"]));
    println!(
        "{}{}{}",
        out.style("made with ", &["muted"]),
        out.style("♥", &["muted"]),
        out.style(" by picogeeks", &["muted"])
    );
    0
}
