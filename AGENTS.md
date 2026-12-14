# AGENTS.md — `blip` Terminal Bandwidth & Latency Monitor

## 1. Project Overview & Core Constraints
`blip` is a zero-dependency Terminal User Interface (TUI) internet speed test and historical bandwidth monitor written in Python.

- **Strict Zero-Dependency Rule:** Use **only** the Python 3 standard library (`curses`, `http.client`, `json`, `sqlite3`, `ssl`, `subprocess`, `threading`, `socket`, `ast`, `re`, `os`, `platform`, `time`, `datetime`, `pathlib`). Never add `pip` packages (`requests`, `rich`, `textual`, `psutil`, etc.).
- **Single-File Architecture:** Keep the application self-contained in `blip.py` so it can be run directly (`python3 blip.py`) or packaged cleanly as a standalone script.
- **Non-Blocking UI & Thread Safety:**
  - All network I/O (`_fetch_network_meta`, `run_speed_test_worker`) must run in daemon threads.
  - Guard all shared UI/telemetry attributes with `self.state_lock` (`threading.Lock`).
  - Guard all SQLite operations in `HistoryStore` with `self.lock` (`threading.Lock`) and `check_same_thread=False`.
- **Fast Escape Key Handling:** Set `os.environ.setdefault("ESCDELAY", "25")` before `curses.wrapper(...)` so `[Esc]` closes modals immediately without terminal delay.
- **Supported Platforms & Packaging:** All features must work across **macOS and Linux** on both **`x86_64` and `arm64`** architectures—both when run directly (`python3 blip.py`) and when packaged as a standalone PyInstaller binary.
- **TUI & CLI Mode Awareness:** `blip` supports both an interactive TUI and non-TUI CLI modes (`--run`, `--history`, `--json`). When adding or modifying a TUI feature, evaluate whether a corresponding CLI option should also be added or updated (keeping `--json`, `--privacy`, `--no-color`, and `--db` consistent where applicable). Some interactive actions (such as deleting runs with `[D]`) are intentionally TUI-exclusive, so consider CLI parity deliberately rather than assuming every TUI action requires a CLI flag.

---

## 2. Visual Identity & Color System
`blip` uses a high-contrast semantic color palette (256-color indices with automatic 16-color ANSI fallbacks in `_setup_colors()`):

| Constant | 256-Color | Fallback | Semantic Role |
| :--- | :---: | :---: | :--- |
| `C_ACCENT` | `39` (Electric Sky Blue) | `COLOR_CYAN` | Interface, VPN, Edge Node, borders, active UI accents, signature URL |
| `C_DOWN` | `42` (Emerald Green) | `COLOR_GREEN` | Download card, download throughput, download sparkline, active download phase |
| `C_UP` | `141` (Soft Violet) | `COLOR_MAGENTA` | Upload card, upload throughput, upload sparkline, active upload phase |
| `C_WARN` | `214` (Warm Amber) | `COLOR_YELLOW` | Latency/Ping card, active ping phase, Privacy Mode alerts, terminal-too-small header, signature heart (`♥`) |
| `C_MUTED` | `244` (Slate Gray) | `COLOR_WHITE` | Field labels, inactive bars, secondary metadata, borders/headers |
| `C_SELECT` | `255` on `237` | `BLACK` on `CYAN` | Selected row highlight in `TEST HISTORY` |
| `C_WHITE` | `255` (Platinum White) | `COLOR_WHITE` | Idle logo, `CONNECTION PROFILE` box border, ISP/Location text |

### Branding & Header Signature
- **Logo:** Compact 5-row ANSI Shadow wordmark (`██╗`, `██║`, `██████╗`, `╚═════╝`) at `(y=1..5, x=margin)`.
  - Animated status dot (`LOGO_DOTS = ("·", "▪", "■", "▪")`) replaces `●` while testing.
  - 3-row animated equalizer (`PULSE_BARS`) renders beside the logo during active tests.
- **Creator Signature:** Rendered directly beneath the logo on `y=6, x=margin`:
  - `made with ` (`C_MUTED`) + `♥` (`C_WARN | A_BOLD`) + ` by ` (`C_MUTED`) + `picogeeks.com` (`C_ACCENT`).
  - Do not remove, alter, or relocate this signature unless explicitly instructed.
