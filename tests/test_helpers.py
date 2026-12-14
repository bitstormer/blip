"""Tests for pure helpers, glyph modes, and interface normalization."""

import os
import sys
import unittest
from pathlib import Path
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))

import blip


class UnicodeModeTest(unittest.TestCase):
    def setUp(self) -> None:
        self._saved = blip.USE_UNICODE

    def tearDown(self) -> None:
        blip.set_unicode(self._saved)

    def test_ascii_logo_is_ascii_and_bounded(self) -> None:
        blip.set_unicode(False)
        lines = blip.build_logo_lines("●")
        self.assertEqual(len(lines), 5)
        for line in lines:
            self.assertTrue(line.isascii(), line)
            self.assertLessEqual(len(line), 22, line)
        self.assertIn("*", lines[0])

    def test_unicode_logo_uses_blocks(self) -> None:
        blip.set_unicode(True)
        lines = blip.build_logo_lines("●")
        self.assertTrue(any("█" in line for line in lines))

    def test_ascii_bar(self) -> None:
        blip.set_unicode(False)
        self.assertEqual(blip.render_thick_bar(10, 0.0), "-" * 10)
        self.assertEqual(blip.render_thick_bar(10, 0.5), "#" * 5 + "-" * 5)
        self.assertEqual(blip.render_thick_bar(10, 1.0), "#" * 10)
        self.assertEqual(len(blip.render_thick_bar(13, 0.33)), 13)
        self.assertEqual(blip.render_thick_bar(10, 2.0), "#" * 10)

    def test_unicode_bar_length(self) -> None:
        blip.set_unicode(True)
        bar = blip.render_thick_bar(10, 0.5)
        self.assertEqual(len(bar), 10)
        self.assertTrue(set(bar) <= set("█░▏▎▍▌▋▊▉ "))

    def test_unicode_braille_sparkline(self) -> None:
        blip.set_unicode(True)
        self.assertEqual(blip.render_sparkline([]), "")
        # Odd count right-aligns into the right dot column of the first cell.
        self.assertEqual(blip.render_sparkline([100.0]), "⢸")
        # Even count packs 2 samples per braille cell.
        self.assertEqual(blip.render_sparkline([25.0, 100.0], peak=100.0), "⣸")
        self.assertEqual(blip.render_sparkline([100.0, 100.0, 100.0], peak=100.0), "⢸⣿")
        # Positive tiny values still show at least 1 dot; zero shows none.
        self.assertEqual(blip.render_sparkline([0.0, 1.0], peak=100.0), "⢀")
        # Relative floor scaling reveals tight variations (e.g. 18ms..22ms ping).
        self.assertEqual(blip.render_sparkline([18.0, 22.0], peak=22.0, floor=18.0), "⣸")

    def test_ascii_sparkline(self) -> None:
        blip.set_unicode(False)
        spark = blip.render_sparkline([0.0, 50.0, 100.0], peak=100.0)
        self.assertTrue(spark.isascii())
        self.assertEqual(len(spark), 3)
        self.assertEqual(spark, ".+@")

    def test_logo_templates_are_the_single_source(self) -> None:
        self.assertEqual(len(blip.LOGO_UNICODE), 5)
        self.assertEqual(len(blip.LOGO_ASCII), 5)
        self.assertIn("{dot}", blip.LOGO_UNICODE[0])
        self.assertIn("{dot}", blip.LOGO_ASCII[0])
        self.assertTrue(all(line.isascii() for line in blip.LOGO_ASCII))

    def test_translation_and_glyphs(self) -> None:
        blip.set_unicode(False)
        self.assertEqual(blip.to_ascii("╭─╮│•↑↓♥"), "+-+||^v<3")
        self.assertEqual(blip.g("heart"), "<3")
        self.assertEqual(blip.g("lock"), "[LOCK]")

        blip.set_unicode(True)
        self.assertEqual(blip.to_ascii("↑"), "↑")
        self.assertEqual(blip.g("heart"), "♥")


class TerminalSupportTest(unittest.TestCase):
    def test_dumb_terminal_falls_back_to_ascii(self) -> None:
        with mock.patch.dict(os.environ, {"TERM": "dumb"}, clear=True):
            self.assertFalse(blip.terminal_supports_unicode())

    def test_ascii_stdout_falls_back_to_ascii(self) -> None:
        stream = mock.Mock()
        stream.encoding = "ascii"
        with mock.patch.dict(os.environ, {"TERM": "xterm-256color"}, clear=True):
            with mock.patch.object(blip.sys, "stdout", stream):
                self.assertFalse(blip.terminal_supports_unicode())

    def test_utf8_stdout_supports_unicode(self) -> None:
        stream = mock.Mock()
        stream.encoding = "utf-8"
        with mock.patch.dict(os.environ, {"TERM": "xterm-256color"}, clear=True):
            with mock.patch.object(blip.sys, "stdout", stream):
                self.assertTrue(blip.terminal_supports_unicode())

    def test_unknown_encoding_defaults_to_unicode(self) -> None:
        stream = mock.Mock()
        stream.encoding = None
        with mock.patch.dict(os.environ, {"TERM": "xterm-256color"}, clear=True):
            with mock.patch.object(blip.sys, "stdout", stream):
                self.assertTrue(blip.terminal_supports_unicode())


