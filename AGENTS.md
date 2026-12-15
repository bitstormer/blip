# AGENTS.md — `blip` (Rust) Terminal Bandwidth & Latency Monitor

## 1. Project Overview & Core Constraints
`blip` is a fast, self-contained Terminal User Interface (TUI) and CLI internet speed test and historical bandwidth monitor written in Rust (rewritten from the original Python implementation).

- **Crate Stack & Minimal Footprint:**
  - CLI: `clap` (derive)
  - TUI: `ratatui` + `crossterm`
  - Network/TLS: `ureq` (with `rustls` + `webpki-roots`, no system OpenSSL dependency)
  - Storage: `rusqlite` with `bundled` SQLite (no system `libsqlite3` dependency)
  - Serialization & Time: `serde`, `serde_json`, `chrono`, `dirs`, `ctrlc`
  - Keep binaries self-contained with zero runtime system library dependencies beyond libc/OS primitives.
- **Modular `src/` Architecture:**
  - `src/main.rs` — CLI entrypoint, config resolution, mode dispatch
  - `src/constants.rs` — Logos, glyphs, Unicode/ASCII translation, `SIZE_PRESETS`, `IATA_CITIES`, sparkline/progress bar renderers, `colo`/interface helpers
  - `src/theme.rs` — 8 built-in 256-color palettes + `no_color` fallback
  - `src/config.rs` — `~/.blip/config.json` (`BLIP_CONFIG`) loader and `CLI > env > config > default` precedence
  - `src/history.rs` — Thread-safe SQLite `HistoryStore` with idempotent migrations
  - `src/engine.rs` — `SpeedTestRunner`, Cloudflare/fallback speed test pipeline, macOS/Linux interface & VPN detection
  - `src/update.rs` — GitHub Releases update checker, `~/.blip/update.json` cache, install channel detection, clipboard/browser helpers
  - `src/doctor.rs` — `--doctor` runtime, terminal, TLS, DNS, endpoint, SQLite, config, and update cache diagnostics
  - `src/cli.rs` — Headless `--cli` (`--simple`, `--csv`, `--json`, `--format`), `--history`, and `--check-update` output
  - `src/tui.rs` — `BlipTuiApp` (`ratatui` + `crossterm` dashboard, modals, and event loop)
  - `src/tests.rs` — Unit tests (`#[cfg(test)]`)
- **Non-Blocking UI & Thread Safety:**
  - All network I/O (`fetch_network_meta`, `run_test`, `check_for_update`) must run in background `std::thread::spawn` threads and communicate via `Arc<Mutex<...>>` or `std::sync::mpsc` channels.
  - Guard all shared UI/telemetry state in `SpeedTestRunner` with `Arc<Mutex<RunnerState>>` and cancellation with `Arc<AtomicBool>`.
  - Guard all SQLite operations in `HistoryStore` with `Arc<Mutex<Connection>>`.
- **Supported Platforms:** All features must work across **macOS and Linux** on both **`x86_64` and `aarch64` (`arm64`)** architectures.
- **TUI & CLI Mode Awareness:** `blip` supports both an interactive TUI and non-TUI CLI modes (`--cli`, `--simple`, `--csv`, `--json`, `--format`, `--history`, `--doctor`, `--check-update`). When adding or modifying a TUI feature, evaluate whether a corresponding CLI option should also be added or updated (keeping `--json`, `--privacy`, `--no-color`, `--no-unicode`, and `--db` consistent where applicable).

---

## 2. Visual Identity & Color System
`blip` uses a high-contrast semantic color palette (256-color indices with `--no-color` / `NO_COLOR` reset fallbacks in `TuiColors::from_theme()`):

| Role | Default 256-Color | Semantic Role |
| :--- | :---: | :--- |
| `accent` | `39` (Electric Sky Blue) | Interface, VPN, Edge Node, borders, active UI accents, signature URL |
| `down` | `42` (Emerald Green) | Download card, download throughput, download sparkline, active download phase |
| `up` | `141` (Soft Violet) | Upload card, upload throughput, upload sparkline, active upload phase |
| `warn` | `214` (Warm Amber) | Latency/Ping card, active ping phase, Privacy Mode alerts, terminal-too-small header, signature heart (`♥`) |
| `muted` | `244` (Slate Gray) | Field labels, inactive bars, secondary metadata, borders/headers |
| `select_fg` / `select_bg` | `255` on `237` | Selected row highlight in `TEST HISTORY` |
| `white` | `255` (Platinum White) | Idle logo, `CONNECTION PROFILE` box border, ISP/Location text |