- **Update Badge:** When a newer release is known, a right-aligned `↑ vX.Y.Z available · [U] upgrade` badge renders on `y=6` in `C_WARN | A_BOLD`. It is skipped when the terminal is too narrow. It never overlaps the signature; keep the `margin + 30` guard.

### ASCII Fallback
- **Two logo designs only.** `LOGO_UNICODE` and `LOGO_ASCII` in `blip.py` are the single authoring source; `build_logo_lines()` renders both for the TUI, `--run`, and `--history`. Do not add another logo or a second fallback art. `scripts/sync_install_logo.py` generates the installer banner from these same constants, and CI runs it with `--check`; never hand-edit the generated block in `install.sh`.
- `--no-unicode` (or `BLIP_NO_UNICODE=1`) switches boxes, bars, sparklines, arrows, the wordmark, and decorative glyphs to ASCII. `--unicode` forces Unicode back on. `install.sh` accepts the same two flags and env var.
- Without an explicit flag/config value, `terminal_supports_unicode()` chooses: `TERM=dumb` → ASCII; stdout encoding cannot encode the block glyphs → ASCII; otherwise → Unicode. Do not reintroduce locale guessing (`LANG=C` alone must not force ASCII).
- `set_unicode()` must run once in `main()` before drawing; it updates `LOGO_DOTS`, `PULSE_BARS`, and `SPARK_BARS`. `put()` and `CliPrinter.style()` translate decorative characters through `to_ascii()`.
- When a glyph's width feeds layout math (heart, lock), use `g("heart")` / `g("lock")` so offsets are computed from the actual ASCII or Unicode string. Do not hard-code signature offsets.
- Keep the ASCII wordmark at ≤22 columns so `info_x = margin + 24` remains valid.

---

## 3. Layout Architecture & Terminal Resizing
All box borders use rounded Unicode box-drawing characters (`╭─╮│╰─╯`) via `draw_box()`.

1. **Terminal Dimension Guard (`min_w = 82`, `min_h = 27`):**
   - If `max_x < 82` or `max_y < 27`, render a `btop`-style centered readout:
     - `Terminal size too small:` (`C_WARN | A_BOLD`)
     - `Width = {max_x}  Height = {max_y}` (dimensions colored `C_DOWN | A_BOLD` when >= minimum, `C_WARN | A_BOLD` when below)
     - `Needed for current config:` (`C_MUTED`)
     - `Width = 82  Height = 27` (`C_ACCENT | A_BOLD`)
     - `Press [q] to quit` (`C_MUTED`)
   - If `max_y < 7` or `max_x < 34` (e.g., extreme `tmux` split), fall back to a single centered line: `Terminal too small: {max_x}x{max_y} (min 82x27)`.
   - Drain burst `curses.KEY_RESIZE` events in `_handle_resize()` and call `curses.update_lines_cols()` to prevent `tmux` pane-zoom artifacts.
2. **Header (`y=1..6`):**
   - Left: 5-row logo + row 6 signature.
   - Center: Optional `🔒 PRIVACY MODE ACTIVE` banner (`y=1`), subtitle (`y=2`), `Interface` (`y=3`), `VPN` (`y=4`), `Payload` (`y=5`).
   - Right (when `max_x >= 98`): 5-line `SPEED TRENDS` box (`y=1..5`) showing `btop`-style 2-samples-per-cell braille sparklines (`↓`/`↑` in Speed mode, `P`/`J` in `[T]` Latency & Jitter mode, and `LIVE TRENDS` while testing), max peaks, and a `▲` cursor synced to `self.selected_idx`.
3. **Option A Two-Column Profile Split (`y=7..12`, `h=6`):**
   - Left (`CONNECTION PROFILE`, `C_WHITE` border): `ISP` (with ASN), `Location`, `Interface` + `LAN` IP, `VPN`.
   - Right (`EDGE & ROUTE`, `C_ACCENT` border): `Node` (`IATA (City, CC)`), `Server`, `Protocol` (`HTTP/1.1 • TLS 1.3`), `Public IP`.
   - **Rule:** Never display `"None"` or `"N/A"` for `VPN` when inactive — leave the value blank.
