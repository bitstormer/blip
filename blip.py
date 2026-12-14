import argparse
import ast
import curses
import http.client
import json
import os
import platform
import re
import signal
import socket
import sqlite3
import ssl
import subprocess
import sys
import textwrap
import threading
import time
from datetime import datetime
from pathlib import Path

VERSION = "0.6.0"
DB_PATH = Path.home() / ".blip" / "history.db"

UNICODE_LOGO_DOTS = ("·", "▪", "■", "▪")
ASCII_LOGO_DOTS = ("*", "o", "O", "o")
UNICODE_PULSE_BARS = (
    ("  ▁", " ▃▅", "▂▆█"),
    (" ▁ ", "▃▅▂", "▆█▄"),
    ("▁  ", "▅▂▄", "█▄▆"),
    (" ▁ ", "▂▄▆", "▄▆█"),
)
ASCII_PULSE_BARS = (
    ("  #", " ##", "###"),
    (" # ", "## ", "###"),
    ("#  ", "# #", "###"),
    (" # ", " ##", "###"),
)
H_EIGHTHS = (" ", "▏", "▎", "▍", "▌", "▋", "▊", "▉", "█")
UNICODE_SPARK_BARS = ("▁", "▂", "▃", "▄", "▅", "▆", "▇", "█")
ASCII_SPARK_BARS = (".", ":", "-", "=", "+", "*", "#", "@")
_BRAILLE_LEFT = (0x00, 0x40, 0x44, 0x46, 0x47)
_BRAILLE_RIGHT = (0x00, 0x80, 0xA0, 0xB0, 0xB8)

# Canonical logo art. Keep these as the single authoring source: the TUI and
# CLI render them through build_logo_lines(), and scripts/sync_install_logo.py
# generates the installer banner from the same templates.
LOGO_UNICODE = (
    "██╗     ██╗ {dot}        ",
    "██║     ██║██╗██████╗ ",
    "██████╗ ██║██║██╔══██╗",
    "██████╔╝██║██║██████╔╝",
    "╚═════╝ ╚═╝╚═╝██╔═══╝ ",
)
LOGO_ASCII = (
    " _     _ _      {dot}",
    "| |__ | (_)_ __   ",
    "| '_ \\| | | '_ \\  ",
    "| |_) | | | |_) | ",
    "|_.__/|_|_| .__/  ",
)

USE_UNICODE = True
LOGO_DOTS = UNICODE_LOGO_DOTS
PULSE_BARS = UNICODE_PULSE_BARS
SPARK_BARS = UNICODE_SPARK_BARS

_ASCII_TRANSLATION = str.maketrans(
    {
        "╭": "+",
        "╮": "+",
        "╰": "+",
        "╯": "+",
        "─": "-",
        "│": "|",
        "╔": "+",
        "╗": "+",
        "╚": "+",
        "╝": "+",
        "║": "|",
        "═": "=",
        "•": "|",
        "·": ".",
        "▪": "o",
        "■": "O",
        "█": "#",
        "░": "-",
        "▏": "#",
        "▎": "#",
        "▍": "#",
        "▌": "#",
        "▋": "#",
        "▊": "#",
        "▉": "#",
        "▁": ".",
        "▂": ":",
        "▃": "-",
        "▄": "=",
        "▅": "+",
        "▆": "*",
        "▇": "#",
        "↑": "^",
        "↓": "v",
        "←": "<",
        "→": ">",
        "▲": "^",
        "●": "*",
        "◉": "o",
        "▸": ">",
        "—": "-",
        "✖": "x",
        "♥": "<3",
        "🔒": "[LOCK]",
    }
)

_ASCII_GLYPHS = {"heart": "<3", "lock": "[LOCK]", "theme": "[THEME]"}
_UNICODE_GLYPHS = {"heart": "♥", "lock": "🔒", "theme": "🎨"}


def set_unicode(enabled: bool) -> None:
    """Enable or disable Unicode box-drawing, bars, and decorative glyphs."""
    global USE_UNICODE, LOGO_DOTS, PULSE_BARS, SPARK_BARS
    USE_UNICODE = bool(enabled)
    LOGO_DOTS = UNICODE_LOGO_DOTS if USE_UNICODE else ASCII_LOGO_DOTS
    PULSE_BARS = UNICODE_PULSE_BARS if USE_UNICODE else ASCII_PULSE_BARS
    SPARK_BARS = UNICODE_SPARK_BARS if USE_UNICODE else ASCII_SPARK_BARS


def to_ascii(text: object) -> str:
    """Translate decorative Unicode glyphs to ASCII when Unicode mode is off."""
    value = str(text)
    return value if USE_UNICODE else value.translate(_ASCII_TRANSLATION)


def g(name: str) -> str:
    """Return a display glyph whose width matters for layout."""
    return (_UNICODE_GLYPHS if USE_UNICODE else _ASCII_GLYPHS)[name]


def build_logo_lines(dot: str = "●") -> tuple[str, ...]:
    """Returns the 5-line wordmark with the given status dot."""
    template = LOGO_UNICODE if USE_UNICODE else LOGO_ASCII
    rendered_dot = dot if USE_UNICODE else to_ascii(dot)
    return tuple(line.format(dot=rendered_dot) for line in template)


def terminal_supports_unicode() -> bool:
    """Best-effort check that stdout can display the Unicode logo and bars."""
    if os.environ.get("TERM", "").strip().lower() == "dumb":
        return False
    encoding = getattr(sys.stdout, "encoding", None)
    if not encoding:
        return True
    try:
        "█╗●♥".encode(encoding)
    except (UnicodeEncodeError, LookupError):
        return False
    return True


# (Label, Download Bytes, Upload Bytes) — Index 0 is the default
SIZE_PRESETS = (
    ("25 MB", 25_000_000, 10_000_000),
    ("50 MB", 50_000_000, 20_000_000),
    ("100 MB", 100_000_000, 25_000_000),
)

# Common Cloudflare PoP IATA codes -> City, CCA2
IATA_CITIES = {
    # India
    "AMD": "Ahmedabad, IN",
    "BBI": "Bhubaneswar, IN",
    "BLR": "Bengaluru, IN",
    "BOM": "Mumbai, IN",
    "CCU": "Kolkata, IN",
    "COK": "Kochi, IN",
    "DEL": "New Delhi, IN",
    "GAU": "Guwahati, IN",
    "HYD": "Hyderabad, IN",
    "IXC": "Chandigarh, IN",
    "JAI": "Jaipur, IN",
    "LKO": "Lucknow, IN",
    "MAA": "Chennai, IN",
    "NAG": "Nagpur, IN",
    "PAT": "Patna, IN",
    "PNQ": "Pune, IN",
    "VTZ": "Visakhapatnam, IN",
    # Asia-Pacific & Middle East
    "BKK": "Bangkok, TH",
    "CGK": "Jakarta, ID",
    "DOH": "Doha, QA",
    "DXB": "Dubai, AE",
    "HKG": "Hong Kong, HK",
    "ICN": "Seoul, KR",
    "KUL": "Kuala Lumpur, MY",
    "MNL": "Manila, PH",
    "NRT": "Tokyo, JP",
    "SIN": "Singapore, SG",
    "SYD": "Sydney, AU",
    "TPE": "Taipei, TW",
    # Europe
    "AMS": "Amsterdam, NL",
    "ARN": "Stockholm, SE",
    "CDG": "Paris, FR",
    "DUB": "Dublin, IE",
    "FRA": "Frankfurt, DE",
    "LHR": "London, GB",
    "MAD": "Madrid, ES",
    "MRS": "Marseille, FR",
    "MXP": "Milan, IT",
    "WAW": "Warsaw, PL",
    "ZRH": "Zurich, CH",
    # Americas & Africa
    "ATL": "Atlanta, US",
    "DFW": "Dallas, US",
    "EWR": "Newark, US",
    "GRU": "São Paulo, BR",
    "IAD": "Ashburn, US",
    "JNB": "Johannesburg, ZA",
    "LAX": "Los Angeles, US",
    "MIA": "Miami, US",
    "ORD": "Chicago, US",
    "SEA": "Seattle, US",
    "SJC": "San Jose, US",
    "YYZ": "Toronto, CA",
}

VPN_PREFIXES = (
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
)

BROWSER_HEADERS = {
    "User-Agent": (
        "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 "
        "(KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36"
    ),
    "Accept": "*/*",
    "Accept-Language": "en-US,en;q=0.9",
    "Origin": "https://speed.cloudflare.com",
    "Referer": "https://speed.cloudflare.com/",
    "Cache-Control": "no-cache",
}


def parse_colo_info(colo_raw: object) -> tuple[str, str]:
    """
    Normalizes Cloudflare's `colo` field (dict, JSON/dict string, or 3-letter IATA string)
    into `(iata_code, formatted_display)` e.g. `('HYD', 'HYD (Hyderabad, IN)')`.
    """
    if colo_raw is None:
        return "--", "Detecting..."

    data: dict | None = None
    if isinstance(colo_raw, dict):
        data = colo_raw
    elif isinstance(colo_raw, str):
        s = colo_raw.strip()
        if not s or s in ("--", "None", "null"):
            return "--", "Detecting..."
        if s.startswith("{") and s.endswith("}"):
            try:
                parsed = json.loads(s)
                if isinstance(parsed, dict):
                    data = parsed
            except Exception:
                try:
                    parsed = ast.literal_eval(s)
                    if isinstance(parsed, dict):
                        data = parsed
                except Exception:
                    pass

    if data is not None:
        iata = str(data.get("iata") or data.get("code") or "").strip().upper()
        city = str(data.get("city") or "").strip()
        cca2 = str(data.get("cca2") or data.get("country") or "").strip().upper()
        if iata:
            if city and cca2:
                return iata, f"{iata} ({city}, {cca2})"
            if city:
                return iata, f"{iata} ({city})"
            mapped = IATA_CITIES.get(iata)
            return iata, (f"{iata} ({mapped})" if mapped else iata)

    code = str(colo_raw).strip()
    upper = code.upper()
    if upper == "FALLBACK":
        return "Fallback", "Fallback (ipinfo.io)"
    if upper == "HETZNER":
        return "HETZNER", "NBG1 (Nuremberg, DE)"
    # Already formatted like "HYD (Hyderabad, IN)"
    if len(upper) > 4 and upper[3] == " " and "(" in code:
        return upper[:3], code
    mapped = IATA_CITIES.get(upper)
    return upper, (f"{upper} ({mapped})" if mapped else code)


def format_edge_node(colo_raw: object, privacy: bool = False) -> str:
    """Formats edge node info and respects Privacy Mode."""
    if privacy:
        return "░░░ (░░░░░░░░░░)"
    _, display = parse_colo_info(colo_raw)
    return display


def _braille_level(val: float | None, scale: float, floor: float = 0.0) -> int:
    """Map a sample value to a 0..4 braille column dot height."""
    if val is None or val <= 0:
        return 0
    if floor > 0.0 and scale > floor:
        ratio = max(0.0, min(1.0, (val - floor) / (scale - floor)))
        return 1 + min(3, int(round(ratio * 3)))
    return min(4, max(1, int(round((val / scale) * 4))))


def render_sparkline(vals: list[float], peak: float | None = None, floor: float = 0.0) -> str:
    """Render values as a btop-style 2-samples-per-cell braille graph (or ASCII fallback)."""
    if not vals:
        return ""
    scale = peak if (peak is not None and peak > 0) else max(vals)
    if scale <= 0:
        scale = 1.0
    if not USE_UNICODE:
        if floor > 0.0 and scale > floor:
            return "".join(
                ASCII_SPARK_BARS[min(7, max(0, int(round(((v - floor) / (scale - floor)) * 7))))]
                for v in vals
            )
        return "".join(ASCII_SPARK_BARS[min(7, max(0, int(round((v / scale) * 7))))] for v in vals)
    padded: list[float | None] = ([None] if len(vals) % 2 else []) + list(vals)
    chars: list[str] = []
    for idx in range(0, len(padded), 2):
        left = _BRAILLE_LEFT[_braille_level(padded[idx], scale, floor=floor)]
        right = _BRAILLE_RIGHT[_braille_level(padded[idx + 1], scale, floor=floor)]
        chars.append(chr(0x2800 | left | right))
    return "".join(chars)


def render_thick_bar(width: int, progress: float) -> str:
    """Renders a horizontal progress bar (eighth-blocks or ASCII fallback)."""
    clamped = max(0.0, min(1.0, progress))
    if not USE_UNICODE:
        filled = min(width, max(0, int(round(width * clamped))))
        return "#" * filled + "-" * (width - filled)
    total_eighths = int(round(width * 8 * clamped))
    full_cells = total_eighths // 8
    rem_eighths = total_eighths % 8

    if full_cells >= width:
        return "█" * width
    partial = H_EIGHTHS[rem_eighths] if rem_eighths > 0 else ""
    empty_cells = width - full_cells - (1 if partial else 0)
    return ("█" * full_cells) + partial + ("░" * max(0, empty_cells))


def split_legacy_iface_vpn(raw_iface: str, raw_vpn: str) -> tuple[str, str]:
    """Handles both dedicated `vpn` columns and older rows formatted as `'Wi-Fi (en0) + VPN(utun0)'`."""
    iface_s = str(raw_iface or "Unknown")
    vpn_s = str(raw_vpn or "").strip()
    if not vpn_s and " + VPN(" in iface_s and iface_s.endswith(")"):
        base, tail = iface_s.split(" + VPN(", 1)
        return base.strip(), tail[:-1].strip()
    return iface_s, vpn_s


class HistoryStore:
    """Thread-safe local SQLite storage with automatic schema migration."""

    def __init__(self, db_path: Path = DB_PATH) -> None:
        db_path.parent.mkdir(parents=True, exist_ok=True)
        self.db_path = db_path
        self.lock = threading.Lock()
        self.conn = sqlite3.connect(db_path, check_same_thread=False)
        self._init_and_migrate()

    def _init_and_migrate(self) -> None:
        with self.lock:
            self.conn.execute(
                """
                CREATE TABLE IF NOT EXISTS results (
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
                )
                """
            )
            cols = {row[1] for row in self.conn.execute("PRAGMA table_info(results)")}
            migrations = {
                "isp": "ALTER TABLE results ADD COLUMN isp TEXT DEFAULT 'Unknown'",
                "location": "ALTER TABLE results ADD COLUMN location TEXT DEFAULT 'Unknown'",
                "ip": "ALTER TABLE results ADD COLUMN ip TEXT DEFAULT ''",
                "iface": "ALTER TABLE results ADD COLUMN iface TEXT DEFAULT 'Unknown'",
                "vpn": "ALTER TABLE results ADD COLUMN vpn TEXT DEFAULT ''",
                "down_mb": "ALTER TABLE results ADD COLUMN down_mb REAL DEFAULT 25.0",
                "up_mb": "ALTER TABLE results ADD COLUMN up_mb REAL DEFAULT 10.0",
                "edge": "ALTER TABLE results ADD COLUMN edge TEXT DEFAULT '--'",
            }
            for col_name, ddl in migrations.items():
                if col_name not in cols:
                    self.conn.execute(ddl)
            self.conn.commit()

    def save(
        self,
        ping_ms: float,
        down_mbps: float,
        up_mbps: float,
        isp: str,
        location: str,
        ip: str,
        iface: str,
        vpn: str,
        down_mb: float,
        up_mb: float,
        edge: str,
    ) -> None:
        tested_at = datetime.now().strftime("%Y-%m-%d %H:%M")
        with self.lock:
            self.conn.execute(
                """
                INSERT INTO results (
                    tested_at, ping_ms, download_mbps, upload_mbps,
                    isp, location, ip, iface, vpn, down_mb, up_mb, edge
                )
                VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
                """,
                (
                    tested_at,
                    round(ping_ms, 1),
                    round(down_mbps, 2),
                    round(up_mbps, 2),
                    str(isp or "Unknown"),
                    str(location or "Unknown"),
                    str(ip or ""),
                    str(iface or "Unknown"),
                    str(vpn or ""),
                    round(down_mb, 1),
                    round(up_mb, 1),
                    str(edge or "--"),
                ),
            )
            self.conn.commit()

    def fetch_all(self) -> list[tuple]:
        with self.lock:
            cur = self.conn.execute(
                """
                SELECT id, tested_at, ping_ms, download_mbps, upload_mbps,
                       COALESCE(isp, 'Unknown'), COALESCE(location, 'Unknown'),
                       COALESCE(ip, ''), COALESCE(iface, 'Unknown'),
                       COALESCE(vpn, ''), COALESCE(down_mb, 25.0),
                       COALESCE(up_mb, 10.0), COALESCE(edge, '--')
                FROM results
                ORDER BY id DESC
                """
            )
            return cur.fetchall()

    def delete(self, row_id: int) -> None:
        with self.lock:
            self.conn.execute("DELETE FROM results WHERE id = ?", (row_id,))
            self.conn.commit()


_CA_BUNDLE_CANDIDATES = (
    "/etc/ssl/cert.pem",                    # macOS
    "/etc/ssl/certs/ca-certificates.crt",   # Debian, Ubuntu, Alpine
    "/etc/pki/tls/certs/ca-bundle.crt",     # RHEL, Fedora
    "/etc/ssl/certs/ca-bundle.crt",         # Arch
    "/etc/ssl/ca-bundle.pem",               # openSUSE
)