### Branding & Header Signature
- **Logo:** Compact 5-row ANSI Shadow wordmark (`██╗`, `██║`, `██████╗`, `╚═════╝`) at top-left.
  - Animated status dot (`UNICODE_LOGO_DOTS = ["·", "▪", "■", "▪"]`) replaces `●` while testing.
  - 3-row animated equalizer (`pulse_bars()`) renders beside the logo during active tests (`info_x = margin + 24`, shifting `meta_x` to `info_x + 5`).
- **Creator Signature:** Rendered directly beneath the logo on row 6:
  - `made with ` + `♥` + ` by picogeeks` in `muted`.
  - Do not remove, alter, or relocate this signature unless explicitly instructed.
- **Update Badge:** When a newer release is known, a right-aligned `↑ vX.Y.Z available · [U] upgrade` badge renders on row 6 in `warn | BOLD`. It is skipped when the terminal is too narrow (`width > 30 + badge_len`).

### ASCII Fallback
- **Two logo designs only:** `LOGO_UNICODE` and `LOGO_ASCII` in `src/constants.rs`; `build_logo_lines()` renders both for the TUI and CLI.
- `--no-unicode` (or `BLIP_NO_UNICODE=1`) switches boxes, bars, sparklines, arrows, the wordmark, and decorative glyphs to ASCII. `--unicode` forces Unicode back on.
- `terminal_supports_unicode()` returns `false` when `TERM=dumb`, otherwise `true`.
- `set_unicode()` must run once in `main()` before drawing. `to_ascii()` translates decorative characters when Unicode mode is off.
- Use `glyph("heart")` / `glyph("lock")` / `glyph("theme")` so layout offsets match the active ASCII or Unicode string.

---

## 3. Layout Architecture & Terminal Resizing
All box borders use `BorderType::Rounded` (`╭─╮│╰─╯`) in Unicode mode and `BorderType::Plain` in ASCII mode.

1. **Terminal Dimension Guard (`min_w = 82`, `min_h = 27`):**
   - If `width < 82` or `height < 27`, render a centered readout:
     - `Terminal window too small` (`warn | BOLD`)
     - `Current : {width}x{height}` (`white | BOLD`)
     - `Minimum : 82x27` (`muted`)
   - If `height < 4`, fall back to a single centered line: `Terminal too small: {width}x{height} (min 82x27)`.
2. **Header (6 rows):**
   - Left: 5-row logo + row 6 signature.
   - Center: Optional `🔒 PRIVACY MODE ACTIVE` banner or `v{VERSION} • 🎨 {theme}`, subtitle, `Interface`, `VPN`, `Payload`.
   - Right (when `width >= 94`): 5-line `SPEED TRENDS` box showing `btop`-style 2-samples-per-cell braille sparklines (`↓`/`↑` in Speed mode, `P`/`J` in `[T]` Latency & Jitter mode, and `LIVE TRENDS` while testing), max peaks, `BOLD | REVERSED` cell highlight, and a `▲` cursor synced to `selected_idx`.
3. **Two-Column Profile Split (`h=6`):**
   - Left (`CONNECTION PROFILE`, `white` border): `ISP` (with ASN), `Location`, `Interface` + `LAN` IP, `VPN`.
   - Right (`EDGE & ROUTE`, `accent` border): `Node` (`IATA (City, CC)`), `Server`, `Protocol` (`HTTP/1.1 • TLS 1.3`), `Public IP`.
   - **Rule:** Never display `"None"` or `"N/A"` for `VPN` when inactive — leave the value blank.
4. **Metric Cards (`h=4`):**
   - Three equal-width cards: `LATENCY` (`warn`), `DOWNLOAD (XX MB)` (`down`), `UPLOAD (XX MB)` (`up`).
   - During testing, prefix the active phase's card title with `▸ ` and bold its border.