4. **Metric Cards (`y=13..16`, `h=4`):**
   - Three equal-width cards: `LATENCY` (`C_WARN`), `DOWNLOAD (XX MB)` (`C_DOWN`), `UPLOAD (XX MB)` (`C_UP`).
   - During testing, prefix the active phase's card title with `▸ ` and bold its border.
5. **Progress Bar & Status (`y=17..19`):**
   - Sub-character precision horizontal bar using eighth-blocks (`H_EIGHTHS = (" ", "▏", "▎", "▍", "▌", "▋", "▊", "▉", "█")`) + `░` track.
   - Renders 2 rows tall (`thick_rows = 2`) when `max_y >= 30`, and 1 row tall when `27 <= max_y < 30`.
   - Live status line immediately below with `◉` (testing) or `●` (idle/done).
6. **History Browser (`y=hist_y .. max_y - 3`):**
   - Summary stats bar (`Runs`, `Avg ↓`, `Avg ↑`, `Peak ↓`).
   - Color-coded columns: `#`, `Date & Time`, `Ping`, `Down`, `Up`, `Size ↓/↑`, `Interface`, `VPN`, `ISP & Location`.
   - Bottom preview bar showing selected run's ISP, Edge Node, Interface, and active VPN.
7. **Detail Modal (`_draw_detail_modal`):**
   - Triggered via `[Enter]`, centered overlay (`fill_bg=True`) showing full metadata including Public IP, payload sizes, and `[←/↑]` / `[→/↓]` run stepping.

---

## 4. Network Engine & Data Schema

### Speed Test Pipeline
- **Payload Presets (`SIZE_PRESETS`):**
  1. `25 MB` (Default): 25 MB download / 10 MB upload
  2. `50 MB`: 50 MB download / 20 MB upload
  3. `100 MB`: 100 MB download / 25 MB upload
- **Primary Target (`speed.cloudflare.com`):**
  - Metadata: `GET /meta` (extracts `asn`, `asOrganization`, `city`, `region`, `country`, `clientIp`, `colo`, and negotiated TLS version).
  - Latency: Warmup `GET /__down?bytes=0`, followed by 4 timed requests; record median RTT in ms.
  - Download: Stream `GET /__down?bytes={down_bytes}` in 64 KB chunks with live Mbps updates.
  - Upload: Stream `POST /__up` (`application/octet-stream`) in 128 KB chunks with live Mbps updates.
- **Automatic Fallback (on HTTP 403 / WAF block):**
  - Metadata via `ipinfo.io/json`; ping and ranged download via `nbg1-speed.hetzner.com/100MB.bin`; upload via `postman-echo.com/post`.

### Interface, VPN & Edge Normalization
- **Interface vs. VPN Decoupling (`_detect_local_interface`):**
  - Inspect `/proc/net/route` & `/sys/class/net` (Linux) or `route -n get 1.1.1.1` & `ifconfig` (macOS).
  - Separate physical interfaces (`en*`, `eth*`, `wl*`, `wwan*`) from tunnel interfaces (`VPN_PREFIXES`: `utun`, `tun`, `tap`, `wg`, `tailscale`, `ppp`, `ipsec`, `zt`, `nordlynx`, `proton`, `mullvad`).
  - Maintain backwards compatibility with older DB rows formatted as `"Wi-Fi (en0) + VPN(utun0)"` via `_split_legacy_iface_vpn()`.
- **Edge Node Coercion (`parse_colo_info`):**
  - Cloudflare's `colo` field may arrive as a `dict`, a JSON string, a Python literal dict string, or a 3-letter IATA string. Always normalize into `(iata_code, "IATA (City, CC)")` using `IATA_CITIES` as a fallback lookup table.

### SQLite Storage (`~/.blip/history.db`)
- Table `results`: `id`, `tested_at`, `ping_ms`, `download_mbps`, `upload_mbps`, `isp`, `location`, `ip`, `iface`, `vpn`, `down_mb`, `up_mb`, `edge`.
- Any new columns must be added via idempotent `ALTER TABLE` checks in `HistoryStore._init_and_migrate()` so existing user databases upgrade seamlessly.

