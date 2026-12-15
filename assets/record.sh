#!/usr/bin/env bash
# Regenerate the README demo GIFs with VHS (https://github.com/charmbracelet/vhs).
#
#   ./assets/record.sh
#
# Requires: vhs, ttyd, ffmpeg, cargo, python3.
# The TUI recording uses a throwaway seeded DB (assets/demo.db) so your real
# ~/.blip/history.db is never touched.

set -euo pipefail

usage() {
    cat <<'USAGE'
Usage: ./assets/record.sh

Builds the release binary, seeds assets/demo.db, and re-records all README demo GIFs with VHS.
Takes no arguments.
USAGE
}

for arg in "$@"; do
    case "$arg" in
        -h|--help)
            usage
            exit 0
            ;;
        *)
            echo "record.sh: unexpected argument '$arg'" >&2
            usage >&2
            exit 2
            ;;
    esac
done

cd "$(dirname "$0")/.."

# Keep recordings deterministic: never read the developer's ~/.blip/config.json.
DEMO_CONFIG_DIR="$(mktemp -d)"
trap 'rm -rf "$DEMO_CONFIG_DIR"' EXIT
export BLIP_CONFIG="$DEMO_CONFIG_DIR/config.json"

if ! command -v vhs >/dev/null 2>&1; then
    echo "vhs not found on PATH — install it from https://github.com/charmbracelet/vhs" >&2
    exit 1
fi

if [ ! -x ./target/release/blip ]; then
    echo "==> Building release binary"
    cargo build --release
fi

echo "==> Seeding assets/demo.db"
python3 assets/seed_demo_db.py assets/demo.db

echo "==> Recording assets/demo-tui.gif"
vhs assets/demo-tui.tape

echo "==> Recording assets/demo-cli.gif"
vhs assets/demo-cli.tape

echo "==> Recording assets/demo-formats.gif"
vhs assets/demo-formats.tape

echo "==> Done"
ls -lh assets/demo-tui.gif assets/demo-cli.gif assets/demo-formats.gif
