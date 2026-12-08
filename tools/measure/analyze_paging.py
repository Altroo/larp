#!/usr/bin/env python3
"""Summarize Windows PerfMon CSV captures for host-memory and paging pressure.

The parser streams the CSV and retains only online statistics, not its rows.
It distinguishes pagefile occupancy from hard-fault page-in activity and never
attributes page-ins to the pagefile alone.
"""

from __future__ import annotations

import argparse
import csv
import json
import math
import sys
from dataclasses import dataclass
from pathlib import Path
from typing import TextIO

FORMAT_ID = "larp-perfmon-paging@1"
BS = chr(92)

_COUNTER_SUFFIXES = {
    "available_mib": BS + "memory" + BS + "available mbytes",
    "committed_bytes": BS + "memory" + BS + "committed bytes",
    "commit_limit_bytes": BS + "memory" + BS + "commit limit",
    "pages_input_per_sec": BS + "memory" + BS + "pages input/sec",
    "page_reads_per_sec": BS + "memory" + BS + "page reads/sec",
    "pages_output_per_sec": BS + "memory" + BS + "pages output/sec",
    "page_writes_per_sec": BS + "memory" + BS + "page writes/sec",
    "pagefile_usage_pct": BS + "paging file(_total)" + BS + "% usage",
}

_CIM_COUNTER_NAMES = {
    "availablembytes": "available_mib",
    "committedbytes": "committed_bytes",
    "commitlimit": "commit_limit_bytes",
    "pagesinputpersec": "pages_input_per_sec",
    "pagereadspersec": "page_reads_per_sec",
    "pagesoutputpersec": "pages_output_per_sec",
    "pagewritespersec": "page_writes_per_sec",
    "pagefileusagepct": "pagefile_usage_pct",
    "processprivatebytes": "process_private_bytes",
    "processworkingsetprivate": "process_working_set_private_bytes",
    "processpagefaultspersec": "process_page_faults_per_sec",
}

_LABELS = {
    "available_mib": "Available physical RAM",
    "committed_bytes": "System committed bytes",
    "commit_limit_bytes": "System commit limit",
    "commit_headroom_bytes": "System commit headroom",
    "commit_ratio_pct": "System commit used",
    "pages_input_per_sec": "Pages input / sec",
    "page_reads_per_sec": "Page reads / sec",
    "pages_output_per_sec": "Pages output / sec",
    "page_writes_per_sec": "Page writes / sec",
    "pagefile_usage_pct": "Pagefile space used",
    "process_private_bytes": "Process Private Bytes (commit)",
    "process_working_set_private_bytes": "Process private working set",
    "process_page_faults_per_sec": "Process page faults / sec (soft + hard)",
}

_METRIC_ORDER = tuple(_LABELS)


@dataclass
class OnlineStats:
    count: int = 0
    total: float = 0.0
    minimum: float | None = None
    maximum: float | None = None
    last: float | None = None

    def add(self, value: float) -> None:
        self.count += 1
        self.total += value
        self.minimum = value if self.minimum is None else min(self.minimum, value)
        self.maximum = value if self.maximum is None else max(self.maximum, value)
        self.last = value

    def as_dict(self) -> dict[str, float | int | None]:
        return {
            "samples": self.count,
            "min": self.minimum,
            "average": self.total / self.count if self.count else None,
            "max": self.maximum,
            "last": self.last,
        }


def _counter_key(header: str) -> str | None:
    normalized = header.strip().strip('"').casefold()
    cim_name = normalized.replace("_", "").replace(" ", "")
    if cim_name in _CIM_COUNTER_NAMES:
        return _CIM_COUNTER_NAMES[cim_name]
    for key, suffix in _COUNTER_SUFFIXES.items():
        if normalized.endswith(suffix):
            return key
    return None