### Update Check (`~/.blip/update.json`)
- `blip` checks GitHub Releases for the latest stable tag via the
  `/releases/latest` redirect (the REST API is only a fallback, to avoid its
  unauthenticated rate limit). Result is cached as
  `{"checked_at", "latest", "url"}`, written atomically (`tmp` + `os.replace`).
  Optional `prompted` (last version auto-shown) and `remind` (one-shot opt-in)
  keys track popup state; both are carried forward only while they still match
  `latest`. Legacy `dismissed` is read as `prompted`.
- Default cache TTL is 24h. `BLIP_UPDATE_INTERVAL` overrides it (`30s`, `15m`,
  `24h`, `7d`, or raw seconds; `0` = every launch). `BLIP_NO_UPDATE_CHECK=1` or
  `--no-update-check` disables it. `BLIP_UPDATE_FAKE_LATEST` /
  `BLIP_UPDATE_FAKE_CHANNEL` are dev-only overrides that bypass the cache.
- The TUI opens the update popup automatically **once** when a newer release is
  first detected (`should_auto_prompt_update()` gates on test/modal state,
  `prompted`/`remind`, and terminal size; it is deferred, never shown mid-test).
  After showing, it stays quiet on later launches unless the user pressed `R`
  (remind me): that schedules one more popup on the next launch and is then
  consumed. Badge and `U` remain available. Popup keys: `C` copies the upgrade
  command (`copy_to_clipboard()`), `R` opts into the next reminder, `Esc` closes.
  `SHOW_RELEASE_NOTES` (default `False`, `BLIP_RELEASE_NOTES=1` to test) gates a
  `Enter` "Release notes" button and its URL block; when off, `Enter` closes and
  neither the button nor the URL is rendered.
- The clean-state writer is `remember_update_prompt(version, remind=...)`; do not
  reintroduce a mute-by-default path.
- The app **notifies only**. It never downloads or replaces itself; the popup
  and `--check-update` print the upgrade command for the detected channel
  (`detect_install_channel()` → `upgrade_command()`). `--check-update --copy`
  (bare `-c`/`--copy` implies the check) copies that command; `--json` stays
  valid and gains a `copied` field only when `--copy` is passed.
- Clipboard and browser helpers use `subprocess` only (no new imports) and fail
  soft: `copy_to_clipboard()` tries `pbcopy`/`wl-copy`/`xclip`/`xsel`, and
  `open_url()` uses `open`/`xdg-open`.
- Passive CLI notices read the cache only (`check_for_update(network=False)`)
  and go to stderr, so `--json` output stays machine-clean.
- Automatic checks are skipped for `source` installs (`auto_update_check_enabled()`)
  so development and demo recordings stay quiet; `--check-update` still works.

### Configuration (`~/.blip/config.json`)
- Optional defaults: `size`, `privacy`, `color`, `unicode`, `db`, `update_interval`, `theme`.
  `BLIP_CONFIG` overrides the path.
- Precedence is **CLI flag > environment variable > config file > built-in default**
  (`resolve_settings()`). Add explicit opposites (`--no-privacy`, `--color`,
  `--unicode`) when a boolean needs to be overridden per run.
- `load_config()` must never raise: unknown or invalid keys are returned as
  issues, printed on stderr by `main()`, and skipped. The same issues feed
  `--doctor`.
- Config `update_interval` is exported as `BLIP_UPDATE_INTERVAL` only when the
  environment does not already set it, preserving env > config.
- Tests must never read the live config; pass an explicit path or set
  `BLIP_CONFIG` to a temp file.

### Diagnostics (`--doctor`)
- `run_doctor()` prints `[ ok ]` / `[warn]` / `[fail]` / `[skip]` checks (or a
  JSON `{"ok", "checks", "config_issues"}` object) and exits `1` if any check
  fails.
- Checks cover Python, platform/install channel, TTY + terminfo, Unicode mode,
  TLS roots, DNS, the speed-test endpoint, SQLite integrity, config issues, and
  the update cache. `--offline` skips DNS and endpoint probes.
- Doctor must never fetch ISP or public-IP metadata. Keep it a connectivity and
  runtime check, not a speed test.
- Tests must use `--offline` or temp paths; no network.

---

