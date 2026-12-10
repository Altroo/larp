"""Collect the four paired queue cases twice per Windows release allocator."""
import csv
import io
import math
import os
import statistics
import subprocess
from pathlib import Path


CASES = ("tail_full", "tail_spare", "prefix_base", "prefix_head")


def collect(allocator, repeat, results):
    binary = Path("target/release/examples") / ("retirement_" + allocator + ".exe")
    output = subprocess.check_output([binary])
    (results / f"{allocator}-{repeat}.csv").write_bytes(output)
    rows = list(csv.DictReader(io.StringIO(output.decode("ascii"))))
    pairs = [(int(row["pair"]), row["case"]) for row in rows]
    expected = {(pair, case) for pair in range(1, 52) for case in CASES}
    if len(pairs) != len(expected) or set(pairs) != expected:
        raise ValueError(f"Incomplete or duplicated pairs for {allocator}-{repeat}")
    for row in rows:
        case = row["case"]
        moved = row["storage_moved"]
        if case.startswith("prefix_"):
            assert moved == ""
        elif case == "tail_spare":
            assert moved == "no"
        elif allocator == "moving":
            assert moved == "yes"
        else:
            assert moved in ("yes", "no")
        assert int(row["hold_ns"]) <= int(row["wall_ns"])
    return rows


def main():
    results = Path("results")
    results.mkdir()
    allocators = ("system", "mimalloc", "moving")
    samples = {name: [] for name in allocators}
    for repeat, order in [(1, allocators), (2, reversed(allocators))]:
        for name in order:
            samples[name].extend(collect(name, repeat, results))

    with (results / "summary.csv").open("w", encoding="utf-8", newline="") as f:
        writer = csv.writer(f)
        writer.writerow(["allocator", "case", "n", "relocated", "hold_p50_us", "hold_p95_us", "wall_p50_us", "wall_p95_us"])
        for name in allocators:
            for case in CASES:
                group = [row for row in samples[name] if row["case"] == case]
                moved = sum(row["storage_moved"] == "yes" for row in group) if case.startswith("tail_") else ""
                row = [name, case, len(group), moved]
                for field in ("hold_ns", "wall_ns"):
                    times = sorted(int(sample[field]) / 1000 for sample in group)
                    row.extend([f"{statistics.median(times):.3f}", f"{times[math.ceil(0.95 * len(times)) - 1]:.3f}"])
                writer.writerow(row)
    table = (results / "summary.csv").read_text()
    print(table)
    if "GITHUB_STEP_SUMMARY" in os.environ:
        with open(os.environ["GITHUB_STEP_SUMMARY"], "a", encoding="utf-8") as f:
            f.write("\n```csv\n" + table + "```\n")


if __name__ == "__main__":
    main()
