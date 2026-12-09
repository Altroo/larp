from __future__ import annotations

import contextlib
import io
import json
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import analyze_paging


BS = chr(92)


class AnalyzePagingTests(unittest.TestCase):
    def setUp(self):
        self._tmp = tempfile.TemporaryDirectory(prefix="larp-paging-test-")
        self.addCleanup(self._tmp.cleanup)
        self.dir = Path(self._tmp.name)

    def write(self, text: str, *, encoding: str = "utf-8-sig") -> Path:
        path = self.dir / "memory.csv"
        path.write_text(text, encoding=encoding, newline="")
        return path

    def header(self, counter: str) -> str:
        return BS + BS + "PC" + BS + counter

    def test_typeperf_banner_and_system_commit_metrics(self):
        banner = '"(PDH-CSV 4.0) (UTC+00:00)(0)"'
        headers = [
            '"(PDH-CSV 4.0) (UTC+00:00)(0)"',
            f'"{self.header("Memory" + BS + "Available MBytes")}"',
            f'"{self.header("Memory" + BS + "Committed Bytes")}"',
            f'"{self.header("Memory" + BS + "Commit Limit")}"',
            f'"{self.header("Memory" + BS + "Pages Input/sec")}"',
            f'"{self.header("Memory" + BS + "Page Reads/sec")}"',
            f'"{self.header("Paging File(_Total)" + BS + "% Usage")}"',
        ]
        rows = [
            '"12/08/2026 10:00:00.000","4096","8589934592","17179869184","0","0","75"',
            '"12/08/2026 10:00:01.000","2048","12884901888","17179869184","12000","80","75"',
        ]
        path = self.write("\n".join((banner, ",".join(headers), *rows)) + "\n")

        report = analyze_paging.analyze_file(path)

        self.assertEqual(report["format"], "larp-perfmon-paging@1")
        self.assertEqual(report["samples"], 2)
        self.assertEqual(report["first_timestamp"], "12/08/2026 10:00:00.000")
        self.assertEqual(report["last_timestamp"], "12/08/2026 10:00:01.000")
        self.assertEqual(report["metrics"]["available_mib"]["min"], 2048.0)
        self.assertEqual(report["metrics"]["commit_headroom_bytes"]["min"], 4 * 1024**3)
        self.assertEqual(report["metrics"]["commit_headroom_bytes"]["max"], 8 * 1024**3)
        self.assertEqual(report["metrics"]["commit_ratio_pct"]["average"], 62.5)
        self.assertEqual(report["metrics"]["pages_input_per_sec"]["max"], 12000.0)
        self.assertEqual(report["metrics"]["page_reads_per_sec"]["max"], 80.0)
        self.assertEqual(report["metrics"]["pagefile_usage_pct"]["last"], 75.0)
        self.assertIn("not active disk I/O", report["notes"][0])

    def test_pagefile_occupancy_is_not_reported_as_active_paging(self):
        headers = [
            '"Timestamp"',
            f'"{self.header("Paging File(_Total)" + BS + "% Usage")}"',
            f'"{self.header("Memory" + BS + "Pages Input/sec")}"',
            f'"{self.header("Memory" + BS + "Page Reads/sec")}"',
        ]
        rows = ['"10:00:00","91","0","0"', '"10:00:01","91","0","0"']
        path = self.write("\n".join((",".join(headers), *rows)) + "\n")

        report = analyze_paging.analyze_file(path)

        self.assertEqual(report["metrics"]["pagefile_usage_pct"]["max"], 91.0)
        self.assertEqual(report["metrics"]["pages_input_per_sec"]["max"], 0.0)
        self.assertEqual(report["metrics"]["page_reads_per_sec"]["max"], 0.0)
        self.assertIn("do not identify the source", report["notes"][1])

    def test_utf16_csv_with_decimal_comma(self):
        headers = [
            '"Timestamp"',
            f'"{self.header("Memory" + BS + "Available MBytes")}"',
            f'"{self.header("Memory" + BS + "Committed Bytes")}"',
            f'"{self.header("Memory" + BS + "Commit Limit")}"',
        ]
        row = '"10:00:00","1024,5","1073741824","2147483648"'
        path = self.write("\n".join((",".join(headers), row)) + "\n", encoding="utf-16")

        report = analyze_paging.analyze_file(path)

        self.assertEqual(report["metrics"]["available_mib"]["last"], 1024.5)
        self.assertEqual(report["metrics"]["commit_ratio_pct"]["last"], 50.0)

    def test_number_treats_comma_as_decimal_separator(self):
        self.assertEqual(analyze_paging._number("1024,5"), 1024.5)
        self.assertEqual(analyze_paging._number("123,456"), 123.456)
        self.assertEqual(analyze_paging._number("1,234"), 1.234)
        self.assertIsNone(analyze_paging._number("1,234,567"))

    def test_cim_property_headers_include_process_memory(self):
        headers = [
            "Timestamp", "AvailableMBytes", "CommittedBytes", "CommitLimit",
            "PagesInputPersec", "PageReadsPersec", "PagesOutputPersec",
            "PageWritesPersec", "PagefileUsagePct", "ProcessPrivateBytes",
            "ProcessWorkingSetPrivate", "ProcessPageFaultsPersec",
        ]
        row = [
            "10:00:00", "14336", str(60 * 1024**3), str(64 * 1024**3),
            "27", "11", "0", "0", "0", str(24 * 1024**3),
            str(5 * 1024**3), "2450",
        ]
        path = self.write(",".join(headers) + "\n" + ",".join(row) + "\n")

        report = analyze_paging.analyze_file(path)

        self.assertEqual(report["metrics"]["available_mib"]["last"], 14336.0)
        self.assertEqual(report["metrics"]["pagefile_usage_pct"]["last"], 0.0)
        self.assertEqual(report["metrics"]["process_private_bytes"]["last"], 24 * 1024**3)
        self.assertEqual(report["metrics"]["process_working_set_private_bytes"]["last"], 5 * 1024**3)
        self.assertEqual(report["metrics"]["process_page_faults_per_sec"]["last"], 2450.0)
        self.assertIn("not resident RAM", report["notes"][3])

    def test_unknown_headers_are_rejected(self):
        path = self.write(
            '"Timestamp","' + self.header("Processor(_Total)" + BS + "% Processor Time") + '"\n'
            '"10:00:00","5"\n'
        )
        with self.assertRaisesRegex(ValueError, "No supported Windows memory counters"):
            analyze_paging.analyze_file(path)

    def test_short_rows_and_missing_counters_are_tolerated(self):
        headers = [
            '"Timestamp"',
            f'"{self.header("Memory" + BS + "Available MBytes")}"',
            f'"{self.header("Memory" + BS + "Pages Input/sec")}"',
        ]
        rows = ['"10:00:00","4096","12"', '"10:00:01","2048"']
        path = self.write("\n".join((",".join(headers), *rows)) + "\n")

        report = analyze_paging.analyze_file(path)

        self.assertEqual(report["samples"], 1)
        self.assertEqual(report["metrics"]["available_mib"]["last"], 4096.0)
        self.assertIn("commit_limit_bytes", report["missing_counters"])

    def test_time_range_uses_rows_with_at_least_one_numeric_counter(self):
        path = self.write(
            "Timestamp,ProcessPrivateBytes,AvailableMBytes,Other\n"
            "10:00:00,,,1\n"
            "10:00:01,2048,,1\n"
            "10:00:02,,0,1\n"
            "10:00:03,N/A,-,1\n"
        )

        report = analyze_paging.analyze_file(path)

        self.assertEqual(report["samples"], 2)
        self.assertEqual(report["first_timestamp"], "10:00:01")
        self.assertEqual(report["last_timestamp"], "10:00:02")
        self.assertEqual(report["metrics"]["process_private_bytes"]["samples"], 1)
        self.assertEqual(report["metrics"]["available_mib"]["last"], 0)

    def test_json_cli_and_text_report(self):
        path = self.write(
            '"Timestamp","' + self.header("Memory" + BS + "Available MBytes") + '"\n'
            '"10:00:00","2048"\n'
        )
        output = io.StringIO()
        with contextlib.redirect_stdout(output):
            code = analyze_paging.main([str(path), "--json"])
        self.assertEqual(code, 0)
        self.assertEqual(json.loads(output.getvalue())["samples"], 1)

        report = analyze_paging.analyze_file(path)
        text = analyze_paging.render_text(report)
        self.assertIn("Available physical RAM", text)
        self.assertIn("pagefile space occupancy", text)


if __name__ == "__main__":
    unittest.main()