## 5. Privacy Mode & Keybindings
- **Privacy Mode (`[P]`):** Must redact PII across **all** surfaces (header boxes, history table, selected-run footer, and detail modal):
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
  - `Esc`: Cancel a running test (`SpeedTestRunner.cancel()`); also closes modals
  - `U`: Open the update modal (or report "up to date" / "check unavailable"). The modal auto-opens once per version; inside it `C` copies the upgrade command, `R` schedules one more reminder on the next launch, `Esc` closes, and `Enter` opens release notes only when `SHOW_RELEASE_NOTES`/`BLIP_RELEASE_NOTES` is enabled.
  - `T`: Toggle Trends between Speed (`↓`/`↑`) and Latency & Jitter (`P`/`J`)
  - `C`: Cycle color theme (`THEMES`)
  - `P`: Toggle Privacy Mode
  - `D`: Delete selected run from SQLite
  - `Q`: Quit application

---

## 6. Verification & Testing Guardrails (For Coding Agents)
- **Never Launch Full TUI in Non-Interactive Shells:** Do **not** execute `python3 blip.py` directly in a headless/non-TTY agent subshell—`curses.wrapper()` will either fail with `setupterm: could not find terminal` or block indefinitely waiting on `getch()`.
- **Mandatory Syntax & Logic Verification:**
  - Always run `python3 -m py_compile blip.py` after any edit.
  - After changing logo templates or `install.sh` branding, run `python3 scripts/sync_install_logo.py --check`.
  - Test pure functions and helpers (`parse_colo_info`, `format_edge_node`, `HistoryStore`, `_render_thick_bar`, `split_legacy_iface_vpn`, `_detect_local_interface`) via `python3 -c "..."` imports, and verify CLI modes (`--history`, `--json`) against an isolated temp DB when touched.
- **Update Checker Tests Must Be Offline:**
  - `tests/test_update.py` must never hit the network or write `~/.blip/update.json`. Pass an isolated `cache_path` (temp dir) and stub `blip.http.client.HTTPSConnection` for fetch tests. Run `python3 -m unittest discover -s tests`.
  - Never make `blip` download or execute an installer to upgrade itself; the popup, `--check-update`, and `--copy` only show or copy the channel-appropriate command. Clipboard/browser helpers must be mocked in tests (no real clipboard or browser).
- **Test Suite Layout & Isolation:**
  - `tests/test_helpers.py` (glyphs, bars, colo/IATA, interface parsing), `tests/test_config.py` (load + precedence), `tests/test_history.py` (temp SQLite + migrations), `tests/test_cli.py` (subprocess smoke with temp DB), `tests/test_installer.py` (installer logo/flags with fake `uname`), and `tests/test_update.py`.
  - Every test must use a temp DB/config (`BLIP_CONFIG`, `--db`, or explicit paths) and must not touch `~/.blip/history.db`, `~/.blip/config.json`, or the live update cache.
  - The CLI subprocess tests clear `BLIP_*`/`NO_COLOR` from the inherited environment before running.
- **ASCII & Cancellation Guardrails:**
  - Verify `--no-unicode` by rendering the full TUI at `82x27` with a fake screen (or unit-testing `to_ascii`/`build_logo_lines`/`render_thick_bar`); the rendered cells must be pure ASCII.
  - Cancellation must raise `TestCancelled` between chunks, never save a partial run, and exit `--run` with code `130`. Do not leave a blocked worker after cancellation.
- **Protect Live User History (`~/.blip/history.db`):**
  - Never instantiate `HistoryStore()` with default arguments during automated tests. Always pass an isolated temporary path (e.g., `HistoryStore(Path("/tmp/blip_test.db"))`) and clean up temporary files afterward.
  - **Demo recording must never touch live history:** `assets/demo-tui.tape` must always pass `--db assets/demo.db`. The TUI recording performs a *real* speed test that saves a real result row. Seed via `python3 assets/seed_demo_db.py assets/demo.db`, and never point that script at `~/.blip/history.db`.
- **Row-Budget Check (`82x27` Minimum):**
  - After any vertical layout change, verify mathematically that at `max_y = 27` (`thick_rows = 1`), `hist_y` leaves `hist_h = max_y - hist_y - 2 >= 7` so at least 2 history rows remain visible above the footer.
