import hashlib
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import zipfile

from check_paths import HERE, RELEASE_SHA256, invoke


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
        with zipfile.ZipFile(archive) as zipped:
            script.write_bytes(zipped.read("Larp/bin/launch.ps1"))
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
            output = root / (label + ".txt")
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
            assert f"options.ini: {displayed} frames a second, stream budget {budget}" in console, console
            print(f"PASS {label}: child frame={frame}, banner frame={displayed}, "
                  f"--stream-budget {budget}, observed value={value!r}", flush=True)

        observe_hdr = "$env:PROBE_OVERRIDE = $env:LARP_HDR"
        check("baseline")
        check("inline-hash", "LARP_HDR=1 # HDR", observe_hdr, value="1 # HDR")
        check("inline-semicolon", "LARP_HDR=1 ; HDR", observe_hdr, value="1 ; HDR")
        check("whole-line-comments", "LARP_HDR=1\n  # LARP_HDR=2\n ; LARP_HDR=3", observe_hdr, value="1")
        check("quoted-path", r'PROBE_OVERRIDE="D:\Scenes#1;extra"', value=r"D:\Scenes#1;extra")
        check("ps-option-table", ps_file="$opt['frame_rate']='60'\n$opt['stream_budget']='3000'",
              displayed="60", budget="3000")
        check("env-frame", env_file="LARP_FRAME_RATE=60", frame="60")
        check("ps-frame-after-env", env_file="LARP_FRAME_RATE=60",
              ps_file="$env:LARP_FRAME_RATE='30'", frame="30")


if __name__ == "__main__":
    main(Path(sys.argv[1]))
