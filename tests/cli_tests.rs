use rusqlite::Connection;
use tempfile::TempDir;

#[test]
fn test_cli_subprocess_modes() {
    let bin = env!("CARGO_BIN_EXE_blip");
    let dir = TempDir::new().unwrap();
    let db_path = dir.path().join("cli_test.db");

    {
        let conn = Connection::open(&db_path).unwrap();
        conn.execute_batch(
            "CREATE TABLE results (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                tested_at TEXT NOT NULL,
                ping_ms REAL NOT NULL,
                download_mbps REAL NOT NULL,
                upload_mbps REAL NOT NULL,
                isp TEXT DEFAULT 'Unknown',
                location TEXT DEFAULT 'Unknown',
                ip TEXT DEFAULT '',
                iface TEXT DEFAULT 'Unknown',
                vpn TEXT DEFAULT '',
                down_mb REAL DEFAULT 25.0,
                up_mb REAL DEFAULT 10.0,
                edge TEXT DEFAULT '--'
            );
            INSERT INTO results (tested_at, ping_ms, download_mbps, upload_mbps, isp, location, ip, iface, vpn, down_mb, up_mb, edge)
            VALUES ('2026-12-15 12:00', 15.0, 100.0, 50.0, 'AcmeISP', 'City, CC', '198.51.100.1', 'Wi-Fi (en0)', 'wg0', 25.0, 10.0, 'BLR (Bengaluru, IN)');",
        )
        .unwrap();
    }

    let out = std::process::Command::new(bin)
        .arg("--version")
        .output()
        .unwrap();
    assert!(out.status.success());
    let ver = String::from_utf8_lossy(&out.stdout);
    assert!(ver.contains("blip"));

    let out = std::process::Command::new(bin)
        .args(["--doctor", "--offline", "--json", "--db"])
        .arg(&db_path)
        .env_remove("BLIP_CONFIG")
        .output()
        .unwrap();
    assert!(out.status.success());
    let doc: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(doc["ok"], true);

    let out = std::process::Command::new(bin)
        .args(["--history", "0", "--json", "--privacy", "--db"])
        .arg(&db_path)
        .output()
        .unwrap();
    assert!(out.status.success());
    let hist: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(hist["ok"], true);
    assert_eq!(hist["total_runs"], 1);
    assert_eq!(hist["privacy_mode"], true);
    assert_eq!(hist["runs"][0]["ip"], "░░░.░░░.░░░.░░░");
    assert_eq!(hist["runs"][0]["vpn"], "░░░");

    let out = std::process::Command::new(bin)
        .args(["--history", "--no-unicode", "--no-color", "--db"])
        .arg(&db_path)
        .output()
        .unwrap();
    assert!(out.status.success());
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(text.is_ascii(), "expected pure ASCII output, got: {text}");
}
