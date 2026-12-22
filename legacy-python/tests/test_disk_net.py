"""Unit tests for /proc/diskstats and /proc/net/dev parsers."""

import unittest

from src.core.disk_net import parse_diskstats, parse_net_dev


class TestDiskNetParsers(unittest.TestCase):
    def test_parse_diskstats_filters_partitions_and_loops(self):
        raw = """   7       0 loop0 10 0 20 0 0 0 0 0 0 0 0 0 0 0 0
 259       0 nvme0n1 100 5 2000 50 40 2 800 30 0 120 80 0 0 0 0
 259       1 nvme0n1p1 10 0 200 5 2 0 16 1 0 10 6 0 0 0 0
   8       0 sda 20 1 400 10 10 1 200 5 0 20 15 0 0 0 0
"""
        parsed = parse_diskstats(raw)
        self.assertEqual(set(parsed.keys()), {"nvme0n1", "sda"})
        self.assertEqual(parsed["nvme0n1"], (100, 2000, 40, 800, 120))

    def test_parse_net_dev_excludes_loopback(self):
        raw = """Inter-|   Receive                                                |  Transmit
 face |bytes    packets errs drop fifo frame compressed multicast|bytes    packets errs drop fifo colls carrier compressed
    lo: 1000 10 0 0 0 0 0 0 1000 10 0 0 0 0 0 0
docker0: 500 5 0 0 0 0 0 0 500 5 0 0 0 0 0 0
br-abc123: 100 1 0 0 0 0 0 0 100 1 0 0 0 0 0 0
wlp0s20f3: 50000 50 0 0 0 0 0 0 25000 25 0 0 0 0 0 0
"""
        parsed = parse_net_dev(raw)
        self.assertEqual(set(parsed.keys()), {"wlp0s20f3"})
        self.assertEqual(parsed["wlp0s20f3"], (50000, 25000))
        all_ifaces = parse_net_dev(raw, include_virtual=True)
        self.assertIn("docker0", all_ifaces)
        self.assertIn("br-abc123", all_ifaces)


if __name__ == "__main__":
    unittest.main()
