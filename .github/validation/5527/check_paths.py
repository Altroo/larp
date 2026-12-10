import hashlib
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import zipfile


HERE = Path(__file__).resolve().parent
RELEASE_SHA256 = "01b9da7003c82354dee938b3edbec9ad6e1632c2f68120f7875560330609f07c"


def extract_launch_files(archive, package):
    with zipfile.ZipFile(archive) as zipped:
        for name in ("bin/configure.ps1", "bin/launch.ps1", "user.example.env"):
            (package / name).write_bytes(zipped.read("Larp/" + name))


def invoke(script, *arguments, **kwargs):
    return subprocess.run(
        ["powershell.exe", "-NoProfile", "-NonInteractive", "-ExecutionPolicy",
         "Bypass", "-File", str(script), *arguments],
        stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
        timeout=30, **kwargs,
    )


def run_case(folder, source, package_name, game_name, selector_encoding, expected_failure, with_override, relative_log):
    package = folder / package_name
    game = folder / game_name
    shutil.copytree(source, package)
    game.mkdir()
    title = game / "game_scarlett_master.exe"
    title.touch()
    decoy_log = None
    if "[1]" in package_name:
        decoy = folder / package_name.replace("[1]", "1")
        (decoy / "logs").mkdir(parents=True)
        decoy_log = decoy / "logs/play.log"
        decoy_log.write_bytes(b"neighbor")
    selector = package / "game-dir.txt"
    if selector_encoding:
        raw = str(game).encode(selector_encoding)
        selector.write_bytes(raw)
        if folder.name == "ansi-selector":
            lossy = Path(raw.decode("utf-8", "replace"))
            if lossy != game:
                lossy.mkdir()
                (lossy / title.name).touch()
    else:
        result = invoke(package / "bin/configure.ps1", "-GameDir", str(game))
        if result.returncode:
            if expected_failure == "configure" and b"no game_scarlett_master.exe" in result.stdout:
                print("reproduced: configure rejected the existing title")
                return
            raise RuntimeError(result.stdout.decode("ascii", "backslashreplace"))
        assert selector.read_text("utf-8-sig").strip() == str(game)
        if folder.parent.name == "patched":
            assert selector.read_bytes().splitlines()[0] == str(game).encode("utf-8")

    (package / "options.ini").write_text("frame_rate=40\nstream_budget=1729\n", "ascii")
    log_name = "custom.log" if with_override else "play.log"
    log_file = package / "logs" / log_name
    log_file.parent.mkdir()
    if with_override:
        log_file.write_bytes(b"old log")
        log_setting = "'logs\\custom.log'" if relative_log else "Join-Path $logs 'custom.log'"
        bin_setting = "$bin = '.\\bin'\n" if relative_log else ""
        (package / "user.ps1").write_text(
            f"$env:PROBE_OVERRIDE = 'yes'\n$log = {log_setting}\n{bin_setting}", "ascii")
    result_file = folder / "result.txt"
    stream_check = with_override and relative_log and "[1]" in package_name
    locked_log = folder.name == "locked-log"
    result = invoke(package / "bin/launch.ps1", "-SeriesS", env={
        **os.environ, "PROBE_OVERRIDE": "", "PROBE_RESULT": str(result_file),
        "PROBE_LIVE_LOG": str(log_file) if stream_check else "",
        "PROBE_LOCK_LOG": str(log_file) if locked_log else "",
    })
    if locked_log:
        assert result.returncode != 0 and b"GetResult" in result.stdout, result.stdout
        assert result_file.exists()
        print("passed: surfaced a failed log write with the child still producing output")
        return
    if result.returncode != (23 if stream_check else 0):
        messages = {"game-dir": b"no game at", "package": b"no game-dir.txt"}
        if expected_failure in messages and messages[expected_failure] in result.stdout:
            assert not result_file.exists()
            print(f"reproduced: launcher rejected the existing {expected_failure} path")
            return
        raise RuntimeError(result.stdout.decode("ascii", "backslashreplace"))
    if expected_failure:
        raise AssertionError("expected stock package to fail at " + expected_failure)
    expected = [
        "run", str(title), "--execute", "--console", "series-s", "--stream-budget", "1729",
        "--", "-skipToIIS", str(package), "40", str(package / "cache"), str(package / "data"),
        "yes" if with_override else "",
    ]
    observed = result_file.read_text("utf-8-sig").splitlines()
    assert observed == expected, (observed, expected)
    for name in ("cache", "data"):
        assert (package / name).is_dir()
    extra = ("水" * 65536 + "\r\n").encode() if stream_check else b""
    tail = b"replacement output\r\n" if stream_check else b""
    assert log_file.read_bytes() == b"stdout marker\r\n" + extra + b"stderr marker\r\n" + extra + tail
    assert not Path(str(log_file) + ".err").exists()
    if decoy_log:
        assert decoy_log.read_bytes() == b"neighbor"
    print("passed: exact child arguments, settings, working directory, cache, data and log")