def _number(value: str) -> float | None:
    value = value.strip()
    if not value or value in {"-", "N/A", "n/a"}:
        return None
    if " " in value or chr(160) in value:
        value = value.replace(chr(160), "").replace(" ", "")
    # Decimal commas have one or two trailing digits; three digits are treated
    # as a thousands group so values such as 1,234 are not misread as 1.234.
    if "," in value and "." not in value:
        whole, separator, fraction = value.rpartition(",")
        if separator and fraction.isdigit() and len(fraction) in (1, 2):
            value = whole + "." + fraction
        else:
            value = value.replace(",", "")
    try:
        result = float(value)
    except ValueError:
        return None
    return result if math.isfinite(result) else None


def _parse_stream(stream: TextIO) -> dict:
    reader = csv.reader(stream)
    first = next(reader, None)
    if first is None:
        raise ValueError("CSV is empty")

    # typeperf emits a one-cell PDH banner before the actual header row.
    if len(first) == 1 and first[0].lstrip(chr(0xFEFF)).startswith("(PDH-CSV"):
        headers = next(reader, None)
    else:
        headers = first
    if not headers:
        raise ValueError("CSV has no header row")

    indexes: dict[str, int] = {}
    for index, header in enumerate(headers):
        key = _counter_key(header)
        if key is not None and key not in indexes:
            indexes[key] = index
    if not indexes:
        raise ValueError("No supported Windows memory counters were found in the CSV header")

    stats = {key: OnlineStats() for key in indexes}
    stats["commit_headroom_bytes"] = OnlineStats()
    stats["commit_ratio_pct"] = OnlineStats()

    selected = tuple((key, index, stats[key]) for key, index in indexes.items())
    samples = 0
    first_timestamp: str | None = None
    last_timestamp: str | None = None

    for row in reader:
        if len(row) < len(headers):
            continue
        timestamp = row[0] if row else ""
        if timestamp:
            first_timestamp = first_timestamp or timestamp
            last_timestamp = timestamp

        has_value = False
        committed: float | None = None
        limit: float | None = None
        for key, index, counter_stats in selected:
            value = _number(row[index])
            if value is None:
                continue
            counter_stats.add(value)
            has_value = True
            if key == "committed_bytes":
                committed = value
            elif key == "commit_limit_bytes":
                limit = value

        if not has_value:
            continue
        samples += 1

        if committed is not None and limit is not None and limit > 0:
            stats["commit_headroom_bytes"].add(max(0.0, limit - committed))
            stats["commit_ratio_pct"].add((committed / limit) * 100.0)

    if samples == 0:
        raise ValueError("CSV contains no numeric samples for supported counters")

    missing = [key for key in _COUNTER_SUFFIXES if key not in indexes]
    return {
        "format": FORMAT_ID,
        "samples": samples,
        "first_timestamp": first_timestamp,
        "last_timestamp": last_timestamp,
        "metrics": {
            key: value.as_dict()
            for key, value in stats.items()
            if value.count
        },
        "missing_counters": missing,
        "notes": [
            "Paging File(_Total) percent usage is pagefile space occupancy, not active disk I/O.",
            "Pages Input/sec and Page Reads/sec count hard-fault page-ins from mapped files or the pagefile; they do not identify the source.",
            "Pages Output/sec and Page Writes/sec are system page-write counters, not proof that the pagefile was written.",
            "CIM Process Private Bytes is commit, not resident RAM; Process Working Set Private is resident private memory.",
            "Process PageFaultsPersec includes soft and hard faults; it is not a disk-I/O counter.",
            "Correlate system page-in rates with process memory and disk activity before attributing paging to the game.",
        ],
    }


