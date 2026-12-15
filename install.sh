#!/usr/bin/env bash
# blip (Rust) installer for macOS and Linux.
#
#   curl -fsSL https://github.com/picogeeks/blip/releases/latest/download/install.sh | bash
#
# Environment:
#   BLIP_VERSION       latest (default) or a release tag such as v0.6.0
#   BLIP_INSTALL_DIR   installation directory (default: ~/.local/bin)
#   BLIP_REPO          GitHub repository (default: picogeeks/blip)
#   BLIP_NO_UNICODE    set to 1/true/yes/on to force the ASCII fallback
#   NO_COLOR           disable ANSI colours when set
#
# This script is intentionally bash 3.2 compatible because macOS ships bash 3.2.

set -euo pipefail

REPO="${BLIP_REPO:-picogeeks/blip}"
VERSION="${BLIP_VERSION:-latest}"
INSTALL_DIR="${BLIP_INSTALL_DIR:-${XDG_BIN_HOME:-${HOME:-}/.local/bin}}"
PROG="blip"
DRY_RUN=0
UNINSTALL=0
UNICODE_MODE="auto"

say() {
    printf '%s\n' "$*"
}

err() {
    printf 'error: %s\n' "$*" >&2
}

die() {
    err "$*"
    exit 1
}

# ---------------------------------------------------------------------------
# Presentation helpers
# ---------------------------------------------------------------------------

C_RESET=''
C_BOLD=''
C_ACCENT=''
C_MUTED=''
C_WARN=''
C_DOWN=''
C_UP=''
C_WHITE=''

if [ -t 1 ] && [ -z "${NO_COLOR:-}" ] && [ "${TERM:-}" != "dumb" ]; then
    C_RESET="$(printf '\033[0m')"
    C_BOLD="$(printf '\033[1m')"
    C_ACCENT="$(printf '\033[38;5;39m')"
    C_MUTED="$(printf '\033[38;5;244m')"
    C_WARN="$(printf '\033[38;5;214m')"
    C_DOWN="$(printf '\033[38;5;42m')"
    C_UP="$(printf '\033[38;5;141m')"
    C_WHITE="$(printf '\033[38;5;255m')"
fi

BLIP_LOGO_UNICODE_HEAD='██╗     ██╗ '
BLIP_LOGO_UNICODE_REST='██║     ██║██╗██████╗
██████╗ ██║██║██╔══██╗
██████╔╝██║██║██████╔╝
╚═════╝ ╚═╝╚═╝██╔═══╝'
BLIP_LOGO_ASCII_HEAD=' _     _ _      '
BLIP_LOGO_ASCII_REST='| |__ | (_)_ __
| '\''_ \| | | '\''_ \
| |_) | | | |_) |
|_.__/|_|_| .__/'

paint() {
    code="$1"
    shift
    if [ -n "$code" ]; then
        printf '%s%s%s' "$code" "$*" "$C_RESET"
    else
        printf '%s' "$*"
    fi
}

accent() { paint "$C_ACCENT" "$@"; }
dim() { paint "$C_MUTED" "$@"; }
warn() { paint "$C_WARN" "$@"; }
down() { paint "$C_DOWN" "$@"; }
up() { paint "$C_UP" "$@"; }
white() { paint "$C_WHITE" "$@"; }
strong() { paint "$C_BOLD$C_WHITE" "$@"; }
heading() { paint "$C_BOLD$C_ACCENT" "$@"; }

print_logo() {
    if [ "$UNICODE" -eq 1 ]; then
        logo_head="$BLIP_LOGO_UNICODE_HEAD"
        logo_rest="$BLIP_LOGO_UNICODE_REST"
    else
        logo_head="$BLIP_LOGO_ASCII_HEAD"
        logo_rest="$BLIP_LOGO_ASCII_REST"
    fi
    printf '%s%s\n' "$(white "$logo_head")" "$(accent "$SYM_DOT")"
    printf '%s\n' "$(white "$logo_rest")"
    printf '%s%s%s %s %s\n' \
        "$C_MUTED" 'made with' "$C_RESET" \
        "$(dim "$SYM_HEART")" \
        "$(dim 'by picogeeks')"
}

print_header() {
    printf '\n'
    print_logo
    printf '\n'
    printf '  %s %s\n' "$(strong 'blip installer')" "$(dim "$SYM_DOT terminal bandwidth & latency monitor")"
    printf '\n'
}

row() {
    printf '  %s  %s  %s\n' \
        "$(accent "$SYM_ARROW")" \
        "$(dim "$(printf '%-12s' "$1")")" \
        "$2"
}

ok_row() {
    printf '  %s  %s  %s\n' \
        "$(down "$SYM_OK")" \
        "$(dim "$(printf '%-12s' "$1")")" \
        "$2"
}