def _create_ssl_context() -> ssl.SSLContext:
    """Create a TLS context that can verify certificates in frozen builds.

    PyInstaller bundles OpenSSL, whose compiled-in CA path points at the
    machine that built the binary. Load the operating system trust store so
    the binary works on other machines.
    """
    ctx = ssl.create_default_context()
    ssl_cert_file = os.environ.get("SSL_CERT_FILE")
    if ssl_cert_file and os.path.isfile(ssl_cert_file):
        return ctx
    for path in _CA_BUNDLE_CANDIDATES:
        if os.path.isfile(path):
            try:
                ctx.load_verify_locations(cafile=path)
            except (OSError, ssl.SSLError):
                continue
            break
    return ctx


REPO = "picogeeks/blip"
RELEASES_URL = f"https://github.com/{REPO}/releases"
UPDATE_CACHE_PATH = Path.home() / ".blip" / "update.json"
DEFAULT_UPDATE_INTERVAL = 24 * 60 * 60
UPDATE_DISABLE_ENV = "BLIP_NO_UPDATE_CHECK"
UPDATE_INTERVAL_ENV = "BLIP_UPDATE_INTERVAL"
UPDATE_FAKE_LATEST_ENV = "BLIP_UPDATE_FAKE_LATEST"
UPDATE_FAKE_CHANNEL_ENV = "BLIP_UPDATE_FAKE_CHANNEL"

# Feature flag: gate the "Release notes" button and URL block in the update
# popup. Flip the constant for a future build or set BLIP_RELEASE_NOTES=1.
SHOW_RELEASE_NOTES = False
RELEASE_NOTES_ENV = "BLIP_RELEASE_NOTES"

CHANNEL_LABELS = {
    "standalone": "standalone binary",
    "homebrew": "Homebrew",
    "pipx": "pipx",
    "aur": "Arch (AUR)",
    "pip": "pip / PyPI",
    "source": "source checkout",
}


def parse_version(tag: str) -> tuple[int, int, int, int, int, str] | None:
    """Parse a release tag into a comparable tuple.

    The tuple is (major, minor, patch, extra, stable, prerelease), so stable
    releases sort above prereleases: 0.3.0 -> (0, 3, 0, 0, 1, "") while
    0.3.0-rc1 -> (0, 3, 0, 0, 0, "rc1"). Build metadata is ignored. Returns
    None when the tag is not a version.
    """
    if not tag:
        return None
    match = re.fullmatch(r"v?(\d+(?:\.\d+)*)(?:-([0-9A-Za-z.-]+))?(?:\+[0-9A-Za-z.-]+)?", str(tag).strip())
    if not match:
        return None
    parts = [int(part) for part in match.group(1).split(".")]
    while len(parts) < 4:
        parts.append(0)
    parts = parts[:4]
    prerelease = match.group(2) or ""
    return (parts[0], parts[1], parts[2], parts[3], 0 if prerelease else 1, prerelease)


def is_newer(latest: str, current: str) -> bool:
    """Return True when `latest` is a newer release than `current`."""
    new_ver, cur_ver = parse_version(latest), parse_version(current)
    if new_ver is None or cur_ver is None:
        return False
    return new_ver > cur_ver


def parse_update_interval(raw: str | None) -> int:
    """Parse BLIP_UPDATE_INTERVAL into seconds; invalid values use 24h.

    Accepts raw seconds or a suffix: 30s, 15m, 6h, 7d. A value of 0 forces a
    check on every launch, which is useful during development.
    """
    if raw is None or not str(raw).strip():
        return DEFAULT_UPDATE_INTERVAL
    match = re.fullmatch(r"(\d+)\s*([smhd]?)", str(raw).strip().lower())
    if not match:
        return DEFAULT_UPDATE_INTERVAL
    multiplier = {"": 1, "s": 1, "m": 60, "h": 3600, "d": 86400}[match.group(2)]
    return min(int(match.group(1)) * multiplier, 30 * 86400)


def updates_disabled() -> bool:
    """True when update checks are disabled through the environment."""
    return os.environ.get(UPDATE_DISABLE_ENV, "").strip().lower() in ("1", "true", "yes", "on")


def auto_update_check_enabled() -> bool:
    """True when the background check should run for this install.

    Source checkouts are skipped so development and demo recordings stay quiet;
    `--check-update` still works on demand.
    """
    if updates_disabled():
        return False
    return detect_install_channel() != "source"


def _read_update_cache(path: Path = UPDATE_CACHE_PATH) -> dict | None:
    try:
        data = json.loads(path.read_text(encoding="utf-8"))
    except (OSError, ValueError):
        return None
    if not isinstance(data, dict):
        return None
    if not isinstance(data.get("latest"), str) or not isinstance(data.get("checked_at"), (int, float)):
        return None
    return data


def _write_update_cache(data: dict, path: Path = UPDATE_CACHE_PATH) -> None:
    try:
        path.parent.mkdir(parents=True, exist_ok=True)
        tmp = path.with_name(f"{path.name}.tmp")
        tmp.write_text(json.dumps(data, indent=2) + "\n", encoding="utf-8")
        os.replace(tmp, path)
    except OSError:
        pass


def fetch_latest_release(timeout: float = 5.0) -> tuple[str, str] | None:
    """Return (tag, release_url) for the latest stable GitHub release.

    Reads the `/releases/latest` redirect first so unauthenticated GitHub API
    rate limits do not apply, then falls back to the REST API.
    """
    fake = os.environ.get(UPDATE_FAKE_LATEST_ENV, "").strip()
    if fake:
        return fake, f"{RELEASES_URL}/tag/{fake}"

    try:
        conn = http.client.HTTPSConnection("github.com", timeout=timeout, context=_create_ssl_context())
        try:
            conn.request(
                "GET",
                f"/{REPO}/releases/latest",
                headers={"User-Agent": f"blip/{VERSION}", "Accept": "text/html"},
            )
            resp = conn.getresponse()
            resp.read(256)
            location = resp.getheader("Location") or ""
            if resp.status in (301, 302, 303, 307, 308) and "/releases/tag/" in location:
                tag = location.rstrip("/").rsplit("/", 1)[-1]
                if parse_version(tag) is not None:
                    return tag, f"{RELEASES_URL}/tag/{tag}"
        finally:
            conn.close()
    except (OSError, http.client.HTTPException, ValueError):
        pass

    try:
        conn = http.client.HTTPSConnection("api.github.com", timeout=timeout, context=_create_ssl_context())
        try:
            conn.request(
                "GET",
                f"/repos/{REPO}/releases/latest",
                headers={
                    "User-Agent": f"blip/{VERSION}",
                    "Accept": "application/vnd.github+json",
                },
            )
            resp = conn.getresponse()
            body = resp.read()
            if resp.status == 200:
                data = json.loads(body.decode("utf-8"))
                tag = data.get("tag_name")
                url = data.get("html_url")
                if isinstance(tag, str) and parse_version(tag) is not None:
                    return tag, url if isinstance(url, str) else f"{RELEASES_URL}/tag/{tag}"
        finally:
            conn.close()
    except (OSError, http.client.HTTPException, ValueError):
        pass
    return None


def check_for_update(
    force: bool = False,
    network: bool = True,
    cache_path: Path = UPDATE_CACHE_PATH,
    interval: int | None = None,
) -> dict:
    """Resolve update state without ever raising.

    With network=False only the local cache is read, which keeps passive CLI
    notices off the network. Returns installed/latest/url/update_available plus
    cache metadata used by the CLI and TUI.
    """
    now = int(time.time())
    fake = os.environ.get(UPDATE_FAKE_LATEST_ENV, "").strip()
    if fake:
        return {
            "installed": VERSION,
            "latest": fake,
            "url": f"{RELEASES_URL}/tag/{fake}",
            "update_available": is_newer(fake, VERSION),
            "checked_at": now,
            "stale": False,
            "cached": False,
            "prompted": None,
            "remind": False,
            "error": None,
        }

    ttl = parse_update_interval(os.environ.get(UPDATE_INTERVAL_ENV)) if interval is None else interval
    cached = _read_update_cache(cache_path)
    fresh = bool(cached and 0 <= now - int(cached["checked_at"]) < ttl)
    fetched = False
    if network and (force or not fresh):
        result = fetch_latest_release()
        if result is not None:
            tag, url = result
            # Carry the reminder state only while it still points at the newest
            # release; a newer version starts fresh. Legacy `dismissed` behaved
            # like `prompted`, so migrate it on read.
            prompted = (cached.get("prompted") or cached.get("dismissed")) if cached else None
            remind = bool(cached.get("remind")) if cached else False
            cached = {"checked_at": now, "latest": tag, "url": url}
            if prompted and prompted == tag:
                cached["prompted"] = prompted
                if remind:
                    cached["remind"] = True
            _write_update_cache(cached, cache_path)
            fetched = True

    info = {
        "installed": VERSION,
        "latest": None,
        "url": None,
        "update_available": False,
        "checked_at": None,
        "stale": False,
        "cached": False,
        "prompted": None,
        "remind": False,
        "error": None,
    }
    if cached:
        info["latest"] = cached["latest"]
        info["url"] = cached.get("url") or f"{RELEASES_URL}/tag/{cached['latest']}"
        info["checked_at"] = int(cached["checked_at"])
        info["update_available"] = is_newer(cached["latest"], VERSION)
        info["cached"] = not fetched
        info["stale"] = bool(not fetched and not fresh)
        info["prompted"] = cached.get("prompted") or cached.get("dismissed")
        info["remind"] = bool(cached.get("remind"))
    if network and not fetched and (force or not fresh):
        info["error"] = "could not reach github.com"
    return info


def detect_install_channel() -> str:
    """Best-effort detection of how this copy of blip was installed."""
    fake = os.environ.get(UPDATE_FAKE_CHANNEL_ENV, "").strip().lower()
    if fake in CHANNEL_LABELS:
        return fake
    if getattr(sys, "frozen", False):
        return "standalone"
    try:
        script = Path(sys.argv[0]).resolve() if sys.argv and sys.argv[0] else Path()
    except OSError:
        script = Path()
    text = str(script)
    if "/Cellar/" in text or "/homebrew/" in text or "/linuxbrew/" in text:
        return "homebrew"
    if "/pipx/venvs/" in text:
        return "pipx"
    if text == "/usr/bin/blip" and Path("/var/lib/pacman").is_dir():
        return "aur"
    if (Path(__file__).resolve().parent / ".git").exists():
        return "source"
    return "pip"


def upgrade_command(channel: str) -> str:
    """Return the upgrade command shown for a detected install channel."""
    commands = {
        "standalone": f"curl -fsSL {RELEASES_URL}/latest/download/install.sh | bash",
        "homebrew": "brew upgrade blip-speedtest",
        "pipx": "pipx upgrade blip-speedtest",
        "aur": "yay -Syu blip-speedtest",
        "pip": "python3 -m pip install --user --upgrade blip-speedtest",
        "source": "git pull && python3 blip.py",
    }
    return commands.get(channel, f"See {RELEASES_URL}/latest")


def update_badge_text(info: dict | None) -> str:
    """Return the compact TUI badge for an available update, or an empty string."""
    if info and info.get("update_available") and info.get("latest"):
        return f"↑ {info['latest']} available · [U] upgrade"
    return ""


def should_auto_prompt_update(
    info: dict | None,
    prompted: bool = False,
    *,
    testing: bool = False,
    modal_open: bool = False,
    max_y: int = 0,
    max_x: int = 0,
) -> bool:
    """Decide whether the TUI should auto-open the update popup.

    The first sighting of a release pops up once. Afterwards it stays quiet
    unless the user opted into a one-shot "Remind me" reminder. Never fires
    during a test or while another modal is up, and requires the modal to fit.
    """
    if prompted or testing or modal_open:
        return False
    if not (info and info.get("update_available") and info.get("latest")):
        return False
    if info.get("prompted") == info.get("latest") and not info.get("remind"):
        return False
    if max_y < 16 or min(76, max_x - 6) < 48:
        return False
    return True


def release_notes_enabled() -> bool:
    """True when the popup should offer the release-notes link."""
    if SHOW_RELEASE_NOTES:
        return True
    return os.environ.get(RELEASE_NOTES_ENV, "").strip().lower() in ("1", "true", "yes", "on")


CLIPBOARD_COMMANDS = (
    ("pbcopy",),
    ("wl-copy",),
    ("xclip", "-selection", "clipboard"),
    ("xsel", "--clipboard", "--input"),
)


def copy_to_clipboard(text: str) -> bool:
    """Copy text to the system clipboard, returning True on success.

    Tries the platform clipboard tools in order without a shell; missing tools
    and failures are skipped so this never raises or blocks the UI.
    """
    for cmd in CLIPBOARD_COMMANDS:
        try:
            proc = subprocess.run(
                list(cmd),
                input=text.encode("utf-8"),
                stdout=subprocess.DEVNULL,
                stderr=subprocess.DEVNULL,
                timeout=2,
            )
        except (OSError, subprocess.SubprocessError):
            continue
        if proc.returncode == 0:
            return True
    return False


def open_url(url: str) -> bool:
    """Open a URL in the default browser without blocking the caller."""
    opener = "open" if platform.system() == "Darwin" else "xdg-open"
    try:
        subprocess.Popen(
            [opener, url],
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
            start_new_session=True,
        )
    except OSError:
        return False
    return True


def remember_update_prompt(
    version: str, *, remind: bool = False, cache_path: Path = UPDATE_CACHE_PATH
) -> None:
    """Persist the update popup state for `version`.

    Marks the version as already shown so it will not auto-open again, and
    optionally opts into a one-shot reminder for the next launch.
    """
    if not version:
        return
    cached = _read_update_cache(cache_path) or {}
    cached.setdefault("latest", version)
    cached.setdefault("checked_at", int(time.time()))
    cached["prompted"] = version
    if remind:
        cached["remind"] = True
    else:
        cached.pop("remind", None)
    _write_update_cache(cached, cache_path)


CONFIG_PATH = Path.home() / ".blip" / "config.json"
CONFIG_ENV = "BLIP_CONFIG"
CONFIG_KEYS = ("size", "privacy", "color", "unicode", "db", "update_interval", "theme")
THEME_ENV = "BLIP_THEME"
THEMES: dict[str, dict[str, int]] = {
    "default": {
        "accent": 39, "down": 42, "up": 141, "warn": 214, "muted": 244,
        "select_fg": 255, "select_bg": 237, "white": 255,
    },
    "catppuccin": {
        "accent": 117, "down": 114, "up": 183, "warn": 216, "muted": 245,
        "select_fg": 255, "select_bg": 238, "white": 255,
    },
    "dracula": {
        "accent": 117, "down": 84, "up": 141, "warn": 215, "muted": 103,
        "select_fg": 255, "select_bg": 238, "white": 255,
    },
    "tokyo-night": {
        "accent": 111, "down": 114, "up": 176, "warn": 215, "muted": 244,
        "select_fg": 255, "select_bg": 237, "white": 254,
    },
    "nord": {
        "accent": 110, "down": 108, "up": 139, "warn": 222, "muted": 244,
        "select_fg": 255, "select_bg": 238, "white": 255,
    },
    "gruvbox": {
        "accent": 108, "down": 142, "up": 175, "warn": 214, "muted": 245,
        "select_fg": 230, "select_bg": 239, "white": 223,
    },
    "solarized-dark": {
        "accent": 33, "down": 64, "up": 61, "warn": 136, "muted": 242,
        "select_fg": 254, "select_bg": 236, "white": 247,
    },
    "solarized-light": {
        "accent": 33, "down": 64, "up": 61, "warn": 166, "muted": 245,
        "select_fg": 235, "select_bg": 254, "white": 238,
    },
}
THEME_ORDER = tuple(THEMES.keys())
ACTIVE_THEME = "default"


def set_theme(name: str) -> str:
    """Set the active color theme globally, returning the normalized theme name."""
    global ACTIVE_THEME
    norm = str(name or "default").strip().lower()
    ACTIVE_THEME = norm if norm in THEMES else "default"
    return ACTIVE_THEME


def config_path() -> Path:
    """Return the config location, honoring BLIP_CONFIG."""
    raw = os.environ.get(CONFIG_ENV, "").strip()
    return Path(raw).expanduser() if raw else CONFIG_PATH


def load_config(path: Path | None = None) -> tuple[dict, list[str]]:
    """Load and validate ~/.blip/config.json.

    Returns (settings, issues). A missing file is fine. Unknown or invalid
    keys are reported and skipped so a bad config never prevents blip from
    running; --doctor surfaces the same issues.
    """
    target = path or config_path()
    try:
        raw = target.read_text(encoding="utf-8")
    except FileNotFoundError:
        return {}, []
    except OSError as exc:
        return {}, [f"could not read {target}: {exc}"]
    try:
        data = json.loads(raw)
    except ValueError as exc:
        return {}, [f"{target} is not valid JSON: {exc}"]
    if not isinstance(data, dict):
        return {}, [f"{target} must contain a JSON object"]

    settings: dict = {}
    issues: list[str] = []
    for key, value in data.items():
        if key not in CONFIG_KEYS:
            issues.append(f"unknown key {key!r}")
            continue
        if key == "size":
            if isinstance(value, int) and value in (25, 50, 100):
                settings[key] = value
            else:
                issues.append("size must be 25, 50, or 100")
        elif key in ("privacy", "color", "unicode"):
            if isinstance(value, bool):
                settings[key] = value
            else:
                issues.append(f"{key} must be true or false")
        elif key == "db":
            if isinstance(value, str) and value.strip():
                settings[key] = value.strip()
            else:
                issues.append("db must be a non-empty path string")
        elif key == "update_interval":
            if isinstance(value, int) and value >= 0:
                settings[key] = value
            elif isinstance(value, str) and re.fullmatch(r"\d+\s*[smhd]?", value.strip().lower()):
                settings[key] = value.strip().lower()
            else:
                issues.append("update_interval must be seconds or 30s/15m/24h/7d")
        elif key == "theme":
            if isinstance(value, str) and value.strip().lower() in THEMES:
                settings[key] = value.strip().lower()
            else:
                issues.append(f"theme must be one of {', '.join(THEME_ORDER)}")
    return settings, issues