def main(archive):
    assert hashlib.sha256(archive.read_bytes()).hexdigest() == RELEASE_SHA256
    version, encoding = subprocess.check_output(
        ["powershell.exe", "-NoProfile", "-Command",
         "$PSVersionTable.PSVersion.ToString(); [Text.Encoding]::Default.CodePage"],
        text=True,
    ).splitlines()
    codepage = int(encoding)
    assert version.startswith("5.1."), version
    print(f"Windows PowerShell {version}, system ANSI code page {codepage}", flush=True)
    with tempfile.TemporaryDirectory() as directory:
        # PowerShell expands the runner's 8.3 temp-directory alias in PSScriptRoot.
        root = Path(directory).resolve()
        source = root / "source"
        binary_dir = source / "bin"
        binary_dir.mkdir(parents=True)
        extract_launch_files(archive, source)
        csc = Path(os.environ["WINDIR"]) / "Microsoft.NET/Framework64/v4.0.30319/csc.exe"
        subprocess.run([csc, "/nologo", "/out:" + str(binary_dir / "larp.exe"),
                        HERE / "LauncherProbe.cs"], check=True)

        cases = [
            ("plain", "Larp folder", "Game folder", None, None),
            ("unicode-configure", "Larp folder", "遊戲 é", None, None),
            ("unicode-bomless", "Larp folder", "遊戲 é", "utf-8", "game-dir" if codepage != 65001 else None),
            ("ansi-selector", "Larp folder", "Game café", "mbcs", None),
            ("utf16-selector", "Larp folder", "遊戲 é", "utf-16", None),
            ("game-brackets-configure", "Larp folder", "Game [1]", None, "configure"),
            ("game-brackets-launch", "Larp folder", "Game [1]", "utf-8", "game-dir"),
            ("package-brackets", "Larp [1]", "Game folder", "utf-8", "package"),
        ]
        if codepage == 1252:
            # These ANSI bytes are also valid UTF-8. Only the ANSI folder has a title.
            ambiguous = "Game " + "é".encode("utf-8").decode("cp1252")
            cases.append(("ansi-valid-utf8", "Larp folder", ambiguous, "mbcs", None))
        for stage in ("stock", "patched"):
            if stage == "patched":
                subprocess.run(["git", "apply", "--no-index", HERE / "literal-launcher-paths.patch"],
                               cwd=source, check=True)
                cases.append(("both-brackets-configure", "Larp [1]", "遊戲 [1]", None, None))
                cases.append(("locked-log", "Larp folder", "Game folder", None, None))
            for label, package_name, game_name, selector_encoding, failure in cases:
                folder = root / stage / label
                folder.mkdir(parents=True)
                print(f"{stage} {label}", flush=True)
                run_case(folder, source, package_name, game_name, selector_encoding,
                         failure if stage == "stock" else None, with_override=label != "package-brackets",
                         relative_log=label in ("plain", "both-brackets-configure"))


if __name__ == "__main__":
    main(Path(sys.argv[1]))
