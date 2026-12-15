use std::collections::HashSet;
use std::path::Path;
use std::sync::{Arc, Mutex};

use chrono::Local;
use rusqlite::{params, Connection};

#[derive(Debug, Clone)]
pub struct HistoryRow {
    pub id: i64,
    pub tested_at: String,
    pub ping_ms: f64,
    pub download_mbps: f64,
    pub upload_mbps: f64,
    pub isp: String,
    pub location: String,
    pub ip: String,
    pub iface: String,
    pub vpn: String,
    pub down_mb: f64,
    pub up_mb: f64,
    pub edge: String,
}

#[derive(Clone)]
pub struct HistoryStore {
    conn: Arc<Mutex<Connection>>,
}

impl HistoryStore {
    pub fn open(db_path: impl AsRef<Path>) -> rusqlite::Result<Self> {
        let path = db_path.as_ref().to_path_buf();
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let conn = Connection::open(&path)?;
        let store = Self {
            conn: Arc::new(Mutex::new(conn)),
        };
        store.init_and_migrate()?;
        Ok(store)
    }

    fn init_and_migrate(&self) -> rusqlite::Result<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS results (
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
            );",
        )?;

        let mut existing = HashSet::new();
        {
            let mut stmt = conn.prepare("PRAGMA table_info(results)")?;
            let rows = stmt.query_map([], |row| row.get::<_, String>(1))?;
            for col in rows.flatten() {
                existing.insert(col);
            }
        }

        let migrations = [
            (
                "isp",
                "ALTER TABLE results ADD COLUMN isp TEXT DEFAULT 'Unknown'",
            ),
            (
                "location",
                "ALTER TABLE results ADD COLUMN location TEXT DEFAULT 'Unknown'",
            ),
            ("ip", "ALTER TABLE results ADD COLUMN ip TEXT DEFAULT ''"),
            (
                "iface",
                "ALTER TABLE results ADD COLUMN iface TEXT DEFAULT 'Unknown'",
            ),
            ("vpn", "ALTER TABLE results ADD COLUMN vpn TEXT DEFAULT ''"),
            (
                "down_mb",
                "ALTER TABLE results ADD COLUMN down_mb REAL DEFAULT 25.0",
            ),
            (
                "up_mb",
                "ALTER TABLE results ADD COLUMN up_mb REAL DEFAULT 10.0",
            ),
            (
                "edge",
                "ALTER TABLE results ADD COLUMN edge TEXT DEFAULT '--'",
            ),
        ];

        for (col, ddl) in migrations {
            if !existing.contains(col) {
                conn.execute(ddl, [])?;
            }
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    pub fn save(
        &self,
        ping_ms: f64,
        down_mbps: f64,
        up_mbps: f64,
        isp: &str,
        location: &str,
        ip: &str,
        iface: &str,
        vpn: &str,
        down_mb: f64,
        up_mb: f64,
        edge: &str,
    ) -> rusqlite::Result<()> {
        let tested_at = Local::now().format("%Y-%m-%d %H:%M").to_string();
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO results (
                tested_at, ping_ms, download_mbps, upload_mbps,
                isp, location, ip, iface, vpn, down_mb, up_mb, edge
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
            params![
                tested_at,
                (ping_ms * 10.0).round() / 10.0,
                (down_mbps * 100.0).round() / 100.0,
                (up_mbps * 100.0).round() / 100.0,
                if isp.is_empty() { "Unknown" } else { isp },
                if location.is_empty() {
                    "Unknown"
                } else {
                    location
                },
                ip,
                if iface.is_empty() { "Unknown" } else { iface },
                vpn,
                (down_mb * 10.0).round() / 10.0,
                (up_mb * 10.0).round() / 10.0,
                if edge.is_empty() { "--" } else { edge },
            ],
        )?;
        Ok(())
    }

    pub fn fetch_all(&self) -> rusqlite::Result<Vec<HistoryRow>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT id, tested_at, ping_ms, download_mbps, upload_mbps,
                    COALESCE(isp, 'Unknown'), COALESCE(location, 'Unknown'),
                    COALESCE(ip, ''), COALESCE(iface, 'Unknown'),
                    COALESCE(vpn, ''), COALESCE(down_mb, 25.0),
                    COALESCE(up_mb, 10.0), COALESCE(edge, '--')
             FROM results
             ORDER BY id DESC",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok(HistoryRow {
                id: row.get(0)?,
                tested_at: row.get(1)?,
                ping_ms: row.get(2)?,
                download_mbps: row.get(3)?,
                upload_mbps: row.get(4)?,
                isp: row.get(5)?,
                location: row.get(6)?,
                ip: row.get(7)?,
                iface: row.get(8)?,
                vpn: row.get(9)?,
                down_mb: row.get(10)?,
                up_mb: row.get(11)?,
                edge: row.get(12)?,
            })
        })?;
        rows.collect()
    }

    pub fn delete(&self, row_id: i64) -> rusqlite::Result<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute("DELETE FROM results WHERE id = ?1", params![row_id])?;
        Ok(())
    }

    pub fn count(&self) -> rusqlite::Result<usize> {
        let conn = self.conn.lock().unwrap();
        let count: i64 = conn.query_row("SELECT COUNT(*) FROM results", [], |r| r.get(0))?;
        Ok(count.max(0) as usize)
    }
}
