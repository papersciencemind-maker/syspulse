"""Unit tests for optional nethogs trace parser and intel_gpu_top JSON parser."""

import unittest

from src.core.gpu import parse_intel_gpu_top_json
from src.core.net_per_proc import parse_nethogs_trace_line


class TestOptionalBackends(unittest.TestCase):
    def test_parse_nethogs_trace_line_valid(self):
        line = "/usr/bin/google-chrome/4321/1000\t10.5\t25.0\n"
        parsed = parse_nethogs_trace_line(line)
        self.assertIsNotNone(parsed)
        pid, rx_bps, tx_bps = parsed
        self.assertEqual(pid, 4321)
        self.assertAlmostEqual(rx_bps, 25.0 * 1024.0)
        self.assertAlmostEqual(tx_bps, 10.5 * 1024.0)

    def test_parse_nethogs_ignores_headers(self):
        self.assertIsNone(parse_nethogs_trace_line("Refreshing:\n"))
        self.assertIsNone(parse_nethogs_trace_line("unknown TCP/0/0\t0.1\t0.2\n"))
        self.assertIsNone(parse_nethogs_trace_line("garbage line"))

    def test_parse_intel_gpu_top_json(self):
        sample = """{
            "period": {"duration": 1000.0},
            "frequency": {"requested": 1100.0, "actual": 950.0},
            "power": {"GPU": 3.45, "Package": 12.1},
            "engines": {
                "Render/3D/0": {"busy": 42.5, "sema": 0.0, "wait": 0.0},
                "Video/0": {"busy": 15.0}
            }
        }"""
        parsed = parse_intel_gpu_top_json(sample)
        self.assertIsNotNone(parsed)
        self.assertAlmostEqual(parsed["util"], 42.5)
        self.assertAlmostEqual(parsed["clock_mhz"], 950.0)
        self.assertAlmostEqual(parsed["power_w"], 3.45)

    def test_parse_intel_gpu_top_invalid_json(self):
        self.assertIsNone(parse_intel_gpu_top_json("{bad json"))


if __name__ == "__main__":
    unittest.main()