5. **Progress Bar & Status:**
   - Sub-character precision horizontal bar using eighth-blocks (`H_EIGHTHS`) + `░` track via `render_thick_bar()`.
   - Renders 2 rows tall (`thick_rows = 2`) when `height >= 30`, and 1 row tall when `27 <= height < 30`.
   - Render the percentage (`pct`) only on the bottom row (`r + 1 == thick_rows`).
   - Live status line immediately below with `◉` (testing) or `●` (idle/done).
6. **History Browser:**
   - Summary stats bar (`Runs`, `Avg ↓`, `Avg ↑`, `Peak ↓`).
   - Color-coded columns: `#`, `Date & Time`, `Ping`, `Down`, `Up`, `Size`, `Interface`, `VPN`, `ISP & Location`.
   - Bottom preview bar showing selected run's ISP, Edge Node, Interface, and active VPN.
7. **Detail Modal (`render_detail_modal`):**
   - Triggered via `[Enter]`, centered overlay (`Clear` + `Block`) showing full metadata including Public IP, payload sizes, `[←/↑]` / `[→/↓]` run stepping, and `[P]` Privacy toggle.

---

## 4. Network Engine & Data Schema

### Speed Test Pipeline
- **Payload Presets (`SIZE_PRESETS`):**
  1. `25 MB` (Default): 25 MB download / 10 MB upload
  2. `50 MB`: 50 MB download / 20 MB upload
  3. `100 MB`: 100 MB download / 25 MB upload
- **Primary Target (`speed.cloudflare.com`):**
  - Metadata: `GET /meta` (extracts `asn`, `asOrganization`, `city`, `region`, `country`, `clientIp`, `colo`).
  - Latency: Warmup `GET /__down?bytes=0`, followed by 4 timed requests; record median RTT in ms.
  - Download: Stream `GET /__down?bytes={down_bytes}` in 64 KB chunks with live Mbps updates.
  - Upload: Stream `POST /__up` (`application/octet-stream`) via `UploadStreamReader` in up to 128 KB chunks with live Mbps updates.
- **Automatic Fallback (on HTTP 403 / WAF block):**
  - Metadata via `ipinfo.io/json`; ping and ranged download via `nbg1-speed.hetzner.com/100MB.bin`; upload via `postman-echo.com/post`.

### Interface, VPN & Edge Normalization
- **Interface vs. VPN Decoupling (`detect_local_interface`):**
  - Inspect `/proc/net/route` & `/sys/class/net` (Linux) or `route -n get 1.1.1.1` & `ifconfig` (macOS).
  - Separate physical interfaces (`en*`, `eth*`, `wl*`, `wwan*`) from tunnel interfaces (`VPN_PREFIXES`).
  - Maintain backwards compatibility with older DB rows formatted as `"Wi-Fi (en0) + VPN(utun0)"` via `split_legacy_iface_vpn()`.
- **Edge Node Coercion (`parse_colo_info`):**
  - Cloudflare's `colo` field may arrive as a JSON object, JSON/Python-dict string, or a 3-letter IATA string. Always normalize into `(iata_code, "IATA (City, CC)")` using `iata_city()` as a fallback lookup table.

### SQLite Storage (`~/.blip/history.db`)
- Table `results`: `id`, `tested_at`, `ping_ms`, `download_mbps`, `upload_mbps`, `isp`, `location`, `ip`, `iface`, `vpn`, `down_mb`, `up_mb`, `edge`.
- Any new columns must be added via idempotent `ALTER TABLE` checks in `HistoryStore::init_and_migrate()` so existing user databases upgrade seamlessly.

### Update Check (`~/.blip/update.json`)
- Checks GitHub Releases for the latest stable tag via `/releases/latest` redirect (using `.redirects(0)`), falling back to the REST API.
- Result is cached atomically (`.tmp` + `fs::rename`).
- Default cache TTL is 24h (`BLIP_UPDATE_INTERVAL` overrides it; `BLIP_NO_UPDATE_CHECK=1` or `--no-update-check` disables it; `BLIP_UPDATE_FAKE_LATEST` / `BLIP_UPDATE_FAKE_CHANNEL` are dev-only overrides).
- The app **notifies only** — never downloads or replaces itself. Clipboard/browser helpers (`copy_to_clipboard()`, `open_url()`) fail soft via `std::process::Command`.
- Passive CLI notices read cache only (`network = false`) and write to `stderr` so `--json` stays clean.

