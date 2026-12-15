use rusqlite::Connection;
use tempfile::TempDir;

use crate::config::{load_config, resolve_settings, CliOverrides};
use crate::constants::{
    build_logo_lines, format_edge_node, parse_colo_info, render_sparkline, render_thick_bar,
    set_unicode, split_legacy_iface_vpn, to_ascii,
};
use crate::doctor::run_doctor;
use crate::history::HistoryStore;
use crate::theme::{next_theme, normalize_theme_name};
use crate::update::{
    is_newer, parse_update_interval, parse_version, remember_update_prompt,
    should_auto_prompt_update, update_badge_text, UpdateInfo,
};

#[test]
fn test_parse_colo_info_variants() {
    let (code, disp) = parse_colo_info(None);
    assert_eq!(code, "--");
    assert_eq!(disp, "Detecting...");

    let json_val: serde_json::Value =
        serde_json::json!({"iata": "hyd", "city": "Hyderabad", "cca2": "in"});
    let (code, disp) = parse_colo_info(Some(&json_val));
    assert_eq!(code, "HYD");
    assert_eq!(disp, "HYD (Hyderabad, IN)");

    let s_val = serde_json::Value::String("SIN".to_string());
    let (code, disp) = parse_colo_info(Some(&s_val));
    assert_eq!(code, "SIN");
    assert_eq!(disp, "SIN (Singapore, SG)");

    assert_eq!(format_edge_node("HYD", true), "░░░ (░░░░░░░░░░)");
}

#[test]
fn test_split_legacy_iface_vpn() {
    let (iface, vpn) = split_legacy_iface_vpn("Wi-Fi (en0) + VPN(utun0)", "");
    assert_eq!(iface, "Wi-Fi (en0)");
    assert_eq!(vpn, "utun0");

    let (iface2, vpn2) = split_legacy_iface_vpn("Ethernet (eth0)", "wg0");
    assert_eq!(iface2, "Ethernet (eth0)");
    assert_eq!(vpn2, "wg0");
}

#[test]
fn test_unicode_and_ascii_rendering() {
    set_unicode(true);
    let bar_u = render_thick_bar(10, 0.5);
    assert_eq!(bar_u.chars().count(), 10);
    assert!(bar_u.contains('█'));

    let spark_u = render_sparkline(&[10.0, 20.0, 30.0, 40.0], Some(40.0), 0.0);
    assert_eq!(spark_u.chars().count(), 2);

    set_unicode(false);
    let bar_a = render_thick_bar(10, 0.5);
    assert_eq!(bar_a, "#####-----");
    assert_eq!(to_ascii("╭─●─♥─🔒─╮"), "+-*-<3-[LOCK]-+");
    let logo_a = build_logo_lines("●");
    assert_eq!(logo_a.len(), 5);
    assert!(logo_a[0].contains('*'));
    set_unicode(true);
}

#[test]
fn test_theme_helpers() {
    assert_eq!(normalize_theme_name("  DRACULA "), "dracula");
    assert_eq!(normalize_theme_name("nonexistent"), "default");
    assert_eq!(next_theme("default"), "catppuccin");
    assert_eq!(next_theme("solarized-light"), "default");
}

#[test]
fn test_config_load_and_resolve() {
    let dir = TempDir::new().unwrap();
    let cfg_path = dir.path().join("config.json");
    std::fs::write(
        &cfg_path,
        r#"{
            "size": 50,
            "privacy": true,
            "color": false,
            "unicode": false,
            "theme": "nord",
            "update_interval": "6h",
            "unknown_key": 123
        }"#,
    )
    .unwrap();

    let (cfg, issues) = load_config(Some(&cfg_path));
    assert_eq!(cfg.size, Some(50));
    assert_eq!(cfg.privacy, Some(true));
    assert_eq!(cfg.color, Some(false));
    assert_eq!(cfg.unicode, Some(false));
    assert_eq!(cfg.theme.as_deref(), Some("nord"));
    assert_eq!(cfg.update_interval.as_deref(), Some("6h"));
    assert_eq!(issues.len(), 1);

    let cli = CliOverrides {
        size: Some(100),
        privacy: Some(false),
        ..Default::default()
    };
    let resolved = resolve_settings(&cli, &cfg);
    assert_eq!(resolved.size, 100);
    assert!(!resolved.privacy);
    assert!(resolved.no_color);
    assert!(!resolved.unicode);
    assert_eq!(resolved.theme, "nord");
}

#[test]
fn test_history_store_crud_and_migration() {
    let dir = TempDir::new().unwrap();
    let db_path = dir.path().join("history.db");

    // Create legacy minimal table first
    {
        let conn = Connection::open(&db_path).unwrap();
        conn.execute(
            "CREATE TABLE results (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                tested_at TEXT NOT NULL,
                ping_ms REAL NOT NULL,
                download_mbps REAL NOT NULL,
                upload_mbps REAL NOT NULL
            )",
            [],
        )
        .unwrap();
    }

    let store = HistoryStore::open(&db_path).unwrap();
    store
        .save(
            12.34,
            150.567,
            45.123,
            "TestISP",
            "Bengaluru, IN",
            "1.2.3.4",
            "Wi-Fi (en0)",
            "",
            25.0,
            10.0,
            "BLR (Bengaluru, IN)",
        )
        .unwrap();

    assert_eq!(store.count().unwrap(), 1);
    let rows = store.fetch_all().unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].ping_ms, 12.3);
    assert_eq!(rows[0].download_mbps, 150.57);
    assert_eq!(rows[0].isp, "TestISP");

    store.delete(rows[0].id).unwrap();
    assert_eq!(store.count().unwrap(), 0);
}

