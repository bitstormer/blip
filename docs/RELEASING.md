# Releasing `blip` (Rust)

1. **Bump the version** in both `Cargo.toml` (`version = "X.Y.Z"`) and `pyproject.toml` (`version = "X.Y.Z"`).
2. **Verify locally:**
   ```bash
   cargo test
   cargo clippy --all-targets -- -D warnings
   cargo build --release
   ./target/release/blip --doctor --offline --no-color
   ./target/release/blip --run --no-save --json
   bash -n install.sh && ./install.sh --dry-run
   ```
3. **Commit and tag:**
   ```bash
   git add -A
   git commit -m "chore: release vX.Y.Z"
   git tag vX.Y.Z
   git push origin main vX.Y.Z
   ```
4. **GitHub Actions (`release.yml`):**
   - Verifies the tag matches `Cargo.toml`.
   - Builds `blip-macos-arm64`, `blip-macos-x86_64`, `blip-linux-x86_64`, and `blip-linux-aarch64`.
   - Generates `SHA256SUMS`, attaches `install.sh`, and publishes the GitHub Release (marking `-rc` / `-beta` tags as prereleases).
