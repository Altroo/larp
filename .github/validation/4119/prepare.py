"""Build the published queue workload against pinned PR and base sources."""
import hashlib
import subprocess
import sys
from pathlib import Path
from zipfile import ZipFile


BASE = "cf400d3dbeef3a510c3342dcc96fcda33a976cf2"
HEAD = "5b9448d62f6f8b40cd10031d75473f7ba22a57de"
ZIP_DIGEST = "98db2b4cc985bdbbedd04c2595b3f557fda146113d92cecff864fb6d3db5b71b"


def host_lines(revision):
    return subprocess.check_output(
        ["git", "show", revision + ":crates/larp-gpu/src/host.rs"], text=True
    ).splitlines(keepends=True)


def require_digest(data, expected):
    actual = hashlib.sha256(data).hexdigest()
    if actual != expected:
        raise ValueError(f"Source digest changed: {actual} (expected {expected})")


def prepare(archive):
    require_digest(archive.read_bytes(), ZIP_DIGEST)
    with ZipFile(archive) as bundle:
        driver = bundle.read("driver.rs")
        moving = bundle.read("allocator.rs").decode().replace("#[cfg(move_realloc)]\n", "")

    # These are the same slices used by run.py in the published benchmark.
    head = "".join(host_lines(HEAD)[1645:2010])
    base = "{\n" + "".join(host_lines(BASE)[1706:1718]).replace("RETIRED_QUEUED", "queued") + "}\n"
    require_digest(head.encode(), "a303bf0e69726526dfb8d0fa08c4b6d4b3cfcd44e9edddca15775347be05c988")
    require_digest(base.encode(), "a90cac1a35af1969c1d028cd57c296d0954d3aeb979d761bc412cc48a79344c4")

    allocators = {
        "system": "",
        "mimalloc": "#[global_allocator]\nstatic HEAP: mimalloc::MiMalloc = mimalloc::MiMalloc;\n",
        "moving": moving,
    }
    for name, allocator in allocators.items():
        example = Path("apps/larp/examples") / ("retirement_" + name)
        example.mkdir(parents=True, exist_ok=False)
        (example / "main.rs").write_bytes(driver)
        for filename, text in [("base.rs", base), ("head.rs", head), ("allocator.rs", allocator)]:
            (example / filename).write_bytes(text.encode())


if __name__ == "__main__":
    prepare(Path(sys.argv[1]))