class ColoTest(unittest.TestCase):
    def test_dict(self) -> None:
        self.assertEqual(
            blip.parse_colo_info({"iata": "hyd", "city": "Hyderabad", "cca2": "in"}),
            ("HYD", "HYD (Hyderabad, IN)"),
        )

    def test_json_string(self) -> None:
        self.assertEqual(
            blip.parse_colo_info('{"iata": "BOM", "city": "Mumbai", "cca2": "IN"}'),
            ("BOM", "BOM (Mumbai, IN)"),
        )

    def test_literal_dict_string(self) -> None:
        self.assertEqual(blip.parse_colo_info("{'iata': 'DEL'}"), ("DEL", "DEL (New Delhi, IN)"))

    def test_iata_lookup(self) -> None:
        self.assertEqual(blip.parse_colo_info("BLR"), ("BLR", "BLR (Bengaluru, IN)"))

    def test_already_formatted(self) -> None:
        self.assertEqual(blip.parse_colo_info("HYD (Hyderabad, IN)"), ("HYD", "HYD (Hyderabad, IN)"))

    def test_empty_values(self) -> None:
        self.assertEqual(blip.parse_colo_info(""), ("--", "Detecting..."))
        self.assertEqual(blip.parse_colo_info(None), ("--", "Detecting..."))

    def test_privacy_formatting(self) -> None:
        self.assertEqual(blip.format_edge_node("BLR", privacy=True), "░░░ (░░░░░░░░░░)")
        self.assertEqual(blip.format_edge_node("BLR"), "BLR (Bengaluru, IN)")


class CancelTest(unittest.TestCase):
    def test_cancel_sets_the_event(self) -> None:
        runner = blip.SpeedTestRunner()
        runner.cancel_event.clear()
        self.assertFalse(runner.cancel_event.is_set())
        runner.cancel()
        self.assertTrue(runner.cancel_event.is_set())

    def test_live_rate_sampling_intervals_and_cap(self) -> None:
        runner = blip.SpeedTestRunner()
        samples: list[float] = []
        # Too soon (< 0.10s) -> ignored
        t, b = runner._sample_live_rate(samples, 1.0, 0, 1_000_000, 1.05)
        self.assertEqual((t, b, samples), (1.0, 0, []))
        # At 0.10s with 1 MB transferred -> 80 Mbps
        t, b = runner._sample_live_rate(samples, 1.0, 0, 1_000_000, 1.10)
        self.assertEqual((t, b), (1.10, 1_000_000))
        self.assertAlmostEqual(samples[0], 80.0, places=3)
        # Buffer caps at 64 samples
        for i in range(70):
            t, b = runner._sample_live_rate(samples, t, b, b + 500_000, t + 0.11)
        self.assertEqual(len(samples), 64)


class InterfaceTest(unittest.TestCase):
    def test_legacy_vpn_suffix(self) -> None:
        self.assertEqual(
            blip.split_legacy_iface_vpn("Wi-Fi (en0) + VPN(utun0)", ""),
            ("Wi-Fi (en0)", "utun0"),
        )

    def test_dedicated_vpn_column(self) -> None:
        self.assertEqual(
            blip.split_legacy_iface_vpn("Wi-Fi (en0)", "utun0"),
            ("Wi-Fi (en0)", "utun0"),
        )

    def test_empty_values(self) -> None:
        self.assertEqual(blip.split_legacy_iface_vpn("", ""), ("Unknown", ""))


class ThemeTest(unittest.TestCase):
    def setUp(self) -> None:
        self._saved = blip.ACTIVE_THEME

    def tearDown(self) -> None:
        blip.set_theme(self._saved)

    def test_all_themes_have_required_slots(self) -> None:
        required = {"accent", "down", "up", "warn", "muted", "select_fg", "select_bg", "white"}
        for name, palette in blip.THEMES.items():
            self.assertEqual(set(palette.keys()), required, name)

    def test_set_theme_and_cli_printer_colors(self) -> None:
        self.assertEqual(blip.set_theme("Dracula"), "dracula")
        self.assertEqual(blip.set_theme("unknown-theme"), "default")
        blip.set_theme("catppuccin")
        printer = blip.CliPrinter(use_color=True, is_tty=True)
        styled = printer.style("ok", "down")
        self.assertIn(f"\033[38;5;{blip.THEMES['catppuccin']['down']}m", styled)


if __name__ == "__main__":
    unittest.main()