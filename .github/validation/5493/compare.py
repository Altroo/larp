"""Run two console-attached writers from one temporary Windows package."""
import shutil
import subprocess
import sys
import tempfile
import time
from pathlib import Path


def run(example, variant):
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        exe = root / "bin" / "larp.exe"
        exe.parent.mkdir()
        shutil.copyfile(example, exe)
        log = root / "logs" / "play.log"
        flags = subprocess.CREATE_NEW_CONSOLE
        first = subprocess.Popen([exe, "first", root], creationflags=flags)
        try:
            deadline = time.monotonic() + 30
            while not (root / "ready").exists():
                if first.poll() is not None or time.monotonic() >= deadline:
                    raise AssertionError("The first console process did not start logging")
                time.sleep(0.025)
            assert log.read_bytes() == b"first launch\n"
            subprocess.run([exe, "second", root], creationflags=flags, check=True, timeout=20)
            (root / "finish").touch()
            assert first.wait(timeout=10) == 0
            contents = log.read_bytes()
            print(variant, repr(contents), flush=True)
            if variant == "original":
                assert contents == b"second\n" + b"\x00" * 6 + b"first exit\n"
            elif variant == "candidate":
                assert contents == b"first launch\nfirst exit\n"
            else:
                raise ValueError(variant)
            subprocess.run([exe, "second", root], creationflags=flags, check=True, timeout=20)
            assert log.read_bytes() == b"second\n"
        finally:
            if first.poll() is None:
                first.kill()
                first.wait(timeout=10)


if __name__ == "__main__":
    run(Path(sys.argv[1]), sys.argv[2])
