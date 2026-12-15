# Contributing to `blip`

Thanks for your interest in contributing to `blip`!

## Prerequisites

- **Rust toolchain** (`1.75+` / `cargo` + `clippy`)
- Optional: [VHS](https://github.com/charmbracelet/vhs) (`vhs`, `ttyd`, `ffmpeg`, `python3`) if you modify TUI/CLI output and need to regenerate the README GIFs.

## Local workflow

1. Fork the repository and create a branch from `main`.
2. Run the test suite, linter, and release smoke checks:
   ```bash
   cargo test
   cargo clippy --all-targets -- -D warnings
   cargo build --release
   ./target/release/blip --doctor --offline --no-color
   ./target/release/blip --man | mandoc -T lint   # if mandoc is installed
   bash -n install.sh && ./install.sh --dry-run
   ```
3. If your change alters the TUI layout, keybindings, or CLI output, regenerate the demo GIFs:
   ```bash
   ./assets/record.sh
   ```
4. Keep changes focused and ensure both TUI and CLI modes (`--cli`, `--simple`, `--csv`, `--json`, `--privacy`, `--no-unicode`) stay consistent where applicable.

## Opening a pull request

- Keep PRs small and focused on one change.
- Include a brief description of the change and how you tested it.
- Do not commit real `~/.blip/history.db` files or personal network metadata.
