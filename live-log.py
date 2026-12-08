"""Synthetic two-stream writer and independent ZIP reader for a live Windows CLI check."""
import os
import sys
import time
import zipfile
from collections import Counter
from pathlib import Path


def write_logs():
    root = Path(os.environ["LARP_LOG_FIXTURE"])
    print("live-stdout", flush=True)
    print("live-stderr C:\\Users\\" + os.environ["USERNAME"] + "\\example", file=sys.stderr, flush=True)
    (root / "ready").touch()
    deadline = time.monotonic() + 90
    while not (root / "finish").exists():
        if time.monotonic() >= deadline:
            raise TimeoutError("launcher did not finish the live capture")
        time.sleep(0.05)


def verify(path, stage, variant):
    with zipfile.ZipFile(path) as archive:
        assert archive.testzip() is None
        entries = [(entry.filename, archive.read(entry).decode("utf-8")) for entry in archive.infolist()]
    stdout = "live-stdout"
    stderr = r"live-stderr C:\Users\<user>\example"
    expected = [("logs/play.log", (stdout, stderr) if stage == "merged" else (stdout,))]
    if stage != "merged" and variant == "pr":
        expected.append(("logs/play.log.err", (stderr,)))
        if stage == "both":
            expected.append(("logs/play.log.err", ("secondary-stderr",)))
    observed = [(name, tuple(data.splitlines())) for name, data in entries]
    assert Counter(observed) == Counter(expected), (stage, variant, observed, expected)
    print(f"{variant} {stage}: {observed}", flush=True)


if sys.argv[1] == "write":
    write_logs()
else:
    verify(*sys.argv[2:])