def analyze_file(path: Path) -> dict:
    """Read a typeperf/PerfMon CSV without retaining its rows in memory."""
    with path.open("rb") as handle:
        prefix = handle.read(4)

    if prefix.startswith((bytes((255, 254)), bytes((254, 255)))):
        encodings = ("utf-16",)
    elif prefix.startswith(bytes((239, 187, 191))):
        encodings = ("utf-8-sig", "cp1252")
    else:
        encodings = ("utf-8-sig", "cp1252")

    decode_error: UnicodeDecodeError | None = None
    for encoding in encodings:
        try:
            with path.open("r", encoding=encoding, newline="") as stream:
                return _parse_stream(stream)
        except UnicodeDecodeError as error:
            decode_error = error
    if decode_error is not None:
        raise ValueError(f"CSV encoding is not supported: {decode_error}") from decode_error
    raise ValueError("Could not read the CSV")


def _display_value(key: str, value: float | None) -> str:
    if value is None:
        return "—"
    if key.endswith("_bytes"):
        return f"{value / (1024 ** 3):.2f} GiB"
    if key == "available_mib":
        return f"{value:.0f} MiB"
    if key.endswith("_pct"):
        return f"{value:.1f}%"
    if key.endswith("_per_sec"):
        return f"{value:.1f}"
    return f"{value:.2f}"


def render_text(report: dict) -> str:
    lines = [
        "Windows PerfMon memory-pressure summary",
        f"Samples: {report['samples']}",
    ]
    if report["first_timestamp"] or report["last_timestamp"]:
        lines.append(
            f"Time: {report['first_timestamp'] or '?'} -> {report['last_timestamp'] or '?'}"
        )
    lines.append("")
    lines.append(f"{'Metric':30} {'Min':>14} {'Average':>14} {'Max':>14} {'Last':>14}")
    lines.append("-" * 90)

    metrics = report["metrics"]
    for key in _METRIC_ORDER:
        values = metrics.get(key)
        if not values:
            continue
        label = _LABELS[key]
        lines.append(
            f"{label:30} "
            f"{_display_value(key, values['min']):>14} "
            f"{_display_value(key, values['average']):>14} "
            f"{_display_value(key, values['max']):>14} "
            f"{_display_value(key, values['last']):>14}"
        )

    if report["missing_counters"]:
        lines.extend(("", "Missing counters: " + ", ".join(report["missing_counters"])))
    lines.extend(("", "Interpretation notes:"))
    lines.extend(f"- {note}" for note in report["notes"])
    return "\n".join(lines)


def main(argv: list[str] | None = None) -> int:
    counters = (
        "Memory" + BS + "Available MBytes",
        "Memory" + BS + "Committed Bytes",
        "Memory" + BS + "Commit Limit",
        "Memory" + BS + "Pages Input/sec",
        "Memory" + BS + "Page Reads/sec",
        "Memory" + BS + "Pages Output/sec",
        "Memory" + BS + "Page Writes/sec",
        "Paging File(_Total)" + BS + "% Usage",
    )
    example = "typeperf " + " ".join(f'"{BS}{counter}"' for counter in counters)
    example += " -si 1 -sc 900 -f CSV -o memory.csv"
    parser = argparse.ArgumentParser(
        description="Summarize Windows PerfMon CSV counters for system commit and paging activity.",
        epilog="Capture example: " + example,
    )
    parser.add_argument("csv", type=Path, help="typeperf/PerfMon CSV capture")
    parser.add_argument("--json", action="store_true", help="write the structured report as JSON")
    parser.add_argument("--output", type=Path, help="write the report to this file instead of stdout")
    args = parser.parse_args(argv)

    try:
        report = analyze_file(args.csv)
    except (OSError, ValueError) as error:
        print(f"analyze_paging.py: {error}", file=sys.stderr)
        return 2

    output = (
        json.dumps(report, indent=2, sort_keys=True, ensure_ascii=False)
        if args.json
        else render_text(report)
    )
    if args.output:
        try:
            with args.output.open("w", encoding="utf-8", newline="\n") as stream:
                stream.write(output + "\n")
        except OSError as error:
            print(f"analyze_paging.py: {error}", file=sys.stderr)
            return 2
    else:
        sys.stdout.write(output + "\n")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