note_row() {
    printf '  %s  %s  %s\n' \
        "$(warn "$SYM_WARN")" \
        "$(dim "$(printf '%-12s' "$1")")" \
        "$2"
}

print_quick_start() {
    printf '  %s\n\n' "$(heading 'Quick start')"
    printf '    %s  %s\n' "$(white 'blip')"                "$(dim 'launch the interactive TUI')"
    printf '    %s  %s\n' "$(white 'blip --cli')"          "$(dim 'run a speed test in the terminal')"
    printf '    %s  %s\n' "$(white 'blip --simple')"       "$(dim 'print Ping / Download / Upload only')"
    printf '    %s  %s\n' "$(white 'blip --json')"         "$(dim 'print the result as JSON')"
    printf '    %s  %s\n' "$(white 'blip --history')"      "$(dim 'show saved test runs')"
    printf '    %s  %s\n' "$(white 'blip --doctor')"       "$(dim 'diagnose runtime and connectivity')"
    printf '    %s  %s\n' "$(white 'blip --version')"      "$(dim 'print the installed version')"
    printf '    %s  %s\n' "$(white 'blip --help')"         "$(dim 'list every option')"
    printf '    %s  %s\n' "$(white 'man blip')"            "$(dim 'open the manual page')"
    printf '\n'
    printf '    %s\n' "$(dim 'Add --privacy to redact ISP, location, IPs, interface, and VPN.')"
}

print_footer() {
    printf '  %s  %s\n' "$(dim 'Docs')" "$(accent "https://github.com/${REPO}")"
    printf '  %s  %s\n' "$(dim 'Issues')" "$(accent "https://github.com/${REPO}/issues")"
}

print_uninstall_hint() {
    hint_base="https://github.com/${REPO}/releases/latest/download/install.sh"
    default_dir="${HOME:-}/.local/bin"
    if [ "$INSTALL_DIR" = "$default_dir" ]; then
        printf '  curl -fsSL %s | bash -s -- --uninstall\n' "$hint_base"
    else
        printf '  curl -fsSL %s | BLIP_INSTALL_DIR="%s" bash -s -- --uninstall\n' \
            "$hint_base" "$INSTALL_DIR"
    fi
}

usage() {
    cat <<'USAGE'
Usage: install.sh [options]

Options:
  -h, --help     Show this help and exit
  --dry-run      Print the detected platform and download URLs
  --uninstall    Remove the installed blip binary
  --unicode      Force the Unicode block logo and glyphs
  --no-unicode   Use the ASCII fallback logo and glyphs

Environment:
  BLIP_VERSION       latest (default) or a release tag such as v0.6.0
  BLIP_INSTALL_DIR   installation directory (default: ~/.local/bin)
  BLIP_REPO          GitHub repository (default: picogeeks/blip)
  BLIP_NO_UNICODE    set to 1/true/yes/on to force the ASCII fallback
  NO_COLOR           disable ANSI colours when set
USAGE
}

for arg in "$@"; do
    case "$arg" in
        -h|--help)
            usage
            exit 0
            ;;
        --dry-run)
            DRY_RUN=1
            ;;
        --uninstall)
            UNINSTALL=1
            ;;
        --unicode)
            UNICODE_MODE="unicode"
            ;;
        --no-unicode)
            UNICODE_MODE="ascii"
            ;;
        *)
            die "unknown argument: $arg (try --help)"
            ;;
    esac
done

UNICODE=1
case "$UNICODE_MODE" in
    ascii)
        UNICODE=0
        ;;
    unicode)
        UNICODE=1
        ;;
    *)
        case "${BLIP_NO_UNICODE:-}" in
            1|[Tt][Rr][Uu][Ee]|[Yy][Ee][Ss]|[Oo][Nn])
                UNICODE=0
                ;;
        esac
        if [ "$UNICODE" -eq 1 ] && [ "${TERM:-}" = "dumb" ]; then
            UNICODE=0
        fi
        ;;
esac

if [ "$UNICODE" -eq 1 ]; then
    SYM_ARROW='→'
    SYM_OK='✓'
    SYM_DOT='●'
    SYM_HEART='♥'
    SYM_WARN='!'
else
    SYM_ARROW='->'
    SYM_OK='ok'
    SYM_DOT='*'
    SYM_HEART='<3'
    SYM_WARN='!'
fi

if [ -z "${HOME:-}" ]; then
    die "HOME is not set"
fi

case "$REPO" in
    */*)
        ;;
    *)
        die "BLIP_REPO must be in owner/repo form"
        ;;
esac

case "$VERSION" in
    latest|v[0-9]*)
        ;;
    *)
        die "BLIP_VERSION must be 'latest' or a release tag such as v0.6.0"
        ;;
esac

case "$INSTALL_DIR" in
    */bin)
        MAN_DIR="${INSTALL_DIR%/bin}/share/man"
        ;;
    *)
        MAN_DIR="${XDG_DATA_HOME:-${HOME:-}/.local/share}/man"
        ;;
