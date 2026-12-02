"""Paired timestamps, missing/denied fields and device-specific representations."""
from pathlib import Path
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from diagnostics import Facts, cpu_list, make_report, network_report, parse_sections


def sections(**entries):
    return "".join(f"@@\t{k}\t/{k}\n{v}\n" for k, v in entries.items())


class DiagnosticsTests(unittest.TestCase):
    def test_two_addresses_driver_load_zero_and_process_window(self):
        sample = sections(**{
            "begin.uptime": "30.1 8", "end.uptime": "31.1 8",
            "begin.cpu": "cpu 20 0 10 70 0 0 0 0 4 0",
            "end.cpu": "cpu 24 0 12 84 0 0 0 0 7 0", "cpu.online": "0-3",
            "ip.address": "2: wlan0 inet 10.0.0.1/24 scope global\n2: wlan0 inet 10.0.0.2/24 scope global secondary\n2: wlan0 inet6 fe80::1/64 scope link\n2: wlan0 inet6 fe80::2/64 scope link tentative",
            "ip.route4": "default via 10.0.0.9 dev wlan0", "ip.route6": "",
            "gpu.gpu0.driver": "mali", "end.gpu.gpu0.load": "0@200000000Hz",
            "memory": "MemTotal: 1024 kB\nSwapTotal: 0 kB",
            "begin.pid": "456 30 4 9 4", "end.pid": "456 32 5 10 4", "final.pid": "456 32 5 10 4",
            "pid.status": "VmRSS: 17 kB", "pid.rollup": "!! permission denied"})
        report = make_report(sample, {"transport": "test"}, 1, 7)
        self.assertEqual(len(report["network"]["interfaces"]["value"]["wlan0"]["addresses"]), 3)
        self.assertEqual(report["network"]["default_routes"]["IPv6"]["value"], [])
        self.assertEqual(report["cpu"]["utilization"]["value"], 30)
        self.assertEqual(report["gpu"]["devices"][0]["end"]["load"]["value"], 0)
        self.assertEqual(report["gpu"]["devices"][0]["end"]["load_clock"]["value"], 200000000)
        self.assertIsNone(report["memory"]["MemAvailable"]["value"])
        self.assertEqual(report["memory"]["SwapTotal"]["value"], 0)
        self.assertEqual(report["process"]["minor_faults_delta"]["value"], 2)
        self.assertEqual(report["process"]["cpu"]["value"], 20)
        self.assertEqual(report["process"]["rollup"]["Pss"]["reason"], "permission denied")
        self.assertFalse(report["core"]["generated"])
        self.assertIn("memory", report["checks"])

    def test_unsupported_stale_pid_and_invalid_driver_samples(self):
        report = make_report(sections(**{"end.gpu.dev.load": "120@300Hz", "begin.pid": "1 2 3 4 5",
            "end.pid": "2 2 3 4 5", "final.pid": "2 2 3 4 5", "core": "/bin/gdb"}), {}, 1, 9)
        self.assertTrue(report["process"]["reason"])
        self.assertIsNone(report["cpu"]["utilization"]["value"])
        self.assertIsNone(report["gpu"]["devices"][0]["end"]["load"]["value"])
        self.assertEqual(report["core"]["permission"], "unverified")
        self.assertFalse(report["core"]["generated"])
        self.assertIsNone(cpu_list("1-0"))

    def test_non_iproute2_device(self):
        facts = Facts(parse_sections(sections(**{"ip.address":"!! tool unavailable", "ifconfig":
            "eth1: flags=4163<UP> mtu 1500\ninet 10.1.2.3 netmask 255.255.255.0\ninet6 fe80::2 prefixlen 64",
            "route4.proc": "eth1 00000000 0102010A 0003 0 0 0 00000000",
            "route6.proc": "!! permission denied"})))
        result = network_report(facts)
        self.assertEqual(len(result["interfaces"]["value"]["eth1"]["addresses"]), 2)
        self.assertEqual(result["default_routes"]["IPv4"]["value"], ["default via 10.1.2.1 dev eth1"])
        self.assertIsNone(result["default_routes"]["IPv6"]["value"])