- **Safe Curses Drawing:**
  - Route all terminal writes through `self.put(y, x, text, attr, max_w)` so out-of-bounds writes are safely clipped and never raise `curses.error`.
  - Preserve exact column alignment when adding fields to `CONNECTION PROFILE`, `EDGE & ROUTE`, `_draw_detail_modal`, or the `TEST HISTORY` table.

---

## 7. README Demo Assets (`assets/`)
The top-level `README.md` embeds two GIFs generated with [VHS](https://github.com/charmbracelet/vhs):

| Asset | Role |
| :--- | :--- |
| `assets/demo-tui.gif` | Interactive TUI recording (live test + detail modal) |
| `assets/demo-cli.gif` | Headless CLI recording (`--run`) |
| `assets/demo-tui.tape` / `assets/demo-cli.tape` | VHS scripts that produce them |
| `assets/seed_demo_db.py` | Seeds `assets/demo.db` with fake runs for the history table & sparklines |
| `assets/record.sh` | Single-command regeneration (seed → record both tapes) |

- **Re-record after** any change to TUI layout, CLI output format, color palette, footer keybindings, or branding/signature. Stale GIFs misrepresent the app; run `./assets/record.sh`. See `assets/README.md` for tape details.
- **Dev-only tooling:** VHS/`ttyd`/`ffmpeg` are recording dependencies only. The zero-dependency rule governs `blip.py` runtime imports—never import from `assets/`, and never let `vhs` become a runtime requirement.
- **Keep recordings in Privacy Mode:** both tapes pass `--privacy` so ISP, location, IPs, interface, VPN, and edge node stay redacted.
- **Respect the size floor:** changing a tape's `FontSize`/`Width`/`Height` requires re-verifying the `82x27` minimum with `stty size` inside a probe tape.
- **Never commit** `assets/demo.db` (covered by `*.db` in `.gitignore`); it is regenerated throwaway state.

---

## 8. Release & Packaging
- **Binaries live in GitHub Releases, never in git:** `build/`, `dist/`, and `*.spec` are gitignored. A tag push triggers `.github/workflows/release.yml`, which builds and attaches the assets.
- **Public repository requirement:** Release assets and `install.sh` are fetched without authentication. Keep the repository public; a private repo makes the installer and the `verify-release` jobs fail.
- **Tag/version contract:** The release tag must match `VERSION` in `blip.py` (prerelease suffixes such as `-rc1` are stripped before comparison). See [`docs/RELEASING.md`](docs/RELEASING.md) for the full checklist.
- **Supported artifacts:** `blip-macos-arm64`, `blip-macos-x86_64`, `blip-linux-aarch64`, `blip-linux-x86_64`, plus `SHA256SUMS` and `install.sh`. Windows, 32-bit Linux, `armv7`, and musl-native builds are intentionally unsupported.
- **Linux glibc floor:** Build Linux binaries with the pinned `python-build-standalone` release in `scripts/build_linux_binary.sh`; do not switch to the official manylinux images, whose CPython is statically linked and unsuitable for PyInstaller.
- **macOS signing:** PyInstaller ad-hoc signs the binaries. The installer strips `com.apple.quarantine`; notarization is a future optional step.
- **Installer constraints:** `install.sh` must stay bash 3.2 compatible (macOS default), verify `SHA256SUMS`, support `BLIP_VERSION`/`BLIP_INSTALL_DIR`, and never require `sudo`.
- **Zero-dependency rule:** PyInstaller, `build`, and `twine` are build-time-only tools. Never add them as runtime imports. CI enforces stdlib-only imports via `scripts/check_stdlib_only.py`.
- **PyPI publishing:** Stable tags publish `blip-speedtest` (console command `blip`) through PyPI Trusted Publishing (OIDC) in the `publish-pypi` job, using the `pypi` environment. No API token is stored. Prerelease tags skip this job, and the job verifies the published package by installing it into a fresh virtual environment.
- **README on PyPI:** The package long description is `README.md`. Keep images and documentation links absolute so they resolve on PyPI as well as on GitHub.
- **Package name:** The PyPI distribution is `blip-speedtest` (the console command remains `blip`); the plain `blip` name is already taken on PyPI.
- **Keep docs in sync:** Any change to asset names, supported platforms, build flags, or installer behavior must update `README.md`, `docs/RELEASING.md`, and this section.

