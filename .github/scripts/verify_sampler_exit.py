import csv
import errno
import json
import subprocess
import sys
import tempfile
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0, str(Path.cwd() / "tools" / "measure"))
import sample_memory_linux as sampler


def verify(mode, directory):
    output = directory / "capture.csv"
    summary = directory / "capture.summary.json"
    kernel_errors = []
    status_reads = 0
    read_text = Path.read_text
    with subprocess.Popen(["cat"], stdin=subprocess.PIPE, stdout=subprocess.DEVNULL) as child:
        status = Path("/proc") / str(child.pid) / "status"

        def read_at_exit(path, *args, **kwargs):
            nonlocal status_reads
            if path == status:
                status_reads += 1
                if status_reads == 2:
                    # Hold the real procfs fd while our child exits and is reaped.
                    with path.open(*args, **kwargs) as stream:
                        child.stdin.close()
                        child.wait(timeout=5)
                        try:
                            return stream.read()
                        except ProcessLookupError as exc:
                            kernel_errors.append(exc.errno)
                            raise
            return read_text(path, *args, **kwargs)

        try:
            with patch.object(Path, "read_text", read_at_exit):
                try:
                    code = sampler.main([
                        "--pid", str(child.pid), "--output", str(output),
                        "--duration-sec", "30", "--interval-sec", "0.01",
                    ])
                except SystemExit as exc:
                    code = exc.code
        finally:
            if child.poll() is None:
                child.stdin.close()
                child.wait(timeout=5)

    with output.open(newline="") as stream:
        rows = list(csv.DictReader(stream))
    assert status_reads == 2 and kernel_errors == [errno.ESRCH], (status_reads, kernel_errors)
    assert len(rows) == 1 and rows[0]["pid"] == str(child.pid), rows
    assert int(rows[0]["process_rss_bytes"]) >= 0
    if mode == "baseline":
        assert code == 2 and not summary.exists(), code
        print("PR head: kernel ESRCH, exit 2, one CSV row, missing summary")
        return
    data = json.loads(summary.read_text())
    assert code == 0 and data["samples"] == 1 and data["pid"] == child.pid, data
    assert data["stop_reason"] == "process_exited" and data["process_exited"] is True, data
    if mode == "stacked":
        assert rows[0]["process_threads"] == "1", rows[0]["process_threads"]
    print(f"{mode}: kernel ESRCH, exit 0, one CSV row, summary process_exited, threads={rows[0]['process_threads']!r}")


if __name__ == "__main__":
    mode, = sys.argv[1:]
    assert mode in ("baseline", "patched", "stacked")
    with tempfile.TemporaryDirectory() as tmp:
        verify(mode, Path(tmp))