def resolve_settings(args: argparse.Namespace, config: dict) -> dict:
    """Resolve CLI > environment > config > terminal detection > defaults."""
    if args.unicode is not None:
        use_unicode = args.unicode
    elif os.environ.get("BLIP_NO_UNICODE", "").strip().lower() in ("1", "true", "yes", "on"):
        use_unicode = False
    elif "unicode" in config:
        use_unicode = bool(config["unicode"])
    else:
        use_unicode = terminal_supports_unicode()
    env_theme = os.environ.get(THEME_ENV, "").strip().lower()
    arg_theme = getattr(args, "theme", None)
    if arg_theme is not None:
        norm_theme = str(arg_theme).strip().lower()
        theme = norm_theme if norm_theme in THEMES else "default"
    elif env_theme in THEMES:
        theme = env_theme
    elif "theme" in config:
        theme = str(config["theme"])
    else:
        theme = "default"
    return {
        "size": args.size if args.size is not None else config.get("size", 25),
        "db": args.db if args.db is not None else Path(config.get("db", str(DB_PATH))).expanduser(),
        "privacy": args.privacy if args.privacy is not None else config.get("privacy", False),
        "no_color": args.no_color if args.no_color is not None else not config.get("color", True),
        "unicode": use_unicode,
        "theme": theme,
    }


class TestCancelled(Exception):
    """Raised inside a worker when the user cancels a running test."""


