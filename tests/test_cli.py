"""End-to-end CLI tests. All runs use isolated temp databases and no network."""

import json
import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))

import blip

ROOT = Path(__file__).resolve().parent.parent
CLEARED_ENV = (
    "BLIP_CONFIG",
    "BLIP_NO_UNICODE",
    "BLIP_NO_UPDATE_CHECK",
    "BLIP_UPDATE_FAKE_LATEST",
    "BLIP_UPDATE_FAKE_CHANNEL",
    "BLIP_UPDATE_INTERVAL",
    "BLIP_RELEASE_NOTES",
    "NO_COLOR",
)


def run_cli(*args: str, env: dict | None = None, timeout: int = 30) -> subprocess.CompletedProcess:
    merged = {key: value for key, value in os.environ.items() if key not in CLEARED_ENV}
    # Never read the developer's real ~/.blip/config.json during tests.
    merged["BLIP_CONFIG"] = "/nonexistent/blip-test-config.json"
    if env:
        merged.update(env)
    return subprocess.run(
        [sys.executable, str(ROOT / "blip.py"), *args],
        cwd=ROOT,
        env=merged,
        capture_output=True,
        text=True,
        timeout=timeout,
    )


class CliTest(unittest.TestCase):
    def test_version(self) -> None:
        result = run_cli("--version")
        self.assertEqual(result.returncode, 0)
        self.assertIn(f"blip v{blip.VERSION}", result.stdout)

    def test_help_lists_new_flags(self) -> None:
        result = run_cli("--help")
        self.assertEqual(result.returncode, 0)
        for flag in (
            "--check-update",
            "--copy",
            "--no-update-check",
            "--doctor",
            "--offline",
            "--no-privacy",
            "--unicode",
            "--no-unicode",
        ):
            self.assertIn(flag, result.stdout)

    def test_check_update_copy_flag_json(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            # Empty PATH makes clipboard tools unresolvable, so copying fails
            # deterministically without touching the real clipboard.
            result = run_cli(
                "--check-update",
                "--copy",
                "--json",
                env={
                    "BLIP_UPDATE_FAKE_LATEST": "v9.9.9",
                    "BLIP_UPDATE_FAKE_CHANNEL": "pipx",
                    "PATH": tmp,
                },
            )
        self.assertEqual(result.returncode, 0, result.stderr)
        payload = json.loads(result.stdout)
        self.assertIn("copied", payload)
        self.assertFalse(payload["copied"])
        self.assertEqual(payload["upgrade_command"], "pipx upgrade blip-speedtest")

    def test_empty_history_json(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            result = run_cli("--history", "1", "--db", str(Path(tmp) / "h.db"), "--json")
        self.assertEqual(result.returncode, 0, result.stderr)
        payload = json.loads(result.stdout)
        self.assertTrue(payload["ok"])
        self.assertEqual(payload["version"], blip.VERSION)
        self.assertEqual(payload["total_runs"], 0)
        self.assertEqual(payload["runs"], [])

    def test_history_json_with_seed(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            db = Path(tmp) / "h.db"
            store = blip.HistoryStore(db)
            try:
                store.save(9.5, 80.0, 15.0, "Seed ISP", "Seed City", "", "Wi-Fi (en0)", "", 25, 10, "BLR")
            finally:
                store.conn.close()
            result = run_cli("--history", "1", "--db", str(db), "--json")
        self.assertEqual(result.returncode, 0, result.stderr)
        payload = json.loads(result.stdout)
        self.assertEqual(payload["total_runs"], 1)
        self.assertEqual(payload["runs"][0]["isp"], "Seed ISP")

    def test_check_update_json_uses_fake_override(self) -> None:
        result = run_cli("--check-update", "--json", env={"BLIP_UPDATE_FAKE_LATEST": "v9.9.9"})
        self.assertEqual(result.returncode, 0, result.stderr)
        payload = json.loads(result.stdout)
        self.assertEqual(payload["latest"], "v9.9.9")
        self.assertTrue(payload["update_available"])

    def test_ascii_output_is_ascii(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            result = run_cli(
                "--no-unicode",
                "--history",
                "1",
                "--db",
                str(Path(tmp) / "h.db"),
            )
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertTrue(result.stdout.isascii(), result.stdout)

    def test_auto_ascii_when_stdout_cannot_encode_unicode(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            result = run_cli(
                "--history",
                "1",
                "--db",
                str(Path(tmp) / "h.db"),
                env={"PYTHONIOENCODING": "ascii"},
            )
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertTrue(result.stdout.isascii(), result.stdout)

    def test_auto_ascii_on_dumb_terminal(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            result = run_cli(
                "--history",
                "1",
                "--db",
                str(Path(tmp) / "h.db"),
                env={"TERM": "dumb"},
            )
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertTrue(result.stdout.isascii(), result.stdout)

    def test_config_privacy_and_cli_override(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            config = Path(tmp) / "config.json"
            config.write_text('{"privacy": true}', encoding="utf-8")
            db = Path(tmp) / "h.db"
            enabled = run_cli("--history", "1", "--db", str(db), "--json", env={"BLIP_CONFIG": str(config)})
            disabled = run_cli(
                "--history",
                "1",
                "--db",
                str(db),
                "--json",
                "--no-privacy",
                env={"BLIP_CONFIG": str(config)},
            )
        self.assertTrue(json.loads(enabled.stdout)["privacy_mode"])
        self.assertFalse(json.loads(disabled.stdout)["privacy_mode"])

    def test_config_database_path_is_used(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            config = Path(tmp) / "config.json"
            db = Path(tmp) / "from-config.db"
            config.write_text(json.dumps({"db": str(db)}), encoding="utf-8")
            result = run_cli("--history", "1", "--json", env={"BLIP_CONFIG": str(config)})
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(json.loads(result.stdout)["db_path"], str(db))

    def test_doctor_offline_json(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            result = run_cli(
                "--doctor",
                "--offline",
                "--json",
                "--db",
                str(Path(tmp) / "h.db"),
            )
        self.assertEqual(result.returncode, 0, result.stderr)
        payload = json.loads(result.stdout)
        self.assertTrue(payload["ok"])
        statuses = {check["name"]: check["status"] for check in payload["checks"]}
        self.assertEqual(statuses["DNS"], "skip")
        self.assertEqual(statuses["Endpoint"], "skip")

    def test_invalid_config_warns_on_stderr(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            config = Path(tmp) / "config.json"
            config.write_text('{"size": 12}', encoding="utf-8")
            result = run_cli(
                "--history",
                "1",
                "--db",
                str(Path(tmp) / "h.db"),
                env={"BLIP_CONFIG": str(config)},
            )
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("blip: config:", result.stderr)


if __name__ == "__main__":
    unittest.main()