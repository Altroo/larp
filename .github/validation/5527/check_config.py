import hashlib
import os
from pathlib import Path
import subprocess
import sys
import tempfile

from check_paths import HERE, RELEASE_SHA256, extract_launch_files, invoke


def main(archive):
    digest = hashlib.sha256(archive.read_bytes()).hexdigest()
    assert digest == RELEASE_SHA256, digest
    version = subprocess.check_output(
        ["powershell.exe", "-NoProfile", "-Command", "$PSVersionTable.PSVersion.ToString()"],
        text=True,
    ).strip()
    assert version.startswith("5.1."), version
    print(f"Windows PowerShell {version}, archive SHA-256 {digest}", flush=True)

    with tempfile.TemporaryDirectory() as temp:
        root = Path(temp).resolve()
        package = root / "Larp"
        binary = package / "bin"
        binary.mkdir(parents=True)
        script = binary / "launch.ps1"
        extract_launch_files(archive, package)
        compiler = Path(os.environ["WINDIR"]) / "Microsoft.NET/Framework64/v4.0.30319/csc.exe"
        subprocess.run([compiler, "/nologo", "/out:" + str(binary / "larp.exe"),
                        HERE / "LauncherProbe.cs"], check=True)

        title = root / "Game folder" / "game_scarlett_master.exe"
        title.parent.mkdir()
        title.touch()
        (package / "game-dir.txt").write_text(str(title.parent) + "\n", encoding="utf-8-sig")
        (package / "options.ini").write_text("frame_rate=40\nstream_budget=1729\n", encoding="ascii")

        def check(label, env_file="", ps_file="", frame="40", displayed="40", budget="1729", value=""):
            for name, content in (("user.env", env_file), ("user.ps1", ps_file)):
                file = package / name
                if content:
                    file.write_text(content + "\n", encoding="ascii")
                else:
                    file.unlink(missing_ok=True)
            output = root / (stage + "-" + label + ".txt")
            run = invoke(script, "-SeriesS", env={
                **os.environ, "PROBE_RESULT": str(output), "PROBE_OVERRIDE": "",
                "PROBE_LIVE_LOG": "", "PROBE_LOCK_LOG": "",
            })
            console = run.stdout.decode("ascii", errors="backslashreplace")
            assert run.returncode == 0 and output.exists(), console
            expected = ["run", str(title), "--execute", "--console", "series-s", "--stream-budget",
                        budget, "--", "-skipToIIS", str(package), frame,
                        str(package / "cache"), str(package / "data"), value]
            observed = output.read_text(encoding="utf-8-sig").splitlines()
            assert observed == expected, (label, observed, expected)
            banner = f"{displayed} frames a second" if displayed else "frame rate unset"
            assert f"options.ini: {banner}, stream budget {budget}" in console, console
            print(f"PASS {stage}/{label}: child frame={frame}, banner frame={displayed}, "
                  f"--stream-budget {budget}, observed value={value!r}", flush=True)

        observe_hdr = "$env:PROBE_OVERRIDE = $env:LARP_HDR"
        for stage in ("stock", "patched"):
            patched = stage == "patched"
            if patched:
                subprocess.run(["git", "apply", "--no-index", HERE / "literal-launcher-paths.patch"],
                               cwd=package, check=True)
            check("baseline")
            check("inline-hash", "LARP_HDR=1 # HDR", observe_hdr, value="1 # HDR")
            check("inline-semicolon", "LARP_HDR=1 ; HDR", observe_hdr, value="1 ; HDR")
            check("whole-line-comments", "LARP_HDR=1\n  # LARP_HDR=2\n ; LARP_HDR=3", observe_hdr, value="1")
            check("quoted-path", r'PROBE_OVERRIDE="D:\Scenes#1;extra"', value=r"D:\Scenes#1;extra")
            check("ps-option-table", ps_file="$opt['frame_rate']='60'\n$opt['stream_budget']='3000'",
                  frame="60" if patched else "40", displayed="60", budget="3000")
            check("env-frame", env_file="LARP_FRAME_RATE=60", frame="60", displayed="60" if patched else "40")
            check("ps-frame-after-env", env_file="LARP_FRAME_RATE=60", ps_file="$env:LARP_FRAME_RATE='30'",
                  frame="30", displayed="30" if patched else "40")
            if patched:
                check("opt-after-env", "LARP_FRAME_RATE=60", "$opt['frame_rate']=40")
                check("direct-after-opt", ps_file="$opt['frame_rate']='60'\n$env:LARP_FRAME_RATE='30'",
                      frame="30", displayed="30")
                check("invalid-opt", "LARP_FRAME_RATE=60", "$opt['frame_rate']='45'", frame="60", displayed="60")
                check("cleared-env", env_file="LARP_FRAME_RATE=", frame="", displayed="")
                check("cleared-ps", ps_file="$opt['frame_rate']='60'\nRemove-Item Env:LARP_FRAME_RATE",
                      frame="", displayed="")


if __name__ == "__main__":
    main(Path(sys.argv[1]))