class SpeedTestRunner:
    """Headless network metadata & speed test engine shared by TUI and CLI modes."""

    def __init__(self) -> None:
        self.phase = "idle"  # idle | ping | download | upload | done | error
        self.progress = 0.0
        self.status = "Ready — Press [r] to run speed test"
        self.ping_val = "--"
        self.down_val = "--"
        self.up_val = "--"
        self.live_down_samples: list[float] = []
        self.live_up_samples: list[float] = []

        # Connection & Edge Metadata
        self.isp = "Detecting ISP..."
        self.asn = ""
        self.location = "Detecting location..."
        self.ip = "..."
        self.colo_code = "--"
        self.colo_display = "Detecting..."
        self.edge_server = "speed.cloudflare.com (Anycast)"
        self.tls_version = "TLS 1.3"
        self.iface_summary = "Detecting..."
        self.iface_type = "Unknown"
        self.vpn_name = ""
        self.lan_ip = "..."

        self.state_lock = threading.Lock()
        self.cancel_event = threading.Event()

    def cancel(self) -> None:
        """Request cancellation of the active test."""
        self.cancel_event.set()

    def _sample_live_rate(
        self,
        samples: list[float],
        last_t: float,
        last_bytes: int,
        total_bytes: int,
        now: float,
        min_interval: float = 0.10,
    ) -> tuple[float, int]:
        """Record an interval Mbps sample every min_interval seconds under state_lock."""
        dt = now - last_t
        if dt < min_interval:
            return last_t, last_bytes
        mbps = ((total_bytes - last_bytes) * 8) / (dt * 1_000_000)
        with self.state_lock:
            samples.append(mbps)
            if len(samples) > 64:
                del samples[:-64]
        return now, total_bytes

    def _classify_physical_iface(self, iface: str, sys_name: str) -> tuple[str, str]:
        low = iface.lower()
        if not iface:
            return "Default Route", "Network"
        if sys_name == "Linux" and (Path(f"/sys/class/net/{iface}/wireless").exists() or low.startswith("wl")):
            return f"Wi-Fi ({iface})", "Wi-Fi"
        if sys_name == "Darwin":
            iface_type = "Wi-Fi" if iface == "en0" else ("Ethernet" if iface.startswith("en") else "Network")
            try:
                ports = subprocess.check_output(
                    ["networksetup", "-listallhardwareports"], stderr=subprocess.DEVNULL, text=True, timeout=2
                )
                m = re.search(rf"Hardware Port:\s*(.+?)\nDevice:\s*{re.escape(iface)}\b", ports)
                if m:
                    port_name = m.group(1).strip()
                    iface_type = (
                        "Wi-Fi"
                        if "Wi-Fi" in port_name
                        else ("Ethernet" if "Ethernet" in port_name or "LAN" in port_name else port_name)
                    )
            except Exception:
                pass
            return f"{iface_type} ({iface})", iface_type
        if low.startswith(("en", "eth")):
            return f"Ethernet ({iface})", "Ethernet"
        if low.startswith(("wwan", "rmnet", "usb")):
            return f"Cellular ({iface})", "Cellular"
        return iface, "Network"

    def _detect_local_interface(self) -> tuple[str, str, str, str]:
        """
        Detects active physical interface and VPN tunnel separately.
        Returns `(iface_summary, iface_type, vpn_name, lan_ip)` where `vpn_name` is `""` if no VPN is active.
        """
        lan_ip = "Unavailable"
        try:
            sock = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
            sock.settimeout(1.0)
            sock.connect(("1.1.1.1", 80))
            lan_ip = sock.getsockname()[0]
            sock.close()
        except Exception:
            pass

        sys_name = platform.system()
        default_iface = ""
        physical_fallback = ""
        active_tunnels: list[str] = []

        if sys_name == "Linux":
            try:
                with open("/proc/net/route", encoding="utf-8") as f:
                    for line in f.readlines()[1:]:
                        parts = line.strip().split()
                        if len(parts) >= 4 and parts[1] == "00000000" and (int(parts[3], 16) & 2):
                            cand = parts[0]
                            if not default_iface:
                                default_iface = cand
                            if not cand.lower().startswith(VPN_PREFIXES) and not physical_fallback:
                                physical_fallback = cand
            except Exception:
                pass

            if not default_iface:
                try:
                    out = subprocess.check_output(
                        ["ip", "route", "get", "1.1.1.1"], stderr=subprocess.DEVNULL, text=True, timeout=2
                    )
                    m = re.search(r"\bdev\s+(\S+)", out)
                    if m:
                        default_iface = m.group(1)
                except Exception:
                    pass

            try:
                for net_if in sorted(os.listdir("/sys/class/net")):
                    if net_if == "lo":
                        continue
                    oper = Path(f"/sys/class/net/{net_if}/operstate")
                    state = oper.read_text().strip() if oper.exists() else "unknown"
                    if net_if.lower().startswith(VPN_PREFIXES):
                        if state in ("up", "unknown"):
                            active_tunnels.append(net_if)
                    elif not physical_fallback and state == "up":
                        physical_fallback = net_if
            except Exception:
                pass

        elif sys_name == "Darwin":
            try:
                out = subprocess.check_output(
                    ["route", "-n", "get", "1.1.1.1"], stderr=subprocess.DEVNULL, text=True, timeout=2
                )
                m = re.search(r"interface:\s*(\S+)", out)
                if m:
                    default_iface = m.group(1)
            except Exception:
                pass

            try:
                if_out = subprocess.check_output(
                    ["ifconfig"], stderr=subprocess.DEVNULL, text=True, timeout=2
                )
                cur_if = ""
                for line in if_out.splitlines():
                    if line and not line[0].isspace():
                        cur_if = line.split(":", 1)[0]
                    elif cur_if and "inet " in line and "127.0.0.1" not in line:
                        if cur_if.lower().startswith(VPN_PREFIXES):
                            if cur_if not in active_tunnels:
                                active_tunnels.append(cur_if)
                        elif not physical_fallback and cur_if.startswith("en"):
                            physical_fallback = cur_if
            except Exception:
                pass

        vpn_name = ""
        phys_iface = default_iface

        if default_iface.lower().startswith(VPN_PREFIXES):
            vpn_name = default_iface
            phys_iface = physical_fallback
        elif active_tunnels:
            vpn_name = active_tunnels[0]

        if phys_iface:
            iface_summary, iface_type = self._classify_physical_iface(phys_iface, sys_name)
        elif vpn_name:
            iface_summary, iface_type = "Tunnel Route", "Tunnel"
        else:
            iface_summary, iface_type = "Default Route", "Network"

        return iface_summary, iface_type, vpn_name, lan_ip

    def _https_conn(self, host: str, timeout: float = 20.0) -> http.client.HTTPSConnection:
        ctx = _create_ssl_context()
        return http.client.HTTPSConnection(host, timeout=timeout, context=ctx)

    def _extract_tls_version(self, conn: http.client.HTTPSConnection) -> str:
        try:
            if conn.sock and hasattr(conn.sock, "version"):
                ver = conn.sock.version()
                if ver:
                    return str(ver).replace("TLSv", "TLS ")
        except Exception:
            pass
        return "TLS 1.3"

    def _fetch_network_meta(self) -> None:
        summary, iface_type, vpn_name, lan_ip = self._detect_local_interface()
        with self.state_lock:
            self.iface_summary = summary
            self.iface_type = iface_type
            self.vpn_name = vpn_name
            self.lan_ip = lan_ip

        try:
            conn = self._https_conn("speed.cloudflare.com", timeout=8.0)
            conn.request("GET", "/meta", headers=BROWSER_HEADERS)
            resp = conn.getresponse()
            tls_ver = self._extract_tls_version(conn)
            raw = resp.read().decode("utf-8", errors="ignore")
            conn.close()
            if resp.status == 200:
                data = json.loads(raw)
                asn_raw = data.get("asn")
                asn_str = f"AS{asn_raw}" if asn_raw else ""
                isp = str(data.get("asOrganization") or asn_str or "Unknown ISP")
                loc_parts = [str(p) for p in (data.get("city"), data.get("region"), data.get("country")) if p]
                location = ", ".join(loc_parts) if loc_parts else "Unknown Location"
                colo_code, colo_disp = parse_colo_info(data.get("colo"))
                with self.state_lock:
                    self.isp = isp
                    self.asn = asn_str
                    self.location = location
                    self.ip = str(data.get("clientIp") or "Unknown")
                    self.colo_code = colo_code
                    self.colo_display = colo_disp
                    self.edge_server = "speed.cloudflare.com (Anycast)"
                    self.tls_version = tls_ver
                return
        except Exception:
            pass

        try:
            conn = self._https_conn("ipinfo.io", timeout=8.0)
            conn.request("GET", "/json", headers={"User-Agent": BROWSER_HEADERS["User-Agent"]})
            resp = conn.getresponse()
            tls_ver = self._extract_tls_version(conn)
            raw = resp.read().decode("utf-8", errors="ignore")
            conn.close()
            if resp.status == 200:
                data = json.loads(raw)
                org = str(data.get("org") or "Unknown ISP")
                if org.startswith("AS") and " " in org:
                    asn_str, isp = org.split(" ", 1)
                else:
                    asn_str, isp = "", org
                loc_parts = [str(p) for p in (data.get("city"), data.get("region"), data.get("country")) if p]
                colo_code, colo_disp = parse_colo_info("Fallback")
                with self.state_lock:
                    self.isp = isp
                    self.asn = asn_str
                    self.location = ", ".join(loc_parts) if loc_parts else "Unknown"
                    self.ip = str(data.get("ip") or "Unknown")
                    self.colo_code = colo_code
                    self.colo_display = colo_disp
                    self.tls_version = tls_ver
                return
        except Exception:
            pass

        with self.state_lock:
            if self.isp == "Detecting ISP...":
                self.isp = "Unavailable"
                self.location = "Unknown"

    def _run_cloudflare_test(self, down_bytes: int, up_bytes: int) -> tuple[float, float, float, float, float]:
        conn = self._https_conn("speed.cloudflare.com", timeout=35.0)
        try:
            with self.state_lock:
                self.phase = "ping"
                self.status = "Measuring latency (ping)..."
                self.progress = 0.12
                self.edge_server = "speed.cloudflare.com (Anycast)"

            conn.request("GET", "/__down?bytes=0", headers=BROWSER_HEADERS)
            warm = conn.getresponse()
            tls_ver = self._extract_tls_version(conn)
            warm.read()
            if warm.status == 403:
                raise PermissionError("Cloudflare returned 403")
            if warm.status >= 400:
                raise RuntimeError(f"HTTP {warm.status}")

            with self.state_lock:
                self.tls_version = tls_ver

            pings = []
            for i in range(4):
                t0 = time.perf_counter()
                conn.request("GET", "/__down?bytes=0", headers=BROWSER_HEADERS)
                r = conn.getresponse()
                r.read()
                pings.append((time.perf_counter() - t0) * 1000)
                with self.state_lock:
                    self.progress = 0.14 + (i + 1) * 0.04
            ping_ms = sorted(pings)[len(pings) // 2]
            with self.state_lock:
                self.ping_val = f"{ping_ms:.1f}"

            # Download Phase
            down_mb_target = down_bytes / 1_000_000
            with self.state_lock:
                self.phase = "download"
                self.status = f"Testing download throughput ({down_mb_target:.0f} MB)..."
            t0 = time.perf_counter()
            conn.request("GET", f"/__down?bytes={down_bytes}", headers=BROWSER_HEADERS)
            resp = conn.getresponse()
            if resp.status >= 400:
                raise RuntimeError(f"Download HTTP {resp.status}")

            received = 0
            sample_t, sample_bytes = t0, 0
            while chunk := resp.read(65536):
                if self.cancel_event.is_set():
                    raise TestCancelled
                received += len(chunk)
                now = time.perf_counter()
                sample_t, sample_bytes = self._sample_live_rate(
                    self.live_down_samples, sample_t, sample_bytes, received, now
                )
                elapsed = max(now - t0, 0.001)
                live_mbps = (received * 8) / (elapsed * 1_000_000)
                frac = min(received / down_bytes, 1.0)
                with self.state_lock:
                    self.down_val = f"{live_mbps:.2f}"
                    self.progress = 0.30 + frac * 0.35
            down_elapsed = max(time.perf_counter() - t0, 0.001)
            down_mbps = (received * 8) / (down_elapsed * 1_000_000)
            actual_down_mb = received / 1_000_000

            # Upload Phase
            if self.cancel_event.is_set():
                raise TestCancelled
            up_mb_target = up_bytes / 1_000_000
            with self.state_lock:
                self.phase = "upload"
                self.status = f"Testing upload throughput ({up_mb_target:.0f} MB)..."
            chunk_data = b"0" * 131072
            sent = 0
            t0 = time.perf_counter()

            conn.putrequest("POST", "/__up")
            for k, v in BROWSER_HEADERS.items():
                conn.putheader(k, v)
            conn.putheader("Content-Type", "application/octet-stream")
            conn.putheader("Content-Length", str(up_bytes))
            conn.endheaders()

            while sent < up_bytes:
                if self.cancel_event.is_set():
                    raise TestCancelled
                to_send = min(len(chunk_data), up_bytes - sent)
                conn.send(chunk_data[:to_send])
                sent += to_send
                now = time.perf_counter()
                if sent == to_send:
                    sample_t, sample_bytes = t0, 0
                sample_t, sample_bytes = self._sample_live_rate(
                    self.live_up_samples, sample_t, sample_bytes, sent, now
                )
                elapsed = max(now - t0, 0.001)
                live_up = (sent * 8) / (elapsed * 1_000_000)
                frac = min(sent / up_bytes, 1.0)
                with self.state_lock:
                    self.up_val = f"{live_up:.2f}"
                    self.progress = 0.65 + frac * 0.33

            up_resp = conn.getresponse()
            up_resp.read()
            if up_resp.status >= 400:
                raise RuntimeError(f"Upload HTTP {up_resp.status}")
            up_elapsed = max(time.perf_counter() - t0, 0.001)
            up_mbps = (sent * 8) / (up_elapsed * 1_000_000)
            actual_up_mb = sent / 1_000_000

            return ping_ms, down_mbps, up_mbps, actual_down_mb, actual_up_mb
        finally:
            conn.close()

    def _run_fallback_test(self, down_bytes: int, up_bytes: int) -> tuple[float, float, float, float, float]:
        host = "nbg1-speed.hetzner.com"
        conn = self._https_conn(host, timeout=35.0)
        try:
            colo_code, colo_disp = parse_colo_info("HETZNER")
            with self.state_lock:
                self.phase = "ping"
                self.status = "Using fallback server (Hetzner) — Ping..."
                self.colo_code = colo_code
                self.colo_display = colo_disp
                self.edge_server = "nbg1-speed.hetzner.com (Fallback)"

            pings = []
            for i in range(4):
                t0 = time.perf_counter()
                conn.request("HEAD", "/100MB.bin", headers={"User-Agent": BROWSER_HEADERS["User-Agent"]})
                r = conn.getresponse()
                tls_ver = self._extract_tls_version(conn)
                r.read()
                pings.append((time.perf_counter() - t0) * 1000)
                with self.state_lock:
                    self.tls_version = tls_ver
                    self.progress = 0.15 + (i + 1) * 0.04
            ping_ms = sorted(pings)[len(pings) // 2]
            target_down = min(down_bytes, 100_000_000)
            with self.state_lock:
                self.ping_val = f"{ping_ms:.1f}"
                self.phase = "download"
                self.status = f"Using fallback server — Testing download ({target_down / 1_000_000:.0f} MB)..."

            t0 = time.perf_counter()
            conn.request(
                "GET",
                "/100MB.bin",
                headers={
                    "User-Agent": BROWSER_HEADERS["User-Agent"],
                    "Range": f"bytes=0-{target_down - 1}",
                },
            )
            resp = conn.getresponse()
            received = 0
            sample_t, sample_bytes = t0, 0
            while chunk := resp.read(65536):
                if self.cancel_event.is_set():
                    raise TestCancelled
                received += len(chunk)
                now = time.perf_counter()
                sample_t, sample_bytes = self._sample_live_rate(
                    self.live_down_samples, sample_t, sample_bytes, received, now
                )
                elapsed = max(now - t0, 0.001)
                live_mbps = (received * 8) / (elapsed * 1_000_000)
                frac = min(received / target_down, 1.0)
                with self.state_lock:
                    self.down_val = f"{live_mbps:.2f}"
                    self.progress = 0.32 + frac * 0.50
            down_elapsed = max(time.perf_counter() - t0, 0.001)
            down_mbps = (received * 8) / (down_elapsed * 1_000_000)
            actual_down_mb = received / 1_000_000

            target_up = min(up_bytes, 15_000_000)
            if self.cancel_event.is_set():
                raise TestCancelled
            with self.state_lock:
                self.phase = "upload"
                self.status = f"Using fallback server — Testing upload ({target_up / 1_000_000:.0f} MB)..."
            up_conn = self._https_conn("postman-echo.com", timeout=35.0)
            chunk_data = b"0" * 131072
            sent = 0
            t0 = time.perf_counter()
            up_conn.putrequest("POST", "/post")
            up_conn.putheader("User-Agent", BROWSER_HEADERS["User-Agent"])
            up_conn.putheader("Content-Type", "application/octet-stream")
            up_conn.putheader("Content-Length", str(target_up))
            up_conn.endheaders()
            sample_t, sample_bytes = t0, 0
            while sent < target_up:
                if self.cancel_event.is_set():
                    raise TestCancelled
                to_send = min(len(chunk_data), target_up - sent)
                up_conn.send(chunk_data[:to_send])
                sent += to_send
                now = time.perf_counter()
                sample_t, sample_bytes = self._sample_live_rate(
                    self.live_up_samples, sample_t, sample_bytes, sent, now
                )
                elapsed = max(now - t0, 0.001)
                with self.state_lock:
                    self.up_val = f"{(sent * 8) / (elapsed * 1_000_000):.2f}"
                    self.progress = 0.82 + min(sent / target_up, 1.0) * 0.16
            up_r = up_conn.getresponse()
            up_r.read()
            up_conn.close()
            up_mbps = (sent * 8) / (max(time.perf_counter() - t0, 0.001) * 1_000_000)
            actual_up_mb = sent / 1_000_000
            return ping_ms, down_mbps, up_mbps, actual_down_mb, actual_up_mb
        finally:
            conn.close()


class BlipTUI(SpeedTestRunner):
    C_ACCENT = 1    # Electric Sky Blue (Interface, Edge & UI Accents)
    C_DOWN = 2      # Emerald Green (Download)
    C_UP = 3        # Soft Violet (Upload)
    C_WARN = 4      # Warm Amber (Latency / Ping & Alerts)
    C_MUTED = 5     # Slate Gray
    C_SELECT = 6    # Selected Row Highlight
    C_WHITE = 7     # Crisp Platinum White (Logo, Connection Profile, ISP Column)

    def __init__(
        self,
        stdscr: curses.window,
        size_preset_idx: int = 0,
        privacy_mode: bool = False,
        db_path: Path = DB_PATH,
        check_updates: bool = True,
        theme: str = "default",
    ) -> None:
        super().__init__()
        self.stdscr = stdscr
        self.store = HistoryStore(db_path)
        self.rows: list[tuple] = []
        self.selected_idx = 0
        self.scroll_offset = 0

        self.is_testing = False
        self.privacy_mode = privacy_mode
        self.trend_mode = "speed"  # speed | ping
        self.theme_name = theme if theme in THEMES else "default"
        self.detail_modal_open = False
        self.update_modal_open = False
        self.update_prompted = False
        self.update_info: dict | None = None
        self.size_preset_idx = size_preset_idx
        self.anim_tick = 0
        self.last_down_mb = SIZE_PRESETS[size_preset_idx][1] / 1_000_000
        self.last_up_mb = SIZE_PRESETS[size_preset_idx][2] / 1_000_000

        self._setup_colors()
        self.stdscr.timeout(80)
        self.reload_history()

        threading.Thread(target=self._fetch_network_meta, daemon=True).start()
        if check_updates and auto_update_check_enabled():
            threading.Thread(target=self._update_worker, daemon=True).start()

    def _update_worker(self) -> None:
        """Check for a newer release in the background; never blocks the UI."""
        try:
            info = check_for_update()
        except Exception:
            return
        with self.state_lock:
            self.update_info = info

    def _setup_colors(self) -> None:
        curses.curs_set(0)
        curses.use_default_colors()
        if curses.COLORS >= 256:
            palette = THEMES.get(self.theme_name, THEMES["default"])
            curses.init_pair(self.C_ACCENT, palette["accent"], -1)
            curses.init_pair(self.C_DOWN, palette["down"], -1)
            curses.init_pair(self.C_UP, palette["up"], -1)
            curses.init_pair(self.C_WARN, palette["warn"], -1)
            curses.init_pair(self.C_MUTED, palette["muted"], -1)
            curses.init_pair(self.C_SELECT, palette["select_fg"], palette["select_bg"])
            curses.init_pair(self.C_WHITE, palette["white"], -1)
        else:
            curses.init_pair(self.C_ACCENT, curses.COLOR_CYAN, -1)
            curses.init_pair(self.C_DOWN, curses.COLOR_GREEN, -1)
            curses.init_pair(self.C_UP, curses.COLOR_MAGENTA, -1)
            curses.init_pair(self.C_WARN, curses.COLOR_YELLOW, -1)
            curses.init_pair(self.C_MUTED, curses.COLOR_WHITE, -1)
            curses.init_pair(self.C_SELECT, curses.COLOR_BLACK, curses.COLOR_CYAN)
            curses.init_pair(self.C_WHITE, curses.COLOR_WHITE, -1)

    def _active_color(self, phase: str) -> int:
        if phase == "ping":
            return self.C_WARN
        if phase in ("download", "done"):
            return self.C_DOWN
        if phase == "upload":
            return self.C_UP
        if phase == "error":
            return self.C_WARN
        return self.C_WHITE

    def reload_history(self) -> None:
        self.rows = self.store.fetch_all()
        if self.rows:
            self.selected_idx = min(self.selected_idx, len(self.rows) - 1)
        else:
            self.selected_idx = 0
            self.detail_modal_open = False

    def run_speed_test_worker(self) -> None:
        self.cancel_event.clear()
        try:
            with self.state_lock:
                _, down_bytes, up_bytes = SIZE_PRESETS[self.size_preset_idx]
                self.phase = "ping"
                self.progress = 0.05
                self.ping_val = "..."
                self.down_val = "..."
                self.up_val = "..."
                self.live_down_samples = []
                self.live_up_samples = []
                self.status = "Refreshing network & ISP metadata..."

            self._fetch_network_meta()

            try:
                ping_ms, down_mbps, up_mbps, down_mb, up_mb = self._run_cloudflare_test(down_bytes, up_bytes)
            except PermissionError:
                ping_ms, down_mbps, up_mbps, down_mb, up_mb = self._run_fallback_test(down_bytes, up_bytes)

            with self.state_lock:
                isp, location, ip, iface, vpn, edge = (
                    self.isp,
                    self.location,
                    self.ip,
                    self.iface_summary,
                    self.vpn_name,
                    self.colo_display,
                )

            self.store.save(ping_ms, down_mbps, up_mbps, isp, location, ip, iface, vpn, down_mb, up_mb, edge)

            with self.state_lock:
                self.down_val = f"{down_mbps:.2f}"
                self.up_val = f"{up_mbps:.2f}"
                self.last_down_mb = down_mb
                self.last_up_mb = up_mb
                self.progress = 1.0
                self.phase = "done"
                db_path = self.store.db_path
                try:
                    db_display = f"~/{db_path.relative_to(Path.home())}"
                except ValueError:
                    db_display = str(db_path)
                self.status = f"Complete ({down_mb:.0f} MB ↓ / {up_mb:.0f} MB ↑) — Saved to {db_display}"
                self.reload_history()
                self.selected_idx = 0
                self.scroll_offset = 0
        except TestCancelled:
            with self.state_lock:
                self.phase = "idle"
                self.status = "Test cancelled"
                self.progress = 0.0
                self.ping_val = "--"
                self.down_val = "--"
                self.up_val = "--"
        except Exception as exc:
            with self.state_lock:
                self.phase = "error"
                self.status = f"Test failed: {exc}"
                self.progress = 0.0
        finally:
            with self.state_lock:
                self.is_testing = False

    def put(self, y: int, x: int, text: str, attr: int = 0, max_w: int | None = None) -> None:
        max_y, max_x = self.stdscr.getmaxyx()
        text = to_ascii(text)
        if 0 <= y < max_y and 0 <= x < max_x:
            limit = max_x - x - 1
            if max_w is not None:
                limit = min(limit, max_w)
            if limit > 0:
                try:
                    self.stdscr.addstr(y, x, text[:limit], attr)
                except curses.error:
                    pass

    def draw_box(
        self, y: int, x: int, h: int, w: int, title: str = "", border_attr: int = 0, fill_bg: bool = False
    ) -> None:
        if h < 2 or w < 4:
            return
        self.put(y, x, "╭" + "─" * (w - 2) + "╮", border_attr)
        for row in range(1, h - 1):
            if fill_bg:
                self.put(y + row, x + 1, " " * (w - 2), 0)
            self.put(y + row, x, "│", border_attr)
            self.put(y + row, x + w - 1, "│", border_attr)
        self.put(y + h - 1, x, "╰" + "─" * (w - 2) + "╯", border_attr)
        if title and w > len(title) + 5:
            self.put(y, x + 2, f" {title} ", border_attr | curses.A_BOLD)

    def _render_thick_bar(self, width: int, progress: float) -> str:
        return render_thick_bar(width, progress)

    def _split_legacy_iface_vpn(self, raw_iface: str, raw_vpn: str) -> tuple[str, str]:
        """Handles both dedicated `vpn` columns and older rows formatted as `'Wi-Fi (en0) + VPN(utun0)'`."""
        return split_legacy_iface_vpn(raw_iface, raw_vpn)

    def _draw_header_trends(
        self,
        y: int,
        x: int,
        w: int,
        rows: list[tuple],
        selected_idx: int,
        trend_mode: str = "speed",
        is_testing: bool = False,
        live_down: list[float] | None = None,
        live_up: list[float] | None = None,
        phase: str = "idle",
        ping_v: str = "--",
        down_v: str = "--",
        up_v: str = "--",
    ) -> None:
        """Compact 5-line braille Trends widget tucked into the top-right header."""
        if is_testing:
            title = "LIVE TRENDS"
        elif trend_mode == "ping":
            title = "LATENCY TRENDS"
        else:
            title = "SPEED TRENDS"
        self.draw_box(y, x, 5, w, title, curses.color_pair(self.C_ACCENT))
        inner_w = w - 4
        if inner_w < 16:
            return

        spark_w = max(6, inner_w - 11)
        samples_per_cell = 2 if USE_UNICODE else 1
        max_samples = spark_w * samples_per_cell

        def draw_spark_row(
            row_y: int,
            label: str,
            vals: list[float],
            color_id: int,
            sel_cell: int = -1,
            pad_left: int = 0,
            empty_msg: str = "",
            relative: bool = False,
        ) -> None:
            self.put(row_y, x + 2, f"{label} ", curses.color_pair(color_id) | curses.A_BOLD, 2)
            if not vals and empty_msg:
                self.put(row_y, x + 4, empty_msg, curses.color_pair(self.C_MUTED), inner_w - 2)
                return
            peak = max(vals) if vals else 1.0
            scale = peak if peak > 0 else 1.0
            floor = min(vals) if (relative and vals and peak > min(vals)) else 0.0
            chars = render_sparkline(vals, scale, floor=floor)
            for idx, ch in enumerate(chars):
                is_sel = idx == sel_cell
                attr = curses.color_pair(color_id) | (curses.A_BOLD | curses.A_REVERSE if is_sel else 0)
                self.put(row_y, x + 4 + pad_left + idx, ch, attr, 1)
            peak_num = f"{peak:>3.0f}"
            max_x = x + w - 2 - 4 - len(peak_num)
            self.put(row_y, max_x, "max ", curses.color_pair(self.C_MUTED), 4)
            self.put(row_y, max_x + 4, peak_num, curses.color_pair(color_id), len(peak_num))

        if is_testing:
            d_samples = (live_down or [])[-max_samples:]
            u_samples = (live_up or [])[-max_samples:]
            d_cells = (len(d_samples) + samples_per_cell - 1) // samples_per_cell
            u_cells = (len(u_samples) + samples_per_cell - 1) // samples_per_cell
            draw_spark_row(
                y + 1, "↓", d_samples, self.C_DOWN, pad_left=spark_w - d_cells, empty_msg="waiting..."
            )
            draw_spark_row(
                y + 2, "↑", u_samples, self.C_UP, pad_left=spark_w - u_cells, empty_msg="waiting..."
            )
            self.put(y + 3, x + 2, "LIVE", curses.color_pair(self.C_ACCENT) | curses.A_BOLD, 4)
            if phase == "ping":
                p_txt = f"ping {ping_v}ms"
                self.put(y + 3, x + w - 2 - len(p_txt), p_txt, curses.color_pair(self.C_WARN), len(p_txt))
            else:
                d_txt = f"↓{down_v} "
                u_txt = f"↑{up_v}"
                rx = x + w - 2 - len(d_txt) - len(u_txt)
                self.put(y + 3, rx, d_txt, curses.color_pair(self.C_DOWN), len(d_txt))
                self.put(y + 3, rx + len(d_txt), u_txt, curses.color_pair(self.C_UP), len(u_txt))
            return

        if not rows:
            self.put(y + 2, x + 2, "No history yet", curses.color_pair(self.C_MUTED), inner_w)
            return

        sample_count = min(len(rows), max_samples)
        recent = list(reversed(rows[:sample_count]))
        offset = sample_count % samples_per_cell
        cell_count = (sample_count + samples_per_cell - 1) // samples_per_cell
        sel_cell_idx = (
            ((sample_count - 1 - selected_idx) + offset) // samples_per_cell
            if selected_idx < sample_count
            else -1
        )
        pad_left = spark_w - cell_count

        if trend_mode == "ping":
            pings = [float(r[2]) for r in recent]
            jitters = [0.0 if i == 0 else abs(pings[i] - pings[i - 1]) for i in range(len(pings))]
            draw_spark_row(
                y + 1, "P", pings, self.C_WARN, sel_cell=sel_cell_idx, pad_left=pad_left, relative=True
            )
            draw_spark_row(y + 2, "J", jitters, self.C_ACCENT, sel_cell=sel_cell_idx, pad_left=pad_left)
        else:
            draw_spark_row(
                y + 1, "↓", [r[3] for r in recent], self.C_DOWN, sel_cell=sel_cell_idx, pad_left=pad_left
            )
            draw_spark_row(
                y + 2, "↑", [r[4] for r in recent], self.C_UP, sel_cell=sel_cell_idx, pad_left=pad_left
            )

        sel = rows[selected_idx]
        if sel_cell_idx >= 0:
            self.put(
                y + 3,
                x + 4 + pad_left + sel_cell_idx,
                "▲",
                curses.color_pair(self.C_ACCENT) | curses.A_BOLD,
                1,
            )
        id_part = f"#{sel[0]} "
        if trend_mode == "ping":
            ping_part = f"{sel[2]:.1f}ms"
            rx = x + w - 2 - len(id_part) - len(ping_part)
            self.put(y + 3, rx, id_part, curses.color_pair(self.C_ACCENT), len(id_part))
            self.put(y + 3, rx + len(id_part), ping_part, curses.color_pair(self.C_WARN), len(ping_part))
        else:
            down_part = f"↓{sel[3]:.0f} "
            up_part = f"↑{sel[4]:.0f}"
            readout_len = len(id_part) + len(down_part) + len(up_part)
            rx = x + w - 2 - readout_len
            self.put(y + 3, rx, id_part, curses.color_pair(self.C_ACCENT), len(id_part))
            self.put(y + 3, rx + len(id_part), down_part, curses.color_pair(self.C_DOWN), len(down_part))
            self.put(y + 3, rx + len(id_part) + len(down_part), up_part, curses.color_pair(self.C_UP), len(up_part))

    def _draw_detail_modal(self, max_y: int, max_x: int, rows: list[tuple], privacy: bool) -> None:
        """Draws a centered modal dialog with full run details, Edge Node, Public IP, and navigation controls."""
        if not rows:
            return
        row = rows[self.selected_idx]
        r_id, tested_at, ping, down, up, r_isp, r_loc, r_ip, r_iface, r_vpn, r_down_mb, r_up_mb, r_edge = row

        modal_w = min(68, max_x - 6)
        modal_h = min(19, max_y - 4)
        if modal_w < 44 or modal_h < 16:
            return

        mx = (max_x - modal_w) // 2
        my = (max_y - modal_h) // 2
        inner_w = modal_w - 4

        title = f"RUN #{r_id} DETAILS ({self.selected_idx + 1}/{len(rows)})"
        self.draw_box(
            my, mx, modal_h, modal_w, title, curses.color_pair(self.C_ACCENT) | curses.A_BOLD, fill_bg=True
        )

        clean_iface, clean_vpn = self._split_legacy_iface_vpn(r_iface, r_vpn)
        disp_isp = "░░░░░░░░░░░░" if privacy else str(r_isp or "Unknown")
        disp_loc = "░░░░░░░░░░░░" if privacy else str(r_loc or "Unknown")
        disp_ip = "░░░.░░░.░░░.░░░" if privacy else (str(r_ip) if r_ip else "Unavailable")
        disp_iface = (clean_iface.split(" (", 1)[0] + " (░░░)") if (privacy and " (" in clean_iface) else clean_iface
        disp_vpn = ("░░░" if privacy else clean_vpn) if clean_vpn else ""
        disp_edge = format_edge_node(r_edge, privacy=privacy)

        fields = [
            ("Tested At", str(tested_at), self.C_WHITE),
            ("Latency (Ping)", f"{ping:.1f} ms", self.C_WARN),
            ("Download", f"{down:.2f} Mbps  ({r_down_mb:.0f} MB payload)", self.C_DOWN),
            ("Upload", f"{up:.2f} Mbps  ({r_up_mb:.0f} MB payload)", self.C_UP),
            ("Interface", disp_iface, self.C_ACCENT),
            ("VPN", disp_vpn, self.C_ACCENT),
            ("Edge Node", disp_edge, self.C_ACCENT),
            ("ISP", disp_isp, self.C_WHITE),
            ("Location", disp_loc, self.C_WHITE),
            ("Public IP", disp_ip, self.C_WARN if privacy else self.C_WHITE),
        ]

        label_col_w = 17
        for idx, (lbl, val, val_col) in enumerate(fields):
            fy = my + 2 + idx
            if fy >= my + modal_h - 3:
                break
            self.put(fy, mx + 2, f"{lbl:<{label_col_w}}:", curses.color_pair(self.C_MUTED), label_col_w + 1)
            if val:
                self.put(
                    fy,
                    mx + 2 + label_col_w + 2,
                    val,
                    curses.color_pair(val_col) | curses.A_BOLD,
                    inner_w - label_col_w - 2,
                )

        sep_y = my + modal_h - 3
        self.put(sep_y, mx + 2, "─" * inner_w, curses.color_pair(self.C_MUTED), inner_w)

        ctrl_y = my + modal_h - 2
        controls = [
            ("[←/↑]", "Prev", self.C_ACCENT),
            ("[→/↓]", "Next", self.C_ACCENT),
            ("[P]", "Privacy", self.C_WARN if privacy else self.C_ACCENT),
            ("[Esc/Enter]", "Close", self.C_WHITE),
        ]
        cx = mx + 2
        for k_txt, d_txt, k_col in controls:
            if cx + len(k_txt) + len(d_txt) + 2 > mx + modal_w - 2:
                break
            self.put(ctrl_y, cx, k_txt, curses.color_pair(k_col) | curses.A_BOLD)
            cx += len(k_txt) + 1
            self.put(ctrl_y, cx, d_txt, curses.color_pair(self.C_MUTED))
            cx += len(d_txt) + 2

    def _draw_update_modal(self, max_y: int, max_x: int) -> None:
        """Centered modal with the detected install channel's upgrade command."""
        info = self.update_info or {}
        latest = str(info.get("latest") or "unknown")
        url = str(info.get("url") or f"{RELEASES_URL}/latest")
        channel = detect_install_channel()
        command = upgrade_command(channel)
        label = CHANNEL_LABELS.get(channel, channel)

        modal_w = min(76, max_x - 6)
        inner_w = modal_w - 4
        if modal_w < 48 or max_y < 16:
            return

        release_notes = release_notes_enabled()
        command_lines = textwrap.wrap(command, width=max(20, inner_w)) or [command]
        url_lines = textwrap.wrap(url, width=max(20, inner_w)) if release_notes else []
        modal_h = min(12 + len(command_lines) + len(url_lines), max_y - 4)
        if modal_h < 10:
            return
        mx = (max_x - modal_w) // 2
        my = (max_y - modal_h) // 2
        self.draw_box(
            my,
            mx,
            modal_h,
            modal_w,
            "UPDATE AVAILABLE",
            curses.color_pair(self.C_WARN) | curses.A_BOLD,
            fill_bg=True,
        )

        ctrl_y = my + modal_h - 2
        y = my + 2
        fields = [
            ("Installed", f"v{VERSION}", self.C_WHITE),
            ("Latest", latest, self.C_WARN),
            ("Channel", label, self.C_ACCENT),
        ]
        for lbl, val, col in fields:
            if y >= ctrl_y - 1:
                break
            self.put(y, mx + 2, f"{lbl:<10}:", curses.color_pair(self.C_MUTED), 11)
            self.put(y, mx + 13, val, curses.color_pair(col) | curses.A_BOLD, inner_w - 11)
            y += 1

        if y + 1 < ctrl_y:
            y += 1
            self.put(y, mx + 2, "Upgrade command:", curses.color_pair(self.C_MUTED), inner_w)
            y += 1
            for line in command_lines:
                if y >= ctrl_y - 1:
                    break
                self.put(y, mx + 2, line, curses.color_pair(self.C_ACCENT), inner_w)
                y += 1

        if release_notes and y + 1 < ctrl_y:
            y += 1
            self.put(y, mx + 2, "Release notes:", curses.color_pair(self.C_MUTED), inner_w)
            y += 1
            for line in url_lines:
                if y >= ctrl_y - 1:
                    break
                self.put(y, mx + 2, line, curses.color_pair(self.C_WHITE), inner_w)
                y += 1

        controls = [
            ("[C]", "Copy command", self.C_ACCENT),
            ("[R]", "Remind me", self.C_WARN),
            ("[Esc]", "Close", self.C_WHITE),
        ]
        if release_notes:
            controls.append(("[Enter]", "Release notes", self.C_ACCENT))
        cx = mx + 2
        for k_txt, d_txt, k_col in controls:
            if cx + len(k_txt) + len(d_txt) + 2 > mx + modal_w - 2:
                break
            self.put(ctrl_y, cx, k_txt, curses.color_pair(k_col) | curses.A_BOLD)
            cx += len(k_txt) + 1
            self.put(ctrl_y, cx, d_txt, curses.color_pair(self.C_MUTED))
            cx += len(d_txt) + 2

    def _maybe_auto_prompt_update(self, max_y: int, max_x: int) -> None:
        """Open the update modal once when a newer release is first detected.

        Marks the version as shown so it stays quiet on later launches, and
        consumes a pending one-shot reminder. Deferred while a test or another
        modal is active, and only shown when the modal fits.
        """
        latest: str | None = None
        with self.state_lock:
            info = self.update_info
            if not should_auto_prompt_update(
                info,
                self.update_prompted,
                testing=self.is_testing,
                modal_open=self.update_modal_open or self.detail_modal_open,
                max_y=max_y,
                max_x=max_x,
            ):
                return
            self.update_prompted = True
            self.update_modal_open = True
            latest = str(info.get("latest")) if info and info.get("latest") else None
            if info is not None:
                info["prompted"] = latest
                info["remind"] = False
        if latest:
            # Consume any pending reminder; the popup has now been shown.
            remember_update_prompt(latest, remind=False)

    def _copy_update_command(self) -> None:
        """Copy the detected channel's upgrade command to the clipboard."""
        command = upgrade_command(detect_install_channel())
        ok = copy_to_clipboard(command)
        with self.state_lock:
            self.status = (
                "Upgrade command copied to clipboard."
                if ok
                else "Clipboard unavailable — copy the command shown above."
            )

    def _open_update_url(self) -> None:
        """Open the release notes page in the default browser."""
        info = self.update_info or {}
        url = str(info.get("url") or f"{RELEASES_URL}/latest")
        ok = open_url(url)
        with self.state_lock:
            self.status = (
                f"Opened release notes: {url}" if ok else "Could not open a browser."
            )

    def _remind_update(self) -> None:
        """Opt into a one-shot reminder for the current release, then close."""
        info = self.update_info or {}
        latest = info.get("latest")
        if latest:
            remember_update_prompt(str(latest), remind=True)
            with self.state_lock:
                if self.update_info is not None:
                    self.update_info["prompted"] = latest
                    self.update_info["remind"] = True
                self.status = "We'll remind you about this release on the next launch."
        self.update_modal_open = False

    def _handle_resize(self) -> None:
        """Drains burst KEY_RESIZE events from tmux pane zoom and forces a clean repaint."""
        self.stdscr.nodelay(True)
        try:
            while True:
                nxt = self.stdscr.getch()
                if nxt == -1:
                    break
                if nxt != curses.KEY_RESIZE:
                    curses.ungetch(nxt)
                    break
        finally:
            self.stdscr.nodelay(False)
            self.stdscr.timeout(80)

        if hasattr(curses, "update_lines_cols"):
            curses.update_lines_cols()
        self.stdscr.clear()

    def _draw_too_small(self, max_y: int, max_x: int, min_w: int, min_h: int) -> None:
        """Render a btop-style centered terminal-too-small warning using active theme colors."""
        if max_y < 7 or max_x < 34:
            compact = f"Terminal too small: {max_x}x{max_y} (min {min_w}x{min_h})"
            self.put(
                max(0, max_y // 2),
                max(0, (max_x - len(compact)) // 2),
                compact,
                curses.color_pair(self.C_WARN) | curses.A_BOLD,
            )
            return

        cy = (max_y - 5) // 2
        title = "Terminal size too small:"
        self.put(cy, max(0, (max_x - len(title)) // 2), title, curses.color_pair(self.C_WARN) | curses.A_BOLD)

        cur_parts = [
            ("Width = ", self.C_WHITE, False),
            (str(max_x), self.C_DOWN if max_x >= min_w else self.C_WARN, True),
            ("  Height = ", self.C_WHITE, False),
            (str(max_y), self.C_DOWN if max_y >= min_h else self.C_WARN, True),
        ]
        cur_w = sum(len(t) for t, _, _ in cur_parts)
        cx = max(0, (max_x - cur_w) // 2)
        for txt, col, bold in cur_parts:
            self.put(cy + 1, cx, txt, curses.color_pair(col) | (curses.A_BOLD if bold else 0))
            cx += len(txt)

        needed = "Needed for current config:"
        self.put(cy + 2, max(0, (max_x - len(needed)) // 2), needed, curses.color_pair(self.C_MUTED))

        req_parts = [
            ("Width = ", self.C_MUTED, False),
            (str(min_w), self.C_ACCENT, True),
            ("  Height = ", self.C_MUTED, False),
            (str(min_h), self.C_ACCENT, True),
        ]
        req_w = sum(len(t) for t, _, _ in req_parts)
        rx = max(0, (max_x - req_w) // 2)
        for txt, col, bold in req_parts:
            self.put(cy + 3, rx, txt, curses.color_pair(col) | (curses.A_BOLD if bold else 0))
            rx += len(txt)

        hint = "Press [q] to quit"
        self.put(cy + 4, max(0, (max_x - len(hint)) // 2), hint, curses.color_pair(self.C_MUTED))

    def draw(self) -> None:
        self.stdscr.erase()
        max_y, max_x = self.stdscr.getmaxyx()

        min_w, min_h = 82, 27
        if max_y < min_h or max_x < min_w:
            self._draw_too_small(max_y, max_x, min_w, min_h)
            self.stdscr.refresh()
            return

        self._maybe_auto_prompt_update(max_y, max_x)

        with self.state_lock:
            status = self.status
            progress = self.progress
            is_testing = self.is_testing
            privacy = self.privacy_mode
            modal_open = self.detail_modal_open
            update_modal_open = self.update_modal_open
            update_info = self.update_info
            size_label, down_bytes, up_bytes = SIZE_PRESETS[self.size_preset_idx]
            phase = self.phase
            ping_v, down_v, up_v = self.ping_val, self.down_val, self.up_val
            isp, asn, location, ip = self.isp, self.asn, self.location, self.ip
            colo_code, colo_display = self.colo_code, self.colo_display
            edge_server, tls_ver = self.edge_server, self.tls_version
            iface_summary, iface_type, vpn_name, lan_ip = (
                self.iface_summary,
                self.iface_type,
                self.vpn_name,
                self.lan_ip,
            )
            rows = list(self.rows)
            selected_idx = min(self.selected_idx, len(rows) - 1) if rows else 0
            trend_mode = self.trend_mode
            live_down = list(self.live_down_samples)
            live_up = list(self.live_up_samples)

        if is_testing:
            self.anim_tick = (self.anim_tick + 1) % 4

        margin = 2
        inner_w = max_x - margin * 2
        active_col_id = self._active_color(phase)
        active_attr = curses.color_pair(active_col_id) | curses.A_BOLD

        # Apply Privacy Mode redactions
        if privacy:
            disp_isp = "░░░░░░░░░░░░ (AS░░░░░)" if asn else "░░░░░░░░░░░░"
            disp_loc = "░░░░░░░░░░░░"
            disp_ip = "░░░.░░░.░░░.░░░"
            disp_lan = "░░░.░░░.░░░.░░░"
            disp_iface = f"{iface_type} (░░░)"
            disp_vpn = "░░░" if vpn_name else ""
            disp_node = "░░░ (░░░░░░░░░░)"
        else:
            disp_isp = f"{isp} ({asn})" if (asn and asn not in str(isp)) else str(isp)
            disp_loc = str(location)
            disp_ip = str(ip)
            disp_lan = str(lan_ip)
            disp_iface = str(iface_summary)
            disp_vpn = str(vpn_name) if vpn_name else ""
            disp_node = str(colo_display)

        # ── 1. Compact 5-Line ANSI Shadow Logo + Signature + Header Trends ──
        dot = LOGO_DOTS[self.anim_tick] if is_testing else "●"
        logo_lines = build_logo_lines(dot)
        for i, line in enumerate(logo_lines):
            self.put(1 + i, margin, line, active_attr)

        # Signature directly beneath the logo on row 6
        heart = g("heart")
        by_x = margin + len("made with ") + len(heart)
        site_x = by_x + len(" by ")
        self.put(6, margin, "made with ", curses.color_pair(self.C_MUTED))
        self.put(6, margin + len("made with "), heart, curses.color_pair(self.C_WARN) | curses.A_BOLD)
        self.put(6, by_x, " by ", curses.color_pair(self.C_MUTED))
        self.put(6, site_x, "picogeeks.com", curses.color_pair(self.C_ACCENT))

        badge = update_badge_text(update_info)
        if badge:
            badge_x = max_x - margin - len(badge)
            if badge_x > margin + 30:
                self.put(6, badge_x, badge, curses.color_pair(self.C_WARN) | curses.A_BOLD)

        info_x = margin + 24
        if is_testing:
            bars = PULSE_BARS[self.anim_tick]
            for i, bar_row in enumerate(bars):
                self.put(2 + i, info_x, bar_row, active_attr)
            meta_x = info_x + 5
        else:
            meta_x = info_x

        show_header_trends = max_x >= 98
        trends_w = min(34, max(26, inner_w // 3)) if show_header_trends else 0
        trends_x = max_x - margin - trends_w
        meta_max_w = (trends_x - meta_x - 2) if show_header_trends else (max_x - margin - meta_x)

        version_txt = f"v{VERSION}"
        theme_badge = f"{g('theme')} {self.theme_name}"
        if privacy:
            privacy_banner = f"{g('lock')} PRIVACY MODE ACTIVE"
            self.put(1, meta_x, privacy_banner, curses.color_pair(self.C_WARN) | curses.A_BOLD, meta_max_w)
            ver_offset = len(privacy_banner) + 2
            rem_meta_w = meta_max_w - ver_offset - 1
            if rem_meta_w >= len(version_txt) + 2:
                self.put(1, meta_x + ver_offset, f"• {version_txt}", curses.color_pair(self.C_MUTED), rem_meta_w)
        else:
            self.put(1, meta_x, version_txt, curses.color_pair(self.C_MUTED), meta_max_w)
            theme_offset = len(version_txt) + 2
            rem_meta_w = meta_max_w - theme_offset - 1
            if rem_meta_w >= len(theme_badge) + 2:
                self.put(1, meta_x + theme_offset, "• ", curses.color_pair(self.C_MUTED), rem_meta_w)
                self.put(1, meta_x + theme_offset + 2, theme_badge, curses.color_pair(self.C_ACCENT), rem_meta_w - 2)
        self.put(2, meta_x, "bandwidth & latency monitor", curses.color_pair(self.C_MUTED), meta_max_w)
        self.put(3, meta_x, f"Interface: {disp_iface}", curses.color_pair(self.C_ACCENT), meta_max_w)
        self.put(4, meta_x, f"VPN      : {disp_vpn}", curses.color_pair(self.C_ACCENT), meta_max_w)
        payload_txt = f"Payload  : {down_bytes // 1_000_000} MB ↓ / {up_bytes // 1_000_000} MB ↑"
        self.put(5, meta_x, payload_txt, curses.color_pair(self.C_MUTED), meta_max_w)

        if show_header_trends:
            self._draw_header_trends(
                1,
                trends_x,
                trends_w,
                rows,
                selected_idx,
                trend_mode=trend_mode,
                is_testing=is_testing,
                live_down=live_down,
                live_up=live_up,
                phase=phase,
                ping_v=ping_v,
                down_v=down_v,
                up_v=up_v,
            )

        # ── 2. Option A: Two-Column Split (CONNECTION PROFILE | EDGE & ROUTE) ─
        split_gap = 1
        left_w = (inner_w - split_gap) // 2
        right_w = inner_w - left_w - split_gap
        left_x = margin
        right_x = margin + left_w + split_gap

        # Left Box: CONNECTION PROFILE (Platinum White)
        self.draw_box(7, left_x, 6, left_w, "CONNECTION PROFILE", curses.color_pair(self.C_WHITE))
        l_inner = left_w - 4
        if l_inner > 12:
            self.put(8, left_x + 2, "ISP      : ", curses.color_pair(self.C_MUTED), l_inner)
            self.put(8, left_x + 13, disp_isp, curses.color_pair(self.C_WHITE) | curses.A_BOLD, l_inner - 11)

            self.put(9, left_x + 2, "Location : ", curses.color_pair(self.C_MUTED), l_inner)
            self.put(9, left_x + 13, disp_loc, curses.color_pair(self.C_WHITE), l_inner - 11)

            iface_lan = f"{disp_iface}  •  LAN: {disp_lan}"
            self.put(10, left_x + 2, "Interface: ", curses.color_pair(self.C_MUTED), l_inner)
            self.put(10, left_x + 13, iface_lan, curses.color_pair(self.C_WHITE), l_inner - 11)

            self.put(11, left_x + 2, "VPN      : ", curses.color_pair(self.C_MUTED), l_inner)
            if disp_vpn:
                self.put(11, left_x + 13, disp_vpn, curses.color_pair(self.C_WHITE) | curses.A_BOLD, l_inner - 11)

        # Right Box: EDGE & ROUTE (Electric Sky Blue)
        self.draw_box(7, right_x, 6, right_w, "EDGE & ROUTE", curses.color_pair(self.C_ACCENT))
        r_inner = right_w - 4
        if r_inner > 12:
            self.put(8, right_x + 2, "Node     : ", curses.color_pair(self.C_MUTED), r_inner)
            self.put(
                8,
                right_x + 13,
                disp_node,
                curses.color_pair(self.C_WARN if privacy else self.C_ACCENT) | curses.A_BOLD,
                r_inner - 11,
            )

            self.put(9, right_x + 2, "Server   : ", curses.color_pair(self.C_MUTED), r_inner)
            self.put(9, right_x + 13, edge_server, curses.color_pair(self.C_WHITE), r_inner - 11)

            proto_line = f"HTTP/1.1  •  {tls_ver}"
            self.put(10, right_x + 2, "Protocol : ", curses.color_pair(self.C_MUTED), r_inner)
            self.put(10, right_x + 13, proto_line, curses.color_pair(self.C_WHITE), r_inner - 11)

            self.put(11, right_x + 2, "Public IP: ", curses.color_pair(self.C_MUTED), r_inner)
            self.put(
                11,
                right_x + 13,
                disp_ip,
                curses.color_pair(self.C_WARN if privacy else self.C_WHITE),
                r_inner - 11,
            )

        # ── 3. Metric Cards ─────────────────────────────────────────────────
        gap = 1
        card_w = (inner_w - gap * 2) // 3
        cards = [
            ("ping", "LATENCY", ping_v, "ms", self.C_WARN),
            ("download", f"DOWNLOAD ({down_bytes // 1_000_000} MB)", down_v, "Mbps", self.C_DOWN),
            ("upload", f"UPLOAD ({up_bytes // 1_000_000} MB)", up_v, "Mbps", self.C_UP),
        ]
        for idx, (card_phase, label, val, unit, color_id) in enumerate(cards):
            cx = margin + idx * (card_w + gap)
            cw = card_w if idx < 2 else (inner_w - cx + margin)
            is_card_active = is_testing and phase == card_phase
            box_title = f"▸ {label}" if is_card_active else label
            border_style = curses.color_pair(color_id) | (curses.A_BOLD if is_card_active else 0)
            self.draw_box(13, cx, 4, cw, box_title, border_style)

            val_str = f"{val} {unit}"
            vx = cx + max(2, (cw - len(val_str)) // 2)
            self.put(14, vx, val, curses.color_pair(color_id) | curses.A_BOLD)
            self.put(14, vx + len(val) + 1, unit, curses.color_pair(self.C_MUTED))

        # ── 4. Thick Double-Height Block Progress Bar & Live Status ─────────
        bar_w = max(10, inner_w - 7)
        bar_str = self._render_thick_bar(bar_w, progress)
        pct_str = f"{int(progress * 100):>3}%"

        if is_testing or progress >= 1.0:
            bar_color = active_col_id
        else:
            bar_color = self.C_MUTED

        thick_rows = 2 if max_y >= 30 else 1
        for r in range(thick_rows):
            self.put(17 + r, margin, bar_str, curses.color_pair(bar_color))

        pct_y = 17 + (1 if thick_rows == 2 else 0)
        self.put(pct_y, margin + bar_w + 2, pct_str, curses.color_pair(bar_color) | curses.A_BOLD)

        status_y = 17 + thick_rows
        dot_char = "◉" if is_testing else "●"
        status_text = f"{dot_char} {status}"
        if is_testing:
            status_text += "  ·  [Esc] cancel"
        self.put(
            status_y,
            margin,
            status_text,
            curses.color_pair(bar_color) | (curses.A_BOLD if is_testing else 0),
            inner_w,
        )

        # ── 5. Full-Width Color-Coded History Browser Box ───────────────────
        hist_y = status_y + 1
        hist_h = max_y - hist_y - 2
        self.draw_box(hist_y, margin, hist_h, inner_w, "TEST HISTORY", curses.color_pair(self.C_ACCENT))
        t_inner = inner_w - 4

        if rows:
            avg_d = sum(r[3] for r in rows) / len(rows)
            avg_u = sum(r[4] for r in rows) / len(rows)
            best_d = max(r[3] for r in rows)
            stats = (
                f"Runs: {len(rows)}  │  Avg ↓ {avg_d:.1f} Mbps  │  "
                f"Avg ↑ {avg_u:.1f} Mbps  │  Peak ↓ {best_d:.1f} Mbps"
            )
        else:
            stats = "No saved runs yet. Press [r] to run your first benchmark."
        self.put(hist_y + 1, margin + 2, stats, curses.color_pair(self.C_MUTED), t_inner)

        # Column widths & colored headers matching metric scheme
        col_y = hist_y + 2
        w_id = 4
        w_dt = 17
        w_ping = 10
        w_down = 12
        w_up = 12
        w_sz = 9
        w_if = 15
        w_vpn = 12
        fixed_used = w_id + w_dt + w_ping + w_down + w_up + w_sz + w_if + w_vpn
        w_isp = max(12, t_inner - fixed_used)

        hdr_segments = [
            (f"{'#':<{w_id}}", self.C_MUTED),
            (f"{'Date & Time':<{w_dt}}", self.C_MUTED),
            (f"{'Ping':<{w_ping}}", self.C_WARN),
            (f"{'Down':<{w_down}}", self.C_DOWN),
            (f"{'Up':<{w_up}}", self.C_UP),
            (f"{'Size ↓/↑':<{w_sz}}", self.C_MUTED),
            (f"{'Interface':<{w_if}}", self.C_ACCENT),
            (f"{'VPN':<{w_vpn}}", self.C_ACCENT),
            (f"{'ISP & Location':<{w_isp}}", self.C_WHITE),
        ]
        hx = margin + 2
        for seg_txt, seg_col in hdr_segments:
            self.put(
                col_y,
                hx,
                seg_txt,
                curses.color_pair(seg_col) | curses.A_BOLD | curses.A_UNDERLINE,
                t_inner - (hx - margin - 2),
            )
            hx += len(seg_txt)

        list_y = hist_y + 3
        visible_rows = max(1, hist_h - 5)
        if selected_idx < self.scroll_offset:
            self.scroll_offset = selected_idx
        elif selected_idx >= self.scroll_offset + visible_rows:
            self.scroll_offset = selected_idx - visible_rows + 1

        for idx in range(self.scroll_offset, min(len(rows), self.scroll_offset + visible_rows)):
            r_id, tested_at, ping, down, up, r_isp, r_loc, _, r_iface, r_vpn, r_d_mb, r_u_mb, _ = rows[idx]
            clean_iface, clean_vpn = self._split_legacy_iface_vpn(r_iface, r_vpn)
            if privacy:
                row_isp_loc = "░░░░░░░░░░ (░░░░░░░░)"
                row_iface = clean_iface.split(" (", 1)[0] if " (" in clean_iface else clean_iface
                row_vpn = "░░░" if clean_vpn else ""
            else:
                row_isp_loc = f"{r_isp} ({r_loc})"
                row_iface = clean_iface
                row_vpn = clean_vpn

            sz_str = f"{r_d_mb:.0f}/{r_u_mb:.0f}M"
            y = list_y + (idx - self.scroll_offset)
            is_sel = idx == selected_idx

            row_segments = [
                (f"{r_id:<{w_id}}", self.C_MUTED, False),
                (f"{tested_at:<{w_dt}}", self.C_WHITE, False),
                (f"{ping:>5.1f} ms  ", self.C_WARN, True),
                (f"{down:>6.2f} Mbps ", self.C_DOWN, True),
                (f"{up:>6.2f} Mbps ", self.C_UP, True),
                (f"{sz_str:<{w_sz}}", self.C_MUTED, False),
                (f"{row_iface:<{w_if}.{w_if - 1}}", self.C_ACCENT, False),
                (f"{row_vpn:<{w_vpn}.{w_vpn - 1}}", self.C_ACCENT, False),
                (f"{row_isp_loc:<{w_isp}}", self.C_WHITE, False),
            ]

            if is_sel:
                self.put(y, margin + 2, " " * t_inner, curses.color_pair(self.C_SELECT) | curses.A_BOLD, t_inner)

            rx = margin + 2
            for seg_txt, seg_col, is_bold in row_segments:
                rem_w = t_inner - (rx - margin - 2)
                if rem_w <= 0:
                    break
                if is_sel:
                    attr = curses.color_pair(self.C_SELECT) | curses.A_BOLD
                else:
                    attr = curses.color_pair(seg_col) | (curses.A_BOLD if is_bold else 0)
                self.put(y, rx, seg_txt, attr, rem_w)
                rx += len(seg_txt)

        if rows and hist_h >= 6:
            sel = rows[selected_idx]
            sel_iface, sel_vpn = self._split_legacy_iface_vpn(sel[8], sel[9])
            edge_short = "░░░" if privacy else format_edge_node(sel[12], privacy=False)
            if privacy:
                vpn_part = "  •  VPN: ░░░" if sel_vpn else ""
                detail = (
                    f"Selected #{sel[0]}: ░░░░░░░░░░░░  •  Edge: {edge_short}  •  "
                    f"Interface: {sel_iface.split(' (', 1)[0]}{vpn_part}"
                )
            else:
                vpn_part = f"  •  VPN: {sel_vpn}" if sel_vpn else ""
                detail = (
                    f"Selected #{sel[0]}: {sel[5]}  •  Edge: {edge_short}  •  "
                    f"Interface: {sel_iface}{vpn_part}"
                )
            self.put(hist_y + hist_h - 2, margin + 2, detail, curses.color_pair(self.C_ACCENT), t_inner)

        # ── 6. Bottom Keybinding Bar ────────────────────────────────────────
        if inner_w < 120:
            privacy_label = "Priv:ON" if privacy else "Privacy"
            keys = [
                ("[R]", "Run", self.C_ACCENT),
                ("[S]", f"Size:{size_label.replace(' ', '')}", self.C_DOWN),
                ("[Enter]", "Info", self.C_ACCENT),
                ("[P]", privacy_label, self.C_WARN if privacy else self.C_ACCENT),
                ("[D]", "Del", self.C_ACCENT),
            ]
        else:
            privacy_label = "Privacy: ON" if privacy else "Privacy"
            keys = [
                ("[R]", "Run", self.C_ACCENT),
                ("[S]", f"Size: {size_label}", self.C_DOWN),
                ("[Enter]", "Details", self.C_ACCENT),
                ("[↑/↓]", "Browse", self.C_ACCENT),
                ("[P]", privacy_label, self.C_WARN if privacy else self.C_ACCENT),
                ("[D]", "Delete", self.C_ACCENT),
            ]
        if show_header_trends:
            keys.append(("[T]", "Ping" if trend_mode == "ping" else "Trend", self.C_WARN if trend_mode == "ping" else self.C_ACCENT))
        if inner_w >= 94:
            keys.append(("[C]", "Theme", self.C_ACCENT))
        keys.append(("[Q]", "Quit", self.C_ACCENT))
        kx = margin
        for key_cap, desc, k_col in keys:
            self.put(max_y - 1, kx, key_cap, curses.color_pair(k_col) | curses.A_BOLD)
            kx += len(key_cap) + 1
            desc_attr = (
                (curses.color_pair(self.C_WARN) | curses.A_BOLD)
                if (key_cap == "[P]" and privacy)
                else curses.color_pair(self.C_MUTED)
            )
            self.put(max_y - 1, kx, desc, desc_attr)
            kx += len(desc) + 2

        # ── 7. Overlay Modals (if active) ───────────────────────────────────
        if modal_open and rows:
            self._draw_detail_modal(max_y, max_x, rows, privacy)
        if update_modal_open:
            self._draw_update_modal(max_y, max_x)

        self.stdscr.refresh()

    def loop(self) -> None:
        while True:
            self.draw()
            key = self.stdscr.getch()
            if key == -1:
                continue

            if key == curses.KEY_RESIZE:
                self._handle_resize()
                continue

            # Modal-specific controls when the update popup is open
            if self.update_modal_open:
                if key in (27, ord("q"), ord("Q")):
                    self.update_modal_open = False
                elif key in (ord("c"), ord("C")):
                    self._copy_update_command()
                elif key in (ord("r"), ord("R")):
                    self._remind_update()
                elif key in (10, 13, curses.KEY_ENTER):
                    if release_notes_enabled():
                        self._open_update_url()
                    else:
                        self.update_modal_open = False
                continue

            # Modal-specific controls when details popup is open
            if self.detail_modal_open:
                if key in (27, 10, 13, curses.KEY_ENTER, ord("q"), ord("Q"), ord("c"), ord("C")):
                    self.detail_modal_open = False
                elif key in (curses.KEY_LEFT, curses.KEY_UP) and self.rows:
                    self.selected_idx = (self.selected_idx - 1) % len(self.rows)
                elif key in (curses.KEY_RIGHT, curses.KEY_DOWN) and self.rows:
                    self.selected_idx = (self.selected_idx + 1) % len(self.rows)
                elif key in (ord("p"), ord("P")):
                    with self.state_lock:
                        self.privacy_mode = not self.privacy_mode
                continue

            if key == 27:
                with self.state_lock:
                    if self.is_testing:
                        self.cancel()
                        self.status = "Cancelling test..."
                continue

            if key in (ord("q"), ord("Q")):
                break
            elif key in (ord("p"), ord("P")):
                with self.state_lock:
                    self.privacy_mode = not self.privacy_mode
                    state_txt = "enabled (PII masked)" if self.privacy_mode else "disabled"
                    if not self.is_testing:
                        self.status = f"Privacy Mode {state_txt}"
            elif key in (ord("s"), ord("S")):
                with self.state_lock:
                    if not self.is_testing:
                        self.size_preset_idx = (self.size_preset_idx + 1) % len(SIZE_PRESETS)
                        lbl, d_b, u_b = SIZE_PRESETS[self.size_preset_idx]
                        self.status = f"Test payload set to {lbl} ({d_b // 1_000_000} MB ↓ / {u_b // 1_000_000} MB ↑)"
            elif key in (ord("t"), ord("T")):
                with self.state_lock:
                    self.trend_mode = "ping" if self.trend_mode == "speed" else "speed"
                    if not self.is_testing:
                        mode_lbl = "Latency & Jitter" if self.trend_mode == "ping" else "Download & Upload"
                        self.status = f"Trends view: {mode_lbl}"
            elif key in (ord("c"), ord("C")):
                idx = THEME_ORDER.index(self.theme_name) if self.theme_name in THEME_ORDER else 0
                self.theme_name = THEME_ORDER[(idx + 1) % len(THEME_ORDER)]
                set_theme(self.theme_name)
                self._setup_colors()
                with self.state_lock:
                    if not self.is_testing:
                        self.status = f"Theme: {self.theme_name}"
            elif key in (ord("u"), ord("U")):
                with self.state_lock:
                    info = self.update_info
                if info and info.get("update_available"):
                    self.update_modal_open = True
                elif info and info.get("latest"):
                    with self.state_lock:
                        self.status = f"blip v{VERSION} is up to date (latest {info['latest']})"
                else:
                    with self.state_lock:
                        self.status = f"Could not check for updates — {RELEASES_URL}/latest"
            elif key in (10, 13, curses.KEY_ENTER) and self.rows:
                self.detail_modal_open = True
            elif key in (ord("r"), ord("R")):
                with self.state_lock:
                    if not self.is_testing:
                        self.is_testing = True
                        threading.Thread(target=self.run_speed_test_worker, daemon=True).start()
            elif key == curses.KEY_UP and self.rows:
                self.selected_idx = max(0, self.selected_idx - 1)
            elif key == curses.KEY_DOWN and self.rows:
                self.selected_idx = min(len(self.rows) - 1, self.selected_idx + 1)
            elif key in (ord("d"), ord("D")) and self.rows:
                with self.state_lock:
                    row_id = self.rows[self.selected_idx][0]
                    self.store.delete(row_id)
                    self.reload_history()
                    self.status = f"Deleted run #{row_id} from history."


class CliPrinter:
    """ANSI 256-color stdout logger matching blip's semantic palette."""

    CODES = {
        "accent": "\033[38;5;39m",
        "down": "\033[38;5;42m",
        "up": "\033[38;5;141m",
        "warn": "\033[38;5;214m",
        "muted": "\033[38;5;244m",
        "white": "\033[38;5;255m",
        "bold": "\033[1m",
        "reset": "\033[0m",
    }

    def __init__(self, use_color: bool, is_tty: bool) -> None:
        self.use_color = use_color
        self.is_tty = is_tty
        self._has_inline = False

    def style(self, text: str, *tokens: str) -> str:
        text = to_ascii(text)
        if not self.use_color or not tokens:
            return text
        palette = THEMES.get(ACTIVE_THEME, THEMES["default"])
        parts: list[str] = []
        for token in tokens:
            if token in palette:
                parts.append(f"\033[38;5;{palette[token]}m")
            elif token in self.CODES:
                parts.append(self.CODES[token])
        return f"{''.join(parts)}{text}{self.CODES['reset']}"

    def ts(self) -> str:
        return self.style(f"[{datetime.now().strftime('%H:%M:%S')}]", "muted")

    def clear_inline(self) -> None:
        if self._has_inline and self.is_tty:
            sys.stdout.write("\r\033[2K")
            sys.stdout.flush()
            self._has_inline = False

    def log(self, message: str) -> None:
        self.clear_inline()
        print(f"{self.ts()} {message}", flush=True)

    def inline(self, message: str) -> None:
        if not self.is_tty:
            return
        sys.stdout.write(f"\r\033[2K{message}")
        sys.stdout.flush()
        self._has_inline = True


def _format_profile_fields(runner: SpeedTestRunner, privacy: bool) -> dict[str, str]:
    """Formats connection & edge fields with consistent Privacy Mode redaction."""
    with runner.state_lock:
        isp, asn, location, ip = runner.isp, runner.asn, runner.location, runner.ip
        colo_display, edge_server, tls_ver = runner.colo_display, runner.edge_server, runner.tls_version
        iface_summary, iface_type, vpn_name, lan_ip = (
            runner.iface_summary,
            runner.iface_type,
            runner.vpn_name,
            runner.lan_ip,
        )

    if privacy:
        return {
            "isp": "░░░░░░░░░░░░ (AS░░░░░)" if asn else "░░░░░░░░░░░░",
            "location": "░░░░░░░░░░░░",
            "ip": "░░░.░░░.░░░.░░░",
            "lan_ip": "░░░.░░░.░░░.░░░",
            "iface": f"{iface_type} (░░░)",
            "vpn": "░░░" if vpn_name else "",
            "edge": "░░░ (░░░░░░░░░░)",
            "server": edge_server,
            "protocol": f"HTTP/1.1  •  {tls_ver}",
        }
    return {
        "isp": f"{isp} ({asn})" if (asn and asn not in str(isp)) else str(isp),
        "location": str(location),
        "ip": str(ip),
        "lan_ip": str(lan_ip),
        "iface": str(iface_summary),
        "vpn": str(vpn_name) if vpn_name else "",
        "edge": str(colo_display),
        "server": edge_server,
        "protocol": f"HTTP/1.1  •  {tls_ver}",
    }


def run_cli_test(
    size_preset_idx: int,
    privacy: bool,
    save_history: bool,
    db_path: Path,
    as_json: bool,
    no_color: bool,
    check_updates: bool = True,
) -> int:
    """Runs a non-TUI speed test and prints detailed, themed logs (or JSON) to stdout."""
    is_tty = sys.stdout.isatty()
    use_color = is_tty and not no_color and not os.environ.get("NO_COLOR") and not as_json
    out = CliPrinter(use_color=use_color, is_tty=is_tty)

    size_label, down_bytes, up_bytes = SIZE_PRESETS[size_preset_idx]
    runner = SpeedTestRunner()

    if not as_json:
        for line in build_logo_lines("●"):
            print(out.style(line, "white", "bold"), flush=True)
        dot = out.style("●", "accent", "bold")
        title = out.style(f"blip v{VERSION}", "white", "bold")
        sub = out.style("terminal bandwidth & latency monitor", "muted")
        print(to_ascii(f"{dot} {title} — {sub}"), flush=True)
        if privacy:
            print(out.style("🔒 PRIVACY MODE ACTIVE (PII redacted)", "warn", "bold"), flush=True)
        print(
            out.style(
                f"   Payload: {size_label} ({down_bytes // 1_000_000} MB ↓ / {up_bytes // 1_000_000} MB ↑)",
                "muted",
            ),
            flush=True,
        )
        out.log(out.style("Detecting local interface & network metadata...", "white"))

    runner._fetch_network_meta()
    meta = _format_profile_fields(runner, privacy)

    if not as_json:
        out.log(out.style("Connection Profile & Edge Route:", "accent", "bold"))
        profile_rows = [
            ("ISP", meta["isp"], "white"),
            ("Location", meta["location"], "white"),
            ("Interface", f"{meta['iface']}  •  LAN: {meta['lan_ip']}", "accent"),
        ]
        if meta["vpn"]:
            profile_rows.append(("VPN", meta["vpn"], "accent"))
        profile_rows.extend(
            [
                ("Edge Node", meta["edge"], "warn" if privacy else "accent"),
                ("Server", meta["server"], "white"),
                ("Protocol", meta["protocol"], "white"),
                ("Public IP", meta["ip"], "warn" if privacy else "white"),
            ]
        )
        for lbl, val, col in profile_rows:
            print(f"           {out.style(f'{lbl:<10}:', 'muted')} {out.style(val, col)}", flush=True)

    result: dict[str, object] = {}
    error_holder: list[Exception] = []
    done_event = threading.Event()

    def _worker() -> None:
        try:
            try:
                res = runner._run_cloudflare_test(down_bytes, up_bytes)
            except PermissionError:
                res = runner._run_fallback_test(down_bytes, up_bytes)
            ping_ms, down_mbps, up_mbps, actual_down_mb, actual_up_mb = res
            result["ping_ms"] = ping_ms
            result["down_mbps"] = down_mbps
            result["up_mbps"] = up_mbps
            result["down_mb"] = actual_down_mb
            result["up_mb"] = actual_up_mb
        except Exception as exc:
            error_holder.append(exc)
        finally:
            done_event.set()

    runner.cancel_event.clear()
    threading.Thread(target=_worker, daemon=True).start()

    previous_sigint = None
    try:
        previous_sigint = signal.getsignal(signal.SIGINT)
        signal.signal(signal.SIGINT, lambda *_: runner.cancel())
    except (ValueError, OSError):
        previous_sigint = None

    last_phase = ""
    phase_colors = {"ping": "warn", "download": "down", "upload": "up"}
    try:
        while not done_event.wait(0.08):
            if runner.cancel_event.is_set():
                break
            with runner.state_lock:
                phase = runner.phase
                status = runner.status
                progress = runner.progress
                ping_v, down_v, up_v = runner.ping_val, runner.down_val, runner.up_val

            if not as_json:
                if phase != last_phase and phase in phase_colors:
                    if last_phase == "ping" and ping_v not in ("--", "..."):
                        out.log(f"{out.style('Latency  :', 'muted')} {out.style(f'{ping_v} ms', 'warn', 'bold')}")
                    elif last_phase == "download" and down_v not in ("--", "..."):
                        out.log(f"{out.style('Download :', 'muted')} {out.style(f'{down_v} Mbps', 'down', 'bold')}")
                    out.log(out.style(f"▸ {status}", phase_colors[phase], "bold"))
                    last_phase = phase

                if is_tty and phase in phase_colors:
                    col = phase_colors[phase]
                    bar = render_thick_bar(24, progress)
                    pct = f"{int(progress * 100):>3}%"
                    live_metric = ""
                    if phase == "download" and down_v not in ("--", "..."):
                        live_metric = f"  {down_v} Mbps"
                    elif phase == "upload" and up_v not in ("--", "..."):
                        live_metric = f"  {up_v} Mbps"
                    out.inline(
                        f"           {out.style(bar, col)} {out.style(pct, col, 'bold')}{out.style(live_metric, col)}"
                    )
    finally:
        if previous_sigint is not None:
            try:
                signal.signal(signal.SIGINT, previous_sigint)
            except (ValueError, OSError):
                pass
        out.clear_inline()

    if runner.cancel_event.is_set():
        if as_json:
            print(json.dumps({"ok": False, "error": "cancelled"}, indent=2))
        else:
            print(f"{out.ts()} {out.style('Test cancelled — nothing saved', 'warn', 'bold')}", file=sys.stderr)
        return 130

    if error_holder:
        err_msg = str(error_holder[0])
        if as_json:
            print(json.dumps({"ok": False, "error": err_msg}, indent=2))
        else:
            print(f"{out.ts()} {out.style(f'✖ Test failed: {err_msg}', 'warn', 'bold')}", file=sys.stderr)
        return 1

    ping_ms = float(result["ping_ms"])
    down_mbps = float(result["down_mbps"])
    up_mbps = float(result["up_mbps"])
    actual_down_mb = float(result["down_mb"])
    actual_up_mb = float(result["up_mb"])

    if not as_json:
        if last_phase == "ping":
            out.log(f"{out.style('Latency  :', 'muted')} {out.style(f'{ping_ms:.1f} ms', 'warn', 'bold')}")
        elif last_phase == "download":
            out.log(f"{out.style('Download :', 'muted')} {out.style(f'{down_mbps:.2f} Mbps', 'down', 'bold')}")
        elif last_phase == "upload":
            out.log(f"{out.style('Upload   :', 'muted')} {out.style(f'{up_mbps:.2f} Mbps', 'up', 'bold')}")

    if save_history:
        with runner.state_lock:
            raw_isp = runner.isp
            raw_loc = runner.location
            raw_ip = runner.ip
            raw_iface = runner.iface_summary
            raw_vpn = runner.vpn_name
            raw_edge = runner.colo_display
        store = HistoryStore(db_path)
        store.save(
            ping_ms,
            down_mbps,
            up_mbps,
            raw_isp,
            raw_loc,
            raw_ip,
            raw_iface,
            raw_vpn,
            actual_down_mb,
            actual_up_mb,
            raw_edge,
        )

    final_meta = _format_profile_fields(runner, privacy)

    if as_json:
        payload = {
            "ok": True,
            "version": VERSION,
            "tested_at": datetime.now().strftime("%Y-%m-%d %H:%M"),
            "privacy_mode": privacy,
            "saved": save_history,
            "db_path": str(db_path) if save_history else None,
            "ping_ms": round(ping_ms, 1),
            "download_mbps": round(down_mbps, 2),
            "upload_mbps": round(up_mbps, 2),
            "down_mb": round(actual_down_mb, 1),
            "up_mb": round(actual_up_mb, 1),
            "profile": final_meta,
        }
        print(json.dumps(payload, indent=2))
        return 0

    box_w = 58
    title_txt = " BLIP SUMMARY "
    top_border = "╭─" + title_txt + "─" * (box_w - 3 - len(title_txt)) + "╮"
    bot_border = "╰" + "─" * (box_w - 2) + "╯"
    print(out.style(top_border, "accent"))

    summary_lines = [
        ("Latency", f"{ping_ms:.1f} ms", "warn"),
        ("Download", f"{down_mbps:.2f} Mbps ({actual_down_mb:.0f} MB)", "down"),
        ("Upload", f"{up_mbps:.2f} Mbps ({actual_up_mb:.0f} MB)", "up"),
        ("Edge", f"{final_meta['edge']} • {final_meta['server']}", "accent"),
    ]
    for lbl, val, col in summary_lines:
        prefix = f" {lbl:<9}: "
        max_val_w = (box_w - 2) - len(prefix)
        disp_val = val if len(val) <= max_val_w else val[: max(0, max_val_w - 3)] + "..."
        pad = " " * max(0, max_val_w - len(disp_val))
        styled_line = (
            out.style("│", "accent")
            + out.style(prefix, "muted")
            + out.style(disp_val, col, "bold")
            + pad
            + out.style("│", "accent")
        )
        print(styled_line)

    print(out.style(bot_border, "accent"))

    if save_history:
        out.log(out.style(f"● Saved result to {db_path}", "down"))
    else:
        out.log(out.style("● Skipped saving (--no-save)", "muted"))

    sig = (
        out.style("made with ", "muted")
        + out.style("♥", "warn", "bold")
        + out.style(" by ", "muted")
        + out.style("picogeeks.com", "accent")
    )
    print(sig)

    if check_updates:
        _print_update_hint()

    return 0


def _print_update_hint() -> None:
    """Print a cached-only update notice to stderr; never touches the network."""
    if not auto_update_check_enabled():
        return
    info = check_for_update(network=False)
    if info.get("update_available") and info.get("latest"):
        channel = detect_install_channel()
        print(
            to_ascii(
                f"↑ {info['latest']} is available (installed v{VERSION}) — upgrade: {upgrade_command(channel)}"
            ),
            file=sys.stderr,
        )


def run_cli_check_update(as_json: bool, no_color: bool, copy: bool = False) -> int:
    """Prints update status for --check-update and returns an exit code.

    With copy=True the channel's upgrade command is also placed on the system
    clipboard; machine-readable JSON stays valid either way.
    """
    info = check_for_update(force=True)
    channel = detect_install_channel()
    command = upgrade_command(channel)
    latest = info.get("latest")
    copied = copy_to_clipboard(command) if (copy and latest) else False

    if as_json:
        payload = {
            "installed": info["installed"],
            "latest": latest,
            "update_available": bool(info.get("update_available")),
            "url": info.get("url"),
            "channel": channel,
            "upgrade_command": command,
            "stale": bool(info.get("stale")),
            "error": info.get("error"),
        }
        if copy:
            payload["copied"] = copied
        print(json.dumps(payload, indent=2))
        return 0 if latest else 1

    is_tty = sys.stdout.isatty()
    use_color = is_tty and not no_color and not os.environ.get("NO_COLOR")
    out = CliPrinter(use_color=use_color, is_tty=is_tty)
    if not latest:
        print(out.style("Could not check for updates.", "warn", "bold"))
        print(out.style(f"  See {RELEASES_URL}/latest", "muted"))
        return 1

    if info.get("update_available"):
        print(out.style(f"Update available: v{VERSION} → {latest}", "warn", "bold"))
        print(out.style(f"  Release : {info.get('url')}", "accent"))
        print(out.style(f"  Channel : {CHANNEL_LABELS.get(channel, channel)}", "muted"))
        print(out.style(f"  Upgrade : {command}", "white", "bold"))
    else:
        print(out.style(f"blip v{VERSION} is up to date (latest {latest})", "down", "bold"))
    if copy:
        if copied:
            print(out.style("  Copied upgrade command to clipboard.", "down"))
        else:
            print(out.style("  Clipboard unavailable; copy the command above.", "warn"))
    if info.get("stale"):
        print(out.style("  (cached result; github.com was unreachable)", "muted"))
    return 0


def _doctor_python() -> tuple[str, str]:
    version = platform.python_version()
    if sys.version_info < (3, 10):
        return "fail", f"{version} (requires Python 3.10+)"
    return "ok", version


def _doctor_platform() -> tuple[str, str]:
    kind = "frozen binary" if getattr(sys, "frozen", False) else "source / pip"
    return "ok", f"{platform.system()} {platform.machine()} ({kind})"


def _doctor_terminal() -> tuple[str, str]:
    term = os.environ.get("TERM", "")
    tty = sys.stdout.isatty()
    detail = f"TERM={term or 'unset'}, stdout={'tty' if tty else 'not a tty'}"
    if not tty:
        return "warn", detail + " (the TUI needs a TTY)"
    try:
        curses.setupterm()
    except curses.error as exc:
        return "warn", detail + f", terminfo error: {exc}"
    return "ok", detail


def _doctor_unicode() -> tuple[str, str]:
    encoding = getattr(sys.stdout, "encoding", None) or "unknown"
    if USE_UNICODE and encoding.lower() not in ("utf-8", "utf8"):
        return "warn", f"Unicode enabled but stdout encoding is {encoding}"
    return "ok", f"{'Unicode' if USE_UNICODE else 'ASCII'} (stdout encoding {encoding})"


def _doctor_tls() -> tuple[str, str]:
    try:
        count = len(_create_ssl_context().get_ca_certs())
    except Exception as exc:
        return "fail", f"could not build TLS context: {exc}"
    if count == 0:
        return "fail", "no CA certificates loaded"
    return "ok", f"{count} CA certificates"


def _doctor_dns(host: str, timeout: float = 5.0) -> tuple[str, str]:
    result: list[tuple[bool, str]] = []

    def probe() -> None:
        try:
            infos = socket.getaddrinfo(host, 443, type=socket.SOCK_STREAM)
            result.append((bool(infos), "resolved" if infos else "no addresses"))
        except OSError as exc:
            result.append((False, str(exc)))

    thread = threading.Thread(target=probe, daemon=True)
    thread.start()
    thread.join(timeout)
    if not result:
        return "fail", f"{host}: timed out after {timeout:.0f}s"
    ok, detail = result[0]
    return ("ok" if ok else "fail"), f"{host}: {detail}"


def _doctor_endpoint(timeout: float = 5.0) -> tuple[str, str]:
    conn = None
    try:
        conn = http.client.HTTPSConnection(
            "speed.cloudflare.com", timeout=timeout, context=_create_ssl_context()
        )
        started = time.perf_counter()
        conn.request("GET", "/__down?bytes=0", headers=BROWSER_HEADERS)
        resp = conn.getresponse()
        resp.read()
        elapsed = (time.perf_counter() - started) * 1000
        if resp.status == 200:
            return "ok", f"speed.cloudflare.com: HTTP 200 in {elapsed:.0f} ms"
        if resp.status == 403:
            return "warn", "speed.cloudflare.com: HTTP 403 (WAF; fallback will be used)"
        return "fail", f"speed.cloudflare.com: HTTP {resp.status}"
    except (OSError, http.client.HTTPException, ValueError) as exc:
        return "fail", f"speed.cloudflare.com: {exc}"
    finally:
        if conn is not None:
            conn.close()


def _doctor_database(db_path: Path) -> tuple[str, str]:
    if not db_path.exists():
        parent = db_path.parent
        try:
            parent.mkdir(parents=True, exist_ok=True)
            probe = parent / ".blip-write-test"
            probe.write_text("ok", encoding="utf-8")
            probe.unlink()
        except OSError as exc:
            return "fail", f"cannot write {parent}: {exc}"
        return "ok", f"{db_path} not created yet (will be created on first save)"
    try:
        conn = sqlite3.connect(db_path)
        try:
            integrity = conn.execute("PRAGMA integrity_check").fetchone()[0]
            count = conn.execute("SELECT COUNT(*) FROM results").fetchone()[0]
        finally:
            conn.close()
    except (sqlite3.Error, OSError) as exc:
        return "fail", f"{db_path}: {exc}"
    if integrity != "ok":
        return "fail", f"{db_path}: integrity check returned {integrity!r}"
    return "ok", f"{db_path} ({count} run{'s' if count != 1 else ''}, integrity ok)"


def _doctor_config(config: dict, issues: list[str]) -> tuple[str, str]:
    path = config_path()
    if issues:
        return "warn", f"{path}: " + "; ".join(issues)
    if not path.exists():
        return "ok", f"{path} not found (using defaults)"
    return "ok", f"{path} ({len(config)} override{'s' if len(config) != 1 else ''})"


def _doctor_update_cache(path: Path = UPDATE_CACHE_PATH) -> tuple[str, str]:
    cached = _read_update_cache(path)
    if not cached:
        return "ok", "not checked yet"
    age_hours = max(0, int(time.time()) - int(cached["checked_at"])) // 3600
    return "ok", f"latest {cached['latest']} (checked {age_hours}h ago)"


def run_doctor(
    as_json: bool,
    no_color: bool,
    db_path: Path,
    config: dict,
    config_issues: list[str],
    offline: bool = False,
) -> int:
    """Print environment and connectivity diagnostics. Never fetches PII."""
    checks: list[tuple[str, str, str]] = []
    checks.append(("Python",) + _doctor_python())
    checks.append(("Platform",) + _doctor_platform())
    checks.append(("Channel",) + ("ok", detect_install_channel()))
    checks.append(("Terminal",) + _doctor_terminal())
    checks.append(("Unicode",) + _doctor_unicode())
    checks.append(("TLS roots",) + _doctor_tls())
    if offline:
        checks.append(("DNS", "skip", "offline"))
        checks.append(("Endpoint", "skip", "offline"))
    else:
        checks.append(("DNS",) + _doctor_dns("speed.cloudflare.com"))
        checks.append(("Endpoint",) + _doctor_endpoint())
    checks.append(("SQLite",) + _doctor_database(db_path))
    checks.append(("Config",) + _doctor_config(config, config_issues))
    checks.append(("Update cache",) + _doctor_update_cache())

    passed = all(status != "fail" for _, status, _ in checks)
    if as_json:
        print(
            json.dumps(
                {
                    "ok": passed,
                    "checks": [
                        {"name": name, "status": status, "detail": detail}
                        for name, status, detail in checks
                    ],
                    "config_issues": config_issues,
                },
                indent=2,
            )
        )
        return 0 if passed else 1

    is_tty = sys.stdout.isatty()
    out = CliPrinter(use_color=is_tty and not no_color and not os.environ.get("NO_COLOR"), is_tty=is_tty)
    labels = {"ok": "[ ok ]", "warn": "[warn]", "fail": "[fail]", "skip": "[skip]"}
    colors = {"ok": "down", "warn": "warn", "fail": "warn", "skip": "muted"}
    print(out.style(f"blip v{VERSION} doctor", "white", "bold"))
    for name, status, detail in checks:
        label = out.style(labels[status], colors[status], "bold" if status != "skip" else "")
        print(f"  {label} {out.style(f'{name:<12}', 'white')} {out.style(detail, 'muted')}")
    print()
    if passed:
        print(out.style("All checks passed.", "down", "bold"))
    else:
        print(out.style("Some checks failed — see [fail] above.", "warn", "bold"))
    return 0 if passed else 1


def run_cli_history(
    limit: int,
    privacy: bool,
    db_path: Path,
    as_json: bool,
    no_color: bool,
) -> int:
    """Prints saved speed test history from SQLite to stdout (or JSON)."""
    is_tty = sys.stdout.isatty()
    use_color = is_tty and not no_color and not os.environ.get("NO_COLOR") and not as_json
    out = CliPrinter(use_color=use_color, is_tty=is_tty)

    all_rows = HistoryStore(db_path).fetch_all()
    shown_rows = all_rows[:limit] if limit > 0 else all_rows

    avg_d = sum(r[3] for r in all_rows) / len(all_rows) if all_rows else 0.0
    avg_u = sum(r[4] for r in all_rows) / len(all_rows) if all_rows else 0.0
    peak_d = max((r[3] for r in all_rows), default=0.0)

    def _format_row(row: tuple) -> dict[str, object]:
        r_id, tested_at, ping_ms, down_mbps, up_mbps, r_isp, r_loc, r_ip, r_iface, r_vpn, r_dmb, r_umb, r_edge = row
        clean_iface, clean_vpn = split_legacy_iface_vpn(r_iface, r_vpn)
        if privacy:
            disp_isp = "░░░░░░░░░░░░"
            disp_loc = "░░░░░░░░░░░░"
            disp_ip = "░░░.░░░.░░░.░░░"
            disp_iface = (clean_iface.split(" (", 1)[0] + " (░░░)") if " (" in clean_iface else clean_iface
            disp_vpn = "░░░" if clean_vpn else ""
            disp_edge = "░░░ (░░░░░░░░░░)"
        else:
            disp_isp = str(r_isp or "Unknown")
            disp_loc = str(r_loc or "Unknown")
            disp_ip = str(r_ip or "")
            disp_iface = clean_iface
            disp_vpn = clean_vpn
            disp_edge = format_edge_node(r_edge, privacy=False)
        return {
            "id": r_id,
            "tested_at": tested_at,
            "ping_ms": round(ping_ms, 1),
            "download_mbps": round(down_mbps, 2),
            "upload_mbps": round(up_mbps, 2),
            "down_mb": round(r_dmb, 1),
            "up_mb": round(r_umb, 1),
            "iface": disp_iface,
            "vpn": disp_vpn,
            "edge": disp_edge,
            "isp": disp_isp,
            "location": disp_loc,
            "ip": disp_ip,
        }

    formatted = [_format_row(r) for r in shown_rows]

    if as_json:
        payload = {
            "ok": True,
            "version": VERSION,
            "db_path": str(db_path),
            "privacy_mode": privacy,
            "total_runs": len(all_rows),
            "shown_runs": len(formatted),
            "stats": {
                "avg_download_mbps": round(avg_d, 2),
                "avg_upload_mbps": round(avg_u, 2),
                "peak_download_mbps": round(peak_d, 2),
            },
            "runs": formatted,
        }
        print(json.dumps(payload, indent=2))
        return 0

    for line in build_logo_lines("●"):
        print(out.style(line, "white", "bold"), flush=True)
    dot = out.style("●", "accent", "bold")
    title = out.style(f"blip v{VERSION}", "white", "bold")
    sub = out.style("test history", "muted")
    print(to_ascii(f"{dot} {title} — {sub}"), flush=True)
    if privacy:
        print(out.style("🔒 PRIVACY MODE ACTIVE (PII redacted)", "warn", "bold"), flush=True)

    if not all_rows:
        print(out.style(f"No test history found in {db_path}.", "muted"), flush=True)
        return 0

    stats_line = (
        out.style(f"Runs: {len(all_rows)}", "white", "bold")
        + out.style("  •  ", "muted")
        + out.style(f"Showing: {len(formatted)}", "muted")
        + out.style("  •  ", "muted")
        + out.style(f"Avg ↓: {avg_d:.2f} Mbps", "down", "bold")
        + out.style("  •  ", "muted")
        + out.style(f"Avg ↑: {avg_u:.2f} Mbps", "up", "bold")
        + out.style("  •  ", "muted")
        + out.style(f"Peak ↓: {peak_d:.2f} Mbps", "down")
    )
    print(stats_line, flush=True)
    print(out.style("─" * 102, "muted"), flush=True)

    header = (
        f"{'#':>4}  {'Date & Time':<16}  {'Ping':>8}  {'Down':>11}  {'Up':>11}  "
        f"{'Size':>7}  {'Interface':<14}  {'VPN':<8}  {'ISP & Location'}"
    )
    print(out.style(header, "muted", "bold"), flush=True)
    print(out.style("─" * 102, "muted"), flush=True)

    for item in formatted:
        size_str = f"{item['down_mb']:.0f}/{item['up_mb']:.0f}M"
        iface_str = str(item["iface"])[:14]
        vpn_str = str(item["vpn"])[:8]
        isp_loc = f"{item['isp']} ({item['location']})"
        if len(isp_loc) > 30:
            isp_loc = isp_loc[:27] + "..."

        row_line = (
            out.style(f"{item['id']:>4}", "muted")
            + "  "
            + out.style(f"{item['tested_at']:<16}", "white")
            + "  "
            + out.style(f"{item['ping_ms']:>5.1f} ms", "warn")
            + "  "
            + out.style(f"{item['download_mbps']:>6.2f} Mbps", "down", "bold")
            + "  "
            + out.style(f"{item['upload_mbps']:>6.2f} Mbps", "up", "bold")
            + "  "
            + out.style(f"{size_str:>7}", "muted")
            + "  "
            + out.style(f"{iface_str:<14}", "accent")
            + "  "
            + out.style(f"{vpn_str:<8}", "accent")
            + "  "
            + out.style(isp_loc, "white")
        )
        print(row_line, flush=True)

    print(out.style("─" * 102, "muted"), flush=True)
    sig = (
        out.style("made with ", "muted")
        + out.style("♥", "warn", "bold")
        + out.style(" by ", "muted")
        + out.style("picogeeks.com", "accent")
    )
    print(sig, flush=True)
    return 0


def build_arg_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(
        prog="blip",
        description="blip — zero-dependency terminal bandwidth & latency monitor",
        formatter_class=argparse.RawDescriptionHelpFormatter,
        epilog=(
            "examples:\n"
            "  blip                        Launch interactive TUI\n"
            "  blip --run                  Run a speed test in headless CLI mode\n"
            "  blip --run --size 50        Run 50 MB download / 20 MB upload test\n"
            "  blip --run --privacy        Run CLI test with PII redacted\n"
            "  blip --run --json --no-save Output JSON without writing to history.db\n"
            "  blip --history              Show recent 20 runs from history.db\n"
            "  blip --history 0 --json     Dump all saved runs as JSON\n"
            "  blip --check-update         Check GitHub Releases for a newer version\n"
            "  blip --check-update --copy  Check and copy the upgrade command\n"
            "  blip --doctor               Diagnose the environment and connectivity\n"
        ),
    )
    parser.add_argument(
        "-v",
        "--version",
        action="version",
        version=f"blip v{VERSION}",
    )
    parser.add_argument(
        "--check-update",
        action="store_true",
        help="Check GitHub Releases for a newer version and exit",
    )
    parser.add_argument(
        "-c",
        "--copy",
        action="store_true",
        help="Copy the upgrade command to the clipboard (implies --check-update)",
    )
    parser.add_argument(
        "--doctor",
        action="store_true",
        help="Diagnose Python, terminal, TLS, DNS, endpoint, SQLite, and config; exit",
    )
    parser.add_argument(
        "--offline",
        action="store_true",
        help="Skip network checks in --doctor",
    )
    parser.add_argument(
        "--no-update-check",
        action="store_true",
        help="Skip the passive update notice for this run",
    )
    parser.add_argument(
        "--run",
        "--cli",
        action="store_true",
        dest="run_cli",
        help="Run speed test in non-TUI CLI mode and print detailed logs to stdout",
    )
    parser.add_argument(
        "--history",
        nargs="?",
        const=20,
        type=int,
        metavar="N",
        help="Print saved test history from SQLite to stdout (default: 20 runs, 0 for all)",
    )
    parser.add_argument(
        "-s",
        "--size",
        type=int,
        choices=[25, 50, 100],
        default=None,
        help="Download payload size preset in MB: 25 (default), 50, or 100",
    )
    parser.add_argument(
        "-p",
        "--privacy",
        action="store_true",
        default=None,
        help="Enable Privacy Mode (redact ISP, location, IPs, interface device, VPN, edge)",
    )
    parser.add_argument(
        "--no-privacy",
        action="store_false",
        dest="privacy",
        default=None,
        help="Disable Privacy Mode even when the config file enables it",
    )
    parser.add_argument(
        "--no-save",
        action="store_true",
        help="Do not save CLI test result to SQLite history (CLI mode only)",
    )
    parser.add_argument(
        "--db",
        type=Path,
        default=None,
        help=f"Path to SQLite history database (default: {DB_PATH})",
    )
    parser.add_argument(
        "--json",
        action="store_true",
        help="Output CLI test result as JSON (implies --run)",
    )
    parser.add_argument(
        "--theme",
        choices=THEME_ORDER,
        default=None,
        help=f"Color theme ({', '.join(THEME_ORDER)})",
    )
    parser.add_argument(
        "--no-color",
        action="store_true",
        dest="no_color",
        default=None,
        help="Disable ANSI colors in CLI mode",
    )
    parser.add_argument(
        "--color",
        action="store_false",
        dest="no_color",
        default=None,
        help="Force ANSI colors even when the config file disables them",
    )
    parser.add_argument(
        "--unicode",
        action="store_true",
        dest="unicode",
        default=None,
        help="Force Unicode box-drawing and glyphs",
    )
    parser.add_argument(
        "--no-unicode",
        action="store_false",
        dest="unicode",
        default=None,
        help="Use ASCII-only boxes, bars, and glyphs (BLIP_NO_UNICODE also works)",
    )
    return parser


def main() -> None:
    args = build_arg_parser().parse_args()

    config, config_issues = load_config()
    for issue in config_issues:
        print(f"blip: config: {issue}", file=sys.stderr)
    if "update_interval" in config and UPDATE_INTERVAL_ENV not in os.environ:
        os.environ[UPDATE_INTERVAL_ENV] = str(config["update_interval"])

    settings = resolve_settings(args, config)
    size = settings["size"]
    db_path = settings["db"]
    privacy = settings["privacy"]
    no_color = settings["no_color"]
    theme = settings["theme"]
    set_theme(theme)
    set_unicode(settings["unicode"])

    size_map = {25: 0, 50: 1, 100: 2}
    preset_idx = size_map[size]

    if args.doctor:
        raise SystemExit(
            run_doctor(
                as_json=args.json,
                no_color=no_color,
                db_path=db_path,
                config=config,
                config_issues=config_issues,
                offline=args.offline,
            )
        )

    if args.check_update or args.copy:
        raise SystemExit(
            run_cli_check_update(as_json=args.json, no_color=no_color, copy=args.copy)
        )

    if args.history is not None:
        raise SystemExit(
            run_cli_history(
                limit=args.history,
                privacy=privacy,
                db_path=db_path,
                as_json=args.json,
                no_color=no_color,
            )
        )

    if args.run_cli or args.json:
        raise SystemExit(
            run_cli_test(
                size_preset_idx=preset_idx,
                privacy=privacy,
                save_history=not args.no_save,
                db_path=db_path,
                as_json=args.json,
                no_color=no_color,
                check_updates=not args.no_update_check,
            )
        )

    os.environ.setdefault("ESCDELAY", "25")
    curses.wrapper(
        lambda stdscr: BlipTUI(
            stdscr,
            size_preset_idx=preset_idx,
            privacy_mode=privacy,
            db_path=db_path,
            check_updates=not args.no_update_check,
            theme=theme,
        ).loop()
    )


if __name__ == "__main__":
    main()