#[test]
fn test_update_version_and_prompt_logic() {
    assert!(parse_version("v0.6.0") > parse_version("v0.6.0-rc1"));
    assert!(is_newer("v0.7.0", "0.6.0"));
    assert!(!is_newer("v0.6.0", "0.6.0"));
    assert_eq!(parse_update_interval(Some("15m")), 900);
    assert_eq!(parse_update_interval(Some("0")), 0);
    assert_eq!(parse_update_interval(Some("bad")), 86400);

    let dir = TempDir::new().unwrap();
    let cache_path = dir.path().join("update.json");
    remember_update_prompt("v0.7.0", false, &cache_path);

    let info = UpdateInfo {
        installed: "0.6.0".to_string(),
        latest: Some("v0.7.0".to_string()),
        url: Some("https://example.com".to_string()),
        update_available: true,
        checked_at: Some(100),
        stale: false,
        cached: true,
        prompted: Some("v0.7.0".to_string()),
        remind: false,
        error: None,
    };
    assert_eq!(
        update_badge_text(Some(&info)),
        "↑ v0.7.0 available · [U] upgrade"
    );
    assert!(!should_auto_prompt_update(
        Some(&info),
        false,
        false,
        false,
        30,
        100
    ));

    let mut info_remind = info.clone();
    info_remind.remind = true;
    assert!(should_auto_prompt_update(
        Some(&info_remind),
        false,
        false,
        false,
        30,
        100
    ));
    assert!(!should_auto_prompt_update(
        Some(&info_remind),
        false,
        true,
        false,
        30,
        100
    ));
}

#[test]
fn test_doctor_offline() {
    let dir = TempDir::new().unwrap();
    let db_path = dir.path().join("history.db");
    let (cfg, issues) = load_config(Some(&dir.path().join("missing.json")));
    let code = run_doctor(&db_path, &cfg, &issues, true, true, true);
    assert_eq!(code, 0);
}

#[test]
fn test_man_page_renders_and_parses() {
    use crate::cli::{render_man_page, CliArgs};
    use crate::constants::VERSION;
    use clap::Parser;

    let args = CliArgs::try_parse_from(["blip", "--man"]).unwrap();
    assert!(args.man);

    let page = render_man_page();
    assert!(!page.contains("@VERSION@"));
    assert!(page.contains(&format!("blip {VERSION}")));
    assert!(page.contains(".SH NAME"));
    assert!(page.contains(".SH OPTIONS"));
    assert!(page.contains(".SH TUI KEYBINDINGS"));
    assert!(page.contains("\\-\\-man"));
    assert!(page.contains("\\-\\-doctor"));
    assert!(page.contains("\\-\\-privacy"));
    assert!(page.contains("\\-\\-cli"));
    assert!(page.contains("\\-\\-simple"));
    assert!(page.contains("\\-\\-csv"));
    assert!(page.contains("\\-\\-format"));
}

#[test]
fn test_cli_format_flags_and_formatters() {
    use crate::cli::{
        format_csv_result, format_simple_result, resolve_cli_format, CliArgs, OutputFormat,
        ProfileFields,
    };
    use clap::Parser;

    assert!(CliArgs::try_parse_from(["blip", "--run"]).is_err());

    let cli = CliArgs::try_parse_from(["blip", "--cli"]).unwrap();
    assert!(cli.cli);
    assert_eq!(resolve_cli_format(&cli), OutputFormat::Pretty);

    let simple = CliArgs::try_parse_from(["blip", "--simple"]).unwrap();
    assert_eq!(resolve_cli_format(&simple), OutputFormat::Simple);

    let csv = CliArgs::try_parse_from(["blip", "--csv"]).unwrap();
    assert_eq!(resolve_cli_format(&csv), OutputFormat::Csv);

    let json = CliArgs::try_parse_from(["blip", "--json"]).unwrap();
    assert_eq!(resolve_cli_format(&json), OutputFormat::Json);

    let fmt = CliArgs::try_parse_from(["blip", "--cli", "--format", "csv"]).unwrap();
    assert_eq!(resolve_cli_format(&fmt), OutputFormat::Csv);

    assert_eq!(
        format_simple_result(14.23, 245.678, 89.1),
        "Ping: 14.2 ms\nDownload: 245.68 Mbps\nUpload: 89.10 Mbps"
    );

    let profile = ProfileFields {
        isp: "Acme \"Fiber\" ISP".to_string(),
        location: "City, CC".to_string(),
        ip: "203.0.113.10".to_string(),
        lan_ip: "192.0.2.20".to_string(),
        iface: "Wi-Fi (en0)".to_string(),
        vpn: String::new(),
        edge: "DEL (New Delhi, IN)".to_string(),
        server: "speed.cloudflare.com".to_string(),
        protocol: "HTTP/1.1".to_string(),
    };
    let csv_out = format_csv_result("2026-12-16 02:20", 14.2, 245.67, 89.12, 25.0, 10.0, &profile);
    let lines: Vec<&str> = csv_out.lines().collect();
    assert_eq!(lines.len(), 2);
    assert!(lines[0].starts_with("tested_at,ping_ms,download_mbps,upload_mbps"));
    assert!(lines[1].contains("\"Acme \"\"Fiber\"\" ISP\",\"City, CC\""));
}