esac
MAN_PATH="$MAN_DIR/man1/${PROG}.1"

if [ "$UNINSTALL" -eq 1 ]; then
    print_header
    if [ -e "$INSTALL_DIR/$PROG" ]; then
        if [ "$DRY_RUN" -eq 1 ]; then
            row 'Would remove' "$INSTALL_DIR/$PROG"
        else
            rm -f "$INSTALL_DIR/$PROG"
            ok_row 'Removed' "$INSTALL_DIR/$PROG"
        fi
    else
        note_row 'Not found' "blip is not installed in $INSTALL_DIR"
    fi
    if [ -e "$MAN_PATH" ]; then
        if [ "$DRY_RUN" -eq 1 ]; then
            row 'Would remove' "$MAN_PATH"
        else
            rm -f "$MAN_PATH"
            ok_row 'Removed' "$MAN_PATH"
        fi
    fi
    if [ "$DRY_RUN" -eq 1 ]; then
        printf '\n'
        printf '  %s\n\n' "$(dim 'Dry run: nothing was removed.')"
        exit 0
    fi
    printf '\n'
    printf '  %s\n' "$(dim "Saved history was left in place: $HOME/.blip/history.db")"
    printf '  %s\n' "$(dim 'Remove it too with: rm -rf ~/.blip')"
    printf '\n'
    printf '  %s\n' "$(accent "Thanks for using blip $SYM_HEART")"
    printf '\n'
    exit 0
fi

OS_NAME="$(uname -s)"
case "$OS_NAME" in
    Darwin)
        OS_NAME="macos"
        ;;
    Linux)
        OS_NAME="linux"
        ;;
    *)
        die "unsupported operating system: $OS_NAME (blip supports macOS and Linux)"
        ;;
esac

MACHINE="$(uname -m)"
if [ "$OS_NAME" = "macos" ]; then
    # Prefer the native arm64 build even when this script runs under Rosetta.
    if [ "$(sysctl -n hw.optional.arm64 2>/dev/null || true)" = "1" ]; then
        ARCH="arm64"
    else
        case "$MACHINE" in
            arm64)
                ARCH="arm64"
                ;;
            x86_64)
                ARCH="x86_64"
                ;;
            *)
                die "unsupported macOS architecture: $MACHINE"
                ;;
        esac
    fi
else
    if [ -f /etc/alpine-release ] || { command -v ldd >/dev/null 2>&1 && ldd --version 2>&1 | grep -qi musl; }; then
        die "musl-based Linux detected. Prebuilt binaries target glibc. Build from source with: cargo install --git https://github.com/${REPO}"
    fi
    case "$MACHINE" in
        x86_64|amd64)
            ARCH="x86_64"
            ;;
        aarch64|arm64)
            ARCH="aarch64"
            ;;
        *)
            die "unsupported Linux architecture: $MACHINE. Build from source with: cargo install --git https://github.com/${REPO}"
            ;;
    esac
fi

ASSET="blip-${OS_NAME}-${ARCH}"
if [ "$VERSION" = "latest" ]; then
    BASE_URL="https://github.com/${REPO}/releases/latest/download"
else
    BASE_URL="https://github.com/${REPO}/releases/download/${VERSION}"
fi
ASSET_URL="${BASE_URL}/${ASSET}"
SUMS_URL="${BASE_URL}/SHA256SUMS"

if [ "$DRY_RUN" -eq 1 ]; then
    print_header
    row 'Platform' "$OS_NAME $ARCH"
    row 'Asset' "$ASSET"
    row 'Release' "$VERSION"
    row 'URL' "$ASSET_URL"
    row 'Checksums' "$SUMS_URL"
    row 'Install dir' "$INSTALL_DIR"
    row 'Man page' "$MAN_PATH"
    if [ -e "$INSTALL_DIR/$PROG" ]; then
        row 'Installed' "$("$INSTALL_DIR/$PROG" --version 2>/dev/null || echo 'present')"
    fi
    printf '\n'
    printf '  %s\n' "$(dim 'Dry run: nothing was downloaded or installed.')"
    exit 0
fi

TMPDIR="$(mktemp -d "${TMPDIR:-/tmp}/blip-install.XXXXXX")"
cleanup() {
    rm -rf "$TMPDIR"
}
trap cleanup EXIT INT TERM

fetch() {
    if command -v curl >/dev/null 2>&1; then
        curl -fsSL --proto '=https' --tlsv1.2 --retry 3 --retry-delay 2 \
            --connect-timeout 10 "$1" -o "$2"
    elif command -v wget >/dev/null 2>&1; then
        wget -qO "$2" "$1"
    else
        die "curl or wget is required"
    fi
}