### Configuration (`~/.blip/config.json`)
- Optional defaults: `size`, `privacy`, `color`, `unicode`, `db`, `update_interval`, `theme`. `BLIP_CONFIG` overrides the path.
- Precedence: **CLI flag > environment variable > config file > built-in default** (`resolve_settings()`).
- `load_config()` must never panic/error out: unknown or invalid keys are returned as issues, printed on `stderr` by `main()`, and skipped. The same issues feed `--doctor`.
- Tests must never read the live config; pass an explicit temp path.

### Diagnostics (`--doctor`)
- `run_doctor()` prints `[ ok ]` / `[warn]` / `[fail]` / `[skip]` checks (or JSON `{"ok", "checks", "config_issues"}`) and exits `1` if any check fails.
- `--offline` skips DNS and endpoint probes. Doctor must never fetch ISP or public-IP metadata.

---

## 5. Privacy Mode & Keybindings
- **Privacy Mode (`[P]`):** Must redact PII across **all** surfaces (header, profile boxes, history table, selected-run footer, detail modal, CLI logs, and `--json`):
  - ISP → `░░░░░░░░░░░░` / `░░░░░░░░░░░░ (AS░░░░░)`
  - Location → `░░░░░░░░░░░░`
  - Public IP & LAN IP → `░░░.░░░.░░░.░░░`
  - Interface → Keep media type (`Wi-Fi`, `Ethernet`), mask device name as `(░░░)`
  - VPN → `░░░` (only if a VPN was active; otherwise remain blank)
  - Edge Node → `░░░ (░░░░░░░░░░)`
- **Keybindings:**
  - `R`: Start speed test (ignored if already running)
  - `S`: Cycle payload size (`25 MB` → `50 MB` → `100 MB`)
  - `Enter`: Open run details modal (`Esc`, `Enter`, `Q`, `C` to close)
  - `↑` / `↓`: Browse history rows (`←` / `→` also step runs inside modal)
  - `Esc`: Cancel a running test (`SpeedTestRunner::cancel()`); also closes modals
  - `U`: Open the update modal when an update is available, or show status when up-to-date / unavailable
  - `T`: Toggle Trends between Speed (`↓`/`↑`) and Latency & Jitter (`P`/`J`)
  - `C`: Cycle color theme (`THEME_ORDER`)
  - `P`: Toggle Privacy Mode
  - `D`: Delete selected run from SQLite
  - `Q`: Quit application

---

## 6. Verification & Testing Guardrails (For Coding Agents)
- **Never Launch Full TUI in Non-Interactive Shells:** Do **not** execute `cargo run` or `./target/release/blip` without flags in a headless/non-TTY agent subshell—raw mode / alternate screen setup will fail or block waiting on terminal input.
- **Mandatory Build & Test Verification:**
  - Run `cargo test` after any code change and verify zero compiler warnings.
  - Run `cargo build --release` when verifying release artifacts.
  - Smoke-test CLI modes safely using `./target/release/blip --doctor --offline --no-color` and `./target/release/blip --history --json --db /tmp/blip-test.db`.
- **Update Checker & Doctor Tests Must Be Offline:**
  - Unit tests must never hit the network or touch `~/.blip/history.db`, `~/.blip/config.json`, or `~/.blip/update.json`. Always use `tempfile::TempDir` for isolated paths and `--offline` for `run_doctor()`.
- **Cancellation Guardrail:**
  - Cancellation via `cancel_flag` must abort between chunks/reads, never save a partial run, and exit `--cli` with code `130`.
- **Row-Budget Check (`82x27` Minimum):**
  - Ensure that at `height = 27` (`thick_rows = 1`), the vertical layout (`1` top pad + `6` header + `6` profile + `4` cards + `3` progress/status + `1` footer = `21` rows) leaves `>= 6` rows for the `TEST HISTORY` box.
