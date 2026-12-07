"""Compare the disabled A/B hook and a warmed flag read from the two Git trees."""
from pathlib import Path
import os
import platform
import shutil
import subprocess
import tempfile

BASE = "ecbd66eb0b5a7c6684629f2d8950623823d8e61c"
HEAD = "b7433e8375f361e7ee71a5cf27fd69a986f2245e"
HERE = Path(__file__).resolve().parent


def source(ref, name):
    return subprocess.check_output(["git", "show", f"{ref}:crates/larp-gpu/src/{name}.rs"]).decode()


def main():
    env = os.environ.copy()
    env.pop("LARP_AB", None)
    env.pop("LARP_FAST_HEAP_TABLES", None)
    windows = platform.system() == "Windows"
    print(platform.platform(), platform.machine(), flush=True)
    subprocess.run([env.get("RUSTC", "rustc"), "-Vv"], check=True)
    with tempfile.TemporaryDirectory() as work:
        root = Path(work)
        src = root / "src"
        src.mkdir()
        shutil.copy(HERE / "main.rs", src / "main.rs")
        for name, revision in [("base_flags", BASE), ("head_flags", HEAD)]:
            (src / f"{name}.rs").write_text(source(revision, "perf_flags"), encoding="utf-8")
        ab = source(HEAD, "ab")
        manifest = '[package]\nname="measure-ab"\nversion="0.0.0"\nedition="2024"\n[dependencies]\ntracing="=0.1.44"\n'
        if windows:
            manifest += 'windows-sys={version="=0.61.2",features=["Win32_Foundation","Win32_System_Threading"]}\n'
        else:
            # This Win32 process-time query is only used by enabled phases.
            marker = "fn process_cpu_ms() -> f64 {"
            assert ab.count(marker) == 1
            ab = ab.replace(marker, '#[cfg(not(windows))]\nfn process_cpu_ms() -> f64 { unreachable!() }\n#[cfg(windows)]\n' + marker)
        (src / "ab.rs").write_text(ab, encoding="utf-8")
        (root / "Cargo.toml").write_text(manifest, encoding="utf-8")
        (root / "Cargo.lock").write_bytes(subprocess.check_output(["git", "show", HEAD + ":Cargo.lock"]))
        subprocess.run([env.get("CARGO", "cargo"), "run", "--release"], cwd=root, env=env, check=True)
        if windows and "AB_BENCH_COPY" in env:
            target = root / env.get("CARGO_TARGET_DIR", "target")
            shutil.copyfile(target / "release" / "measure-ab.exe", env["AB_BENCH_COPY"])


if __name__ == "__main__":
    main()
