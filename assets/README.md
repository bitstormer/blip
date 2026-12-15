# `assets/` — README demo recordings

These files exist **only** to generate the GIFs embedded in the top-level
[`README.md`](../README.md). Nothing here is required to build or run `blip`.

| File | Tracked | Purpose |
| :--- | :---: | :--- |
| `demo-tui.gif` | yes | Interactive TUI recording (live speed test + detail modal) |
| `demo-tui.png` | yes | Static 1240×720 preview screenshot of the interactive TUI |
| `demo-cli.gif` | yes | CLI mode recording (`--cli`) |
| `demo-formats.gif` | yes | Scriptable output formats recording (`--simple`, `--csv`, `--json`) |
| `demo-tui.tape` | yes | [VHS](https://github.com/charmbracelet/vhs) script for the TUI GIF |
| `demo-cli.tape` | yes | VHS script for the CLI GIF |
| `demo-formats.tape` | yes | VHS script for the output formats GIF |
| `seed_demo_db.py` | yes | Seeds a throwaway SQLite DB with fake runs so the history table and sparklines look populated |
| `record.sh` | yes | One-command regeneration wrapper |
| `demo.db` | **no** | Throwaway seeded database; created by `record.sh`, covered by `*.db` in `.gitignore` |

## Regenerating the GIFs

```bash
./assets/record.sh
```

Requires `vhs`, `ttyd`, `ffmpeg`, and `python3` on `PATH`:

```bash
# macOS
brew install vhs
```

## Privacy

Both tapes pass `--privacy`, so the published GIFs redact ISP, location, public/LAN IP,
interface device name, VPN, and edge node. The seeded demo rows in `seed_demo_db.py`
use a documentation-reserved IP (`203.0.113.42`, RFC 5737) and fake ISP/location values.

> **Never** point `seed_demo_db.py` at your real `~/.blip/history.db`, and never let a
> tape run against the default DB path — the live speed test performed during the TUI
> recording saves a real result row.

## Tape notes

- **Terminal size matters.** `blip` refuses to draw below `82x27`. With `FontSize 15`,
  `Width 1240`, `Height 720` yields ~`38x119`, comfortably above the floor. If you change
  the font or dimensions, confirm with `stty size` inside a test tape first.
- **`PlaybackSpeed 2`** keeps the GIFs under ~1 MB. Drop it to `1` for real-time pacing,
  or raise it to shrink the files further.
- **`Sleep` budgets are tuned to a fast connection.** The TUI tape allows `22s` after
  pressing `R`; the CLI tape allows `24s`. On a slow link, increase these or the GIF will
  capture a mid-test state.
- `Set LoopOffset` is not used, so the GIFs restart from the shell prompt on each loop.

## When to re-record

Re-run `./assets/record.sh` after any change that alters the TUI layout, the CLI output
format, the color palette, the keybindings shown in the footer, or the branding/signature.
Stale GIFs are worse than no GIFs — they misrepresent the app.