sha256_file() {
    if command -v sha256sum >/dev/null 2>&1; then
        sha256sum "$1" | awk '{ print $1 }'
    elif command -v shasum >/dev/null 2>&1; then
        shasum -a 256 "$1" | awk '{ print $1 }'
    elif command -v openssl >/dev/null 2>&1; then
        openssl dgst -sha256 "$1" | awk '{ print $NF }'
    else
        die "sha256sum, shasum, or openssl is required to verify checksums"
    fi
}

PREV_VERSION=''
if [ -x "$INSTALL_DIR/$PROG" ]; then
    PREV_VERSION="$("$INSTALL_DIR/$PROG" --version 2>/dev/null || true)"
fi

print_header
row 'Platform' "$OS_NAME $ARCH"
row 'Asset' "$ASSET"
row 'Release' "$VERSION"
printf '\n'

row 'Download' "$ASSET"
fetch "$ASSET_URL" "$TMPDIR/$ASSET"
fetch "$SUMS_URL" "$TMPDIR/SHA256SUMS"

BYTES="$(wc -c < "$TMPDIR/$ASSET" | tr -d '[:space:]')"
SIZE="$(awk -v b="$BYTES" 'BEGIN { printf "%.1f MB", b / 1048576 }')"

EXPECTED="$(awk -v name="$ASSET" '$2 == name { print $1 }' "$TMPDIR/SHA256SUMS")"
if [ -z "$EXPECTED" ]; then
    die "checksum for $ASSET was not found in SHA256SUMS"
fi
ACTUAL="$(sha256_file "$TMPDIR/$ASSET")"
if [ "$ACTUAL" != "$EXPECTED" ]; then
    die "checksum mismatch for $ASSET (expected $EXPECTED, got $ACTUAL)"
fi
ok_row 'Checksum' "verified ($SIZE)"

chmod +x "$TMPDIR/$ASSET"

if [ "$OS_NAME" = "macos" ]; then
    xattr -d com.apple.quarantine "$TMPDIR/$ASSET" 2>/dev/null || true
    if command -v codesign >/dev/null 2>&1; then
        codesign --verify "$TMPDIR/$ASSET" >/dev/null 2>&1 \
            || die "downloaded macOS binary failed code signature verification"
        ok_row 'Signature' 'verified'
    fi
fi

if ! RUN_OUTPUT="$("$TMPDIR/$ASSET" --version 2>&1)"; then
    die "downloaded $ASSET failed to run on this system: ${RUN_OUTPUT:-unknown error}. Build from source with: cargo install --git https://github.com/${REPO}"
fi
ok_row 'Binary' "$RUN_OUTPUT"

mkdir -p "$INSTALL_DIR"
if ! install -m 0755 "$TMPDIR/$ASSET" "$INSTALL_DIR/$PROG"; then
    die "could not install to $INSTALL_DIR (set BLIP_INSTALL_DIR to a writable directory)"
fi
ok_row 'Installed' "$INSTALL_DIR/$PROG"

if "$INSTALL_DIR/$PROG" --man > "$TMPDIR/${PROG}.1" 2>/dev/null \
    && mkdir -p "$MAN_DIR/man1" 2>/dev/null \
    && install -m 0644 "$TMPDIR/${PROG}.1" "$MAN_PATH" 2>/dev/null; then
    ok_row 'Man page' "$MAN_PATH"
else
    note_row 'Man page' "could not write to $MAN_PATH (run: blip --man)"
fi

if [ -n "$PREV_VERSION" ] && [ "$PREV_VERSION" != "$RUN_OUTPUT" ]; then
    ok_row 'Updated' "$PREV_VERSION $SYM_ARROW $RUN_OUTPUT"
fi
printf '\n'

case ":${PATH:-}:" in
    *":$INSTALL_DIR:"*)
        ;;
    *)
        note_row 'PATH' "$INSTALL_DIR is not on your PATH"
        printf '    %s\n' "$(dim 'Add it with:')"
        # shellcheck disable=SC2016
        printf '      %s\n' "$(accent "export PATH=\"$INSTALL_DIR:\$PATH\"")"
        printf '    %s\n\n' "$(dim 'Then restart your shell or add that line to your shell profile.')"
        ;;
esac

print_quick_start
printf '\n'
printf '  %s %s\n' "$(heading 'History')" "$(dim "$HOME/.blip/history.db")"
printf '  %s %s\n' "$(heading 'Uninstall')" "$(dim 'removes the binary, keeps your history')"
print_uninstall_hint
printf '\n'
print_footer
printf '\n'
printf '  %s\n' "$(down "$SYM_OK") $(strong 'blip is ready.')"
printf '\n'
