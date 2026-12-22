"""Unit tests for GPU parsing helpers."""

import unittest

from src.core.gpu import parse_nvidia_pmon_output, parse_nvidia_smi_output, shorten_gpu_name


class TestGpuParser(unittest.TestCase):
    def test_parse_nvidia_smi_valid_line(self):
        raw = "0, NVIDIA RTX A2000 Laptop GPU, 15, 512, 4096, 56, 8.25, 420\n"
        gpus = parse_nvidia_smi_output(raw)
        self.assertEqual(len(gpus), 1)
        g = gpus[0]
        self.assertEqual(g.id, "nvidia:0")
        self.assertEqual(g.vendor, "nvidia")
        self.assertEqual(g.name, "NVIDIA RTX A2000 Laptop GPU")
        self.assertAlmostEqual(g.utilization_percent, 15.0)
        self.assertEqual(g.memory_used_bytes, 512 * 1024 * 1024)
        self.assertEqual(g.memory_total_bytes, 4096 * 1024 * 1024)
        self.assertAlmostEqual(g.temperature_c, 56.0)
        self.assertAlmostEqual(g.power_watts, 8.25)
        self.assertEqual(g.clock_mhz, 420)
        self.assertFalse(g.util_is_estimated)

    def test_parse_nvidia_smi_handles_na_fields(self):
        raw = "1, NVIDIA Test GPU, [N/A], 0, 2048, [N/A], [N/A], 300\n"
        gpus = parse_nvidia_smi_output(raw)
        self.assertEqual(len(gpus), 1)
        self.assertIsNone(gpus[0].utilization_percent)
        self.assertIsNone(gpus[0].temperature_c)
        self.assertIsNone(gpus[0].power_watts)
        self.assertEqual(gpus[0].clock_mhz, 300)

    def test_shorten_gpu_name(self):
        self.assertEqual(
            shorten_gpu_name("Intel Corporation TigerLake-H GT1 [UHD Graphics]", "intel"),
            "Intel UHD Graphics",
        )
        self.assertEqual(
            shorten_gpu_name("NVIDIA RTX A2000 Laptop GPU", "nvidia"),
            "RTX A2000",
        )

    def test_parse_nvidia_pmon_output(self):
        raw = """# gpu         pid   type     sm    mem    enc    dec    jpg    ofa     fb   ccpm    command
# Idx           #    C/G      %      %      %      %      %      %     MB     MB    name
    0        1234      G     18      5      0      2      0      0    256      -    chrome
    0        5678      C      -      -      -      -      -      -     64      -    python3
"""
        parsed = parse_nvidia_pmon_output(raw)
        self.assertIn(1234, parsed)
        self.assertEqual(parsed[1234][0], 18.0)
        self.assertEqual(parsed[1234][1], 256 * 1024 * 1024)
        self.assertIn(5678, parsed)
        self.assertEqual(parsed[5678][0], 0.0)
        self.assertEqual(parsed[5678][1], 64 * 1024 * 1024)


if __name__ == "__main__":
    unittest.main()
