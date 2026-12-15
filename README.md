```text
██╗     ██╗ ●
██║     ██║██╗██████╗
██████╗ ██║██║██╔══██╗
██████╔╝██║██║██████╔╝
╚═════╝ ╚═╝╚═╝██╔═══╝
made with ♥ by picogeeks
```

# blip

**A fast, lightweight internet speed test TUI + CLI for your terminal.**

[![CI](https://github.com/picogeeks/blip/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/picogeeks/blip/actions/workflows/ci.yml) [![Latest release](https://img.shields.io/github/v/release/picogeeks/blip?color=00afff&label=release)](https://github.com/picogeeks/blip/releases/latest) [![MIT license](https://img.shields.io/badge/license-MIT-00d787)](https://github.com/picogeeks/blip/blob/main/LICENSE) ![macOS and Linux](https://img.shields.io/badge/platform-macOS%20%7C%20Linux-00afff) ![Rust](https://img.shields.io/badge/rust-2021-af87ff)

![blip interactive TUI demo](assets/demo-tui.gif)

Install the native binary (macOS / Linux):

```bash
curl -fsSL https://github.com/picogeeks/blip/releases/latest/download/install.sh | bash
```

Or build and install from source with Cargo:

```bash
cargo install --path .
```

Launch the interactive TUI, or run a one-shot CLI test:

```bash
blip
```

```bash
blip --cli
```

- **`btop`-style braille trends** — live waveforms while testing, historical `↓`/`↑` sparklines, and `[T]` for latency & jitter.
- **8 built-in color themes** — `default`, `catppuccin`, `dracula`, `tokyo-night`, `nord`, `gruvbox`, `solarized-dark`, `solarized-light` (`[C]` or `--theme`).
- **Lightweight native binary** — written in Rust (`ratatui`, `crossterm`, `ureq`, `rusqlite`) for fast startup and a small footprint.
- **Rich connection telemetry** — ISP & ASN, edge node, TLS version, public/LAN IP, physical interface, and VPN detection.
- **Private & local** — SQLite history on your machine, zero telemetry/accounts, and one-key Privacy Mode (`[P]` / `--privacy`).

<details>
<summary>Table of Contents</summary>

- [Demo](#demo)
- [Features](#features)
- [Installation](#installation)
  - [Quick Install](#quick-install)
  - [Package managers](#package-managers)
  - [Updating blip](#updating-blip)
  - [From source](#from-source)
  - [Uninstall](#uninstall)
- [Usage](#usage)
  - [Interactive TUI](#interactive-tui)
  - [CLI Mode](#cli-mode)
  - [JSON output](#json-output)
  - [History](#history)
- [Reference](#reference)
  - [TUI keybindings](#tui-keybindings)
  - [CLI flags](#cli-flags)
  - [Diagnostics](#diagnostics)
  - [Payload presets](#payload-presets)
- [Privacy Mode](#privacy-mode)
- [Data and storage](#data-and-storage)
- [Configuration](#configuration)
- [Troubleshooting](#troubleshooting)
- [How it works](#how-it-works)
- [Development](#development)
- [License](#license)

</details>

---

## Demo

### CLI Mode

![blip CLI mode demo](assets/demo-cli.gif)

### Output Formats (`--simple`, `--csv`, `--json`)

![blip output formats demo](assets/demo-formats.gif)

> Recordings run in **Privacy Mode** (`--privacy`) with the **Catppuccin** theme, so ISP, location, IPs, interface, VPN, and edge node are redacted. Regenerate them locally with [`./assets/record.sh`](assets/record.sh) (requires [VHS](https://github.com/charmbracelet/vhs)).

---

## Features

- **Lightweight & native.** Written in Rust (`ratatui`, `crossterm`, `clap`, `ureq`, `rusqlite`) for fast startup and a small footprint.
- **Real-time dashboard.** Watch latency, download, and upload update live with smooth eighth-block progress bars, color-coded metric cards, and `btop`-style braille trends (live waveforms during tests, plus `[T]` for latency & jitter).
- **Color themes.** Built-in presets (`default`, `catppuccin`, `dracula`, `tokyo-night`, `nord`, `gruvbox`, `solarized-dark`, `solarized-light`) via `--theme`, `BLIP_THEME`, `config.json`, or `[C]` in the TUI.
- **Browsable history.** Inspect any past run in a detail modal, step between runs, or delete entries without leaving the terminal.
- **Connection awareness.** Reports ISP and ASN, location, public and LAN IP, edge node, TLS version, physical interface, and active VPN.
- **Resilient engine.** Uses `speed.cloudflare.com` and automatically falls back to alternative endpoints if Cloudflare blocks the request.
- **Automation friendly.** `--cli` and `--history` modes emit themed logs or structured `--simple` / `--csv` / `--json` output, with `--no-save` for throwaway checks.
- **Update aware.** Checks GitHub Releases in the background and shows the upgrade command for your install method (`--check-update`; opt out with `BLIP_NO_UPDATE_CHECK`).
- **Terminal friendly.** ASCII fallback for limited terminals, `~/.blip/config.json` defaults, and cancellable tests (`Esc` in the TUI, Ctrl-C in `--cli`).
- **Self-diagnosing.** `blip --doctor` checks the runtime, terminal, TLS roots, DNS, endpoint, SQLite, and config without running a speed test.

---

## Installation

### Quick Install

```bash
curl -fsSL https://github.com/picogeeks/blip/releases/latest/download/install.sh | bash
```

The installer detects your OS and CPU, downloads the matching binary, verifies its SHA-256 checksum, clears the macOS quarantine attribute, and installs the `blip(1)` manual page (`man blip`). Install somewhere else, pin a release, or preview without changing anything:

```bash
# Custom install directory and a pinned release
curl -fsSL https://github.com/picogeeks/blip/releases/latest/download/install.sh \
  | BLIP_INSTALL_DIR="$HOME/bin" BLIP_VERSION=v0.6.0 bash

# Preview the detected platform and URLs
curl -fsSL https://github.com/picogeeks/blip/releases/latest/download/install.sh | bash -s -- --dry-run

# Force the ASCII fallback banner (or --unicode to force the block banner)
curl -fsSL https://github.com/picogeeks/blip/releases/latest/download/install.sh | bash -s -- --no-unicode
```

The installer chooses the block logo by default and only falls back to ASCII when you pass `--no-unicode` / set `BLIP_NO_UNICODE=1`, or when the terminal reports `TERM=dumb`.

| Platform | Architectures | Requirements |
| :--- | :--- | :--- |
| **macOS** | `arm64` (Apple Silicon), `x86_64` (Intel) | macOS (native binary) |
| **Linux** | `aarch64` (`arm64`), `x86_64` | glibc (native binary) |

> **macOS note:** binaries are ad-hoc signed but not notarized. The installer removes the quarantine attribute automatically. If you downloaded a binary manually and macOS blocks it, run `xattr -d com.apple.quarantine /path/to/blip`.
>
> **Not covered:** Windows, 32-bit Linux, and `armv7`. On Alpine/musl or other architectures, build [from source](#from-source).

### Package managers

| Method | Command | Status |
| :--- | :--- | :--- |
| **Cargo** (from git) | `cargo install --git https://github.com/picogeeks/blip` | Available |
| **PyPI** (`maturin` native wheel) | `pipx install blip-speedtest` | Available |
| **Homebrew** | `brew install picogeeks/tap/blip` | Planned |
| **AUR** | `yay -S blip-bin` | Planned |

> **Release transition (`v0.6.0+`):** Releases through `v0.5.4` were Python-based (archived on the `archive/python` branch). Starting with **`v0.6.0`**, `blip` is a native Rust binary on both GitHub Releases and PyPI (packaged via [`maturin`](https://www.maturin.rs/) as a `bin` wheel). Prebuilt wheels cover macOS (`arm64`, `x86_64`) and Linux (`x86_64`, `aarch64` `manylinux`); other platforms fall back to the source distribution (`sdist`), which requires a Rust toolchain to compile. Existing `~/.blip/history.db` and `~/.blip/config.json` files upgrade seamlessly.
>
> **Manual page (`Cargo` / `PyPI`):** `install.sh` installs `blip(1)` automatically. If you installed via Cargo or PyPI, you can install it with `mkdir -p ~/.local/share/man/man1 && blip --man > ~/.local/share/man/man1/blip.1` (and then run `man blip`).

### Updating blip

`blip` checks GitHub Releases for a newer stable version in the background and
shows a badge in the TUI when one is available. A popup opens once for a new
version; press `C` to copy the upgrade command, `R` to be reminded again on the
next launch, or `Esc` to close. It stays quiet afterwards unless you ask for a
reminder, while the badge (and `U`) remain available. The result is cached for
24 hours; `blip` never downloads or replaces anything on its own. Source
checkouts skip the automatic check; use `blip --check-update` there.

```bash
# Check from the CLI (scripts, cron, CI)
blip --check-update

# Check and copy the upgrade command to the clipboard
blip --check-update --copy

# Machine-readable
blip --check-update --json

# Skip the passive notice for one run
blip --no-update-check
```

| Installed with | Upgrade command |
| :--- | :--- |
| Quick Install | `curl -fsSL https://github.com/picogeeks/blip/releases/latest/download/install.sh \| bash` |
| Cargo | `cargo install --git https://github.com/picogeeks/blip --force` |
| Source checkout | `git pull && cargo build --release` |
| PyPI | `python3 -m pip install --user --upgrade blip-speedtest` |
| pipx | `pipx upgrade blip-speedtest` |
| Homebrew (planned) | `brew upgrade blip-speedtest` |
| AUR (planned) | `yay -Syu blip-speedtest` |

Set `BLIP_NO_UPDATE_CHECK=1` to disable the check permanently. During
development, `BLIP_UPDATE_INTERVAL=0` forces a check on every launch and
`BLIP_UPDATE_FAKE_LATEST=v9.9.9` simulates a newer release without publishing
one. `BLIP_UPDATE_INTERVAL` accepts `30s`, `15m`, `24h`, `7d`, or raw seconds.

### From source

`blip` needs a **Rust toolchain** (1.75+ / `cargo`):

```bash
git clone https://github.com/picogeeks/blip.git
cd blip
cargo build --release
./target/release/blip
```

Or install `blip` directly into `~/.cargo/bin`:

```bash
cargo install --path .
```

### Uninstall

```bash
curl -fsSL https://github.com/picogeeks/blip/releases/latest/download/install.sh \
  | bash -s -- --uninstall
```

Use the same `BLIP_INSTALL_DIR` you installed to if you overrode it. Your history at `~/.blip/history.db` is intentionally left in place; run `rm -rf ~/.blip` to remove it too. If you added the install directory to your `PATH`, undo that edit manually.

---

## Usage

> Examples use the installed `blip` command. Running [from source](#from-source)? Use `./target/release/blip` with the same flags.

### Interactive TUI

```bash
blip
```

The dashboard shows your connection profile and edge route, three live metric cards (latency, download, upload), a progress bar, and a scrollable test history. Press `R` to start a test, `↑`/`↓` to browse runs, and `Enter` to open a run's full details.

The TUI needs a terminal of at least **82×27** characters. Smaller windows show a compact resize prompt instead of the dashboard.

### CLI Mode

```bash
# Run a speed test and print logs plus a summary
blip --cli

# Use a larger payload preset (50 MB down / 20 MB up)
blip --cli --size 50

# Run with Privacy Mode enabled
blip --cli --privacy

# Test without writing to history
blip --cli --no-save
```

### Output formats (`--simple`, `--csv`, `--json`, `--format`)

For scripts, cron jobs, and pipelines, pass `--simple`, `--csv`, `--json`, or `--format <pretty|simple|json|csv>` (each implies `--cli`):

```bash
# Widely adopted plain Ping / Download / Upload format
blip --simple --no-save
```

```text
Ping: 14.2 ms
Download: 245.67 Mbps
Upload: 89.12 Mbps
```

```bash
# Single-row CSV (header + values)
blip --csv --no-save
```

```bash
# Structured JSON object on stdout
blip --json --no-save
```

```json
{
  "ok": true,
  "version": "0.6.0",
  "tested_at": "2026-12-03 17:20",
  "privacy_mode": false,
  "saved": false,
  "db_path": null,
  "ping_ms": 77.4,
  "download_mbps": 38.89,
  "upload_mbps": 40.84,
  "down_mb": 25.0,
  "up_mb": 10.0,
  "profile": {
    "isp": "Example ISP (AS64500)",
    "location": "City, Region, CC",
    "ip": "203.0.113.10",
    "lan_ip": "192.0.2.20",
    "iface": "Wi-Fi (en0)",
    "vpn": "",
    "edge": "DEL (New Delhi, IN)",
    "server": "speed.cloudflare.com (Anycast)",
    "protocol": "HTTP/1.1  •  TLS 1.3"
  }
}
```

`blip --cli` exits with `0` on success, `1` on failure (`{"ok": false, "error": "..."}` in `--json` mode), and `130` when cancelled.

### History

```bash
# Show the 20 most recent runs
blip --history

# Show every saved run
blip --history 0

# Export history as JSON with Privacy Mode enabled
blip --history 0 --privacy --json

# Use a different database
blip --history --db /path/to/history.db
```

History queries return `total_runs`, `shown_runs`, aggregate `stats` (average and peak download/upload), and a `runs` array.

---

## Reference

### TUI keybindings

| Key | Action |
| :--- | :--- |
| `R` | Start a new speed test |
| `S` | Cycle payload preset (`25 MB` → `50 MB` → `100 MB`) |
| `↑` / `↓` | Browse test history rows |
| `Enter` | Open run details modal (`Esc`, `Enter`, `Q`, or `C` to close; `←`/`→` or `↑`/`↓` to step runs) |
| `Esc` | Cancel a running test (also closes a modal) |
| `U` | Show the upgrade command when a newer release is available |
| `T` | Toggle Trends box between Speed (`↓`/`↑`) and Latency & Jitter (`P`/`J`) |
| `C` | Cycle color theme in main view; copy upgrade command in update popup |
| `R` | Remind me about this release on the next launch (update popup) |
| `P` | Toggle Privacy Mode |
| `D` | Delete the selected run from SQLite history |
| `Q` | Quit `blip` |

### CLI flags

| Flag | Default | Description |
| :--- | :--- | :--- |
| `-v`, `--version` | — | Show `blip` version and exit |
| `--man` | `false` | Print the roff manual page (`blip(1)`) to `stdout` and exit |
| `--check-update` | `false` | Check GitHub Releases for a newer version and exit |
| `-c`, `--copy` | `false` | Copy the upgrade command to the clipboard (implies `--check-update`) |
| `--no-update-check` | `false` | Skip the passive update notice for this run |
| `--doctor` | `false` | Diagnose runtime, terminal, TLS, DNS, endpoint, SQLite, and config; exit |
| `--offline` | `false` | Skip network checks in `--doctor` |
| `--cli` | `false` | Run a speed test in non-TUI CLI mode and print logs to `stdout` |
| `--simple` | `false` | Output the CLI test result in simple `Ping / Download / Upload` format (implies `--cli`) |
| `--csv` | `false` | Output the CLI test result as CSV (implies `--cli`) |
| `--json` | `false` | Output the CLI test result as JSON (implies `--cli`) |
| `--format FMT` | `pretty` | Output format for CLI mode (`pretty`, `simple`, `json`, or `csv`) |
| `--history [N]` | `20` | Print saved test history from SQLite to `stdout` (`0` for all runs) |
| `-s`, `--size {25,50,100}` | `25` | Download payload preset in MB (`25`, `50`, or `100`) |
| `-p`, `--privacy` | `false` | Enable Privacy Mode (redact ISP, location, IPs, device, VPN, edge) |
| `--no-privacy` | — | Disable Privacy Mode even when the config file enables it |
| `--no-save` | `false` | Do not save the CLI test result to SQLite history (CLI mode only) |
| `--db PATH` | `~/.blip/history.db` | Custom path to the SQLite history database |
| `--theme NAME` | `default` | Color theme (`default`, `catppuccin`, `dracula`, `tokyo-night`, `nord`, `gruvbox`, `solarized-dark`, `solarized-light`) |
| `--no-color` / `--color` | auto | Force ANSI colors off or on |
| `--no-unicode` / `--unicode` | auto | Force ASCII or Unicode boxes, bars, and glyphs |

### Diagnostics

```bash
blip --doctor            # human-readable checks
blip --doctor --json     # machine-readable
blip --doctor --offline  # skip DNS and endpoint probes
```

`--doctor` checks the runtime, platform/install channel, TTY and terminal,
Unicode mode, bundled TLS roots, DNS, the speed-test endpoint, SQLite
integrity, config issues, and the update cache. It never fetches ISP or IP
metadata, and exits non-zero if a check fails.

### Payload presets

| Preset | Download payload | Upload payload |
| :--- | :---: | :---: |
| `25 MB` *(default)* | 25 MB | 10 MB |
| `50 MB` | 50 MB | 20 MB |
| `100 MB` | 100 MB | 25 MB |

---

## Privacy Mode

Enable with `-p` / `--privacy`, or press `P` in the TUI. `blip` redacts sensitive metadata across every UI surface and CLI output:

- **ISP:** `░░░░░░░░░░░░` / `░░░░░░░░░░░░ (AS░░░░░)`
- **Location:** `░░░░░░░░░░░░`
- **Public IP & LAN IP:** `░░░.░░░.░░░.░░░`
- **Interface:** keeps the media type (`Wi-Fi`, `Ethernet`), masks the device name as `(░░░)`
- **VPN:** `░░░` when active, blank when inactive
- **Edge node:** `░░░ (░░░░░░░░░░)`

---

## Data and storage

- Everything is stored locally in SQLite at `~/.blip/history.db` (override with `--db`).
- Use `--no-save` for one-off CLI tests, or press `D` in the TUI to delete a run.
- New columns are added through idempotent migrations, so older databases upgrade in place.
- `blip` contains no telemetry, analytics, or accounts. Network calls are limited to the speed test endpoints and an optional GitHub Releases update check (disable with `BLIP_NO_UPDATE_CHECK=1`).
- Removing `~/.blip` deletes all saved history; the app recreates it on the next run.

---

## Configuration

Optional defaults live in `~/.blip/config.json` (override the path with `BLIP_CONFIG`):

```json
{
  "size": 50,
  "privacy": false,
  "color": true,
  "unicode": true,
  "db": "~/.blip/history.db",
  "update_interval": "24h",
  "theme": "default"
}
```

- Precedence is **CLI flag > environment variable > config file > terminal auto-detection > built-in default**.
- `size` must be `25`, `50`, or `100`; `update_interval` accepts seconds or `30s`/`15m`/`24h`/`7d`; `theme` must be one of the built-in theme names (also overridable with `BLIP_THEME`).
- Unknown or invalid keys are reported on stderr and ignored, so a bad config never stops `blip` from running.
- Omitting `unicode` lets `blip` auto-detect (`TERM=dumb` → ASCII). Set `unicode` to `true`/`false` to force a mode. `BLIP_NO_UNICODE=1` also forces ASCII.
- `--no-privacy`, `--color`, and `--unicode` override config values for a single run.

---

## Troubleshooting

Start with `blip --doctor`; it checks the runtime, TLS roots, DNS, endpoint reachability, SQLite integrity, and config before you dig further.

| Symptom | Fix |
| :--- | :--- |
| `blip: command not found` | Add `~/.local/bin` or `~/.cargo/bin` to `PATH`, then restart your shell. |
| `Terminal window too small` | Resize to at least **82×27** characters, or zoom out the terminal font. |
| Boxes or bars render as `?` or mojibake | Use `blip --no-unicode` / `install.sh --no-unicode`, or set `BLIP_NO_UNICODE=1`. |
| macOS blocks the binary | Remove the quarantine flag: `xattr -d com.apple.quarantine "$(command -v blip)"`. |
| `unsupported ... architecture` or musl Linux | Build [from source](#from-source): `cargo install --git https://github.com/picogeeks/blip`. |
| Test fails behind a firewall or proxy | `blip` retries with fallback endpoints; if it still fails, try another network or payload size. |
| History looks empty | You may be reading a different database; pass the same `--db` path you tested with. |

---

## How it works

1. **Metadata** — `GET /meta` on `speed.cloudflare.com` returns ISP/ASN, location, public IP, and the edge `colo`.
2. **Latency** — one warmup request followed by four timed requests; the median round-trip time is reported.
3. **Download** — streams `GET /__down?bytes=N` in 64 KB chunks with live throughput updates.
4. **Upload** — streams `POST /__up` in up to 128 KB chunks with live throughput updates.
5. **Fallback** — if Cloudflare returns an HTTP 403 or WAF block, metadata moves to `ipinfo.io`, download to `nbg1-speed.hetzner.com`, and upload to `postman-echo.com`.

Interfaces and VPNs are detected separately: physical links (`en*`, `eth*`, `wl*`, `wwan*`) are reported as media type plus device, while tunnel interfaces (`utun`, `tun`, `tap`, `wg`, `tailscale`, `ppp`, `ipsec`, `zt`, `nordlynx`, `proton`, `mullvad`) are reported as the active VPN.

---

## Development

```bash
cargo test
cargo clippy --all-targets -- -D warnings
cargo build --release
```

Regenerate the README demos with [`./assets/record.sh`](assets/record.sh) after any TUI or CLI output change. Release tags, GitHub Releases, and the asset layout are documented in [`docs/RELEASING.md`](docs/RELEASING.md).

Contributions are welcome. See [`AGENTS.md`](AGENTS.md) for the full project guardrails.

---

## License

[MIT](LICENSE) © 2026 Soumitri Pattnaik • [picogeeks.com](https://picogeeks.com)
