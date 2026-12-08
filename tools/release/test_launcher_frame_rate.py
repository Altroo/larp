"""Run with python tools/release/test_launcher_frame_rate.py and PowerShell on PATH."""

import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest


PACKAGE = Path(__file__).resolve().parents[2] / "packaging" / "Larp"
CAPTURE = """
$ErrorActionPreference = 'Stop'
function Start-Process {
    if (Test-Path Env:LARP_FRAME_RATE) {
        [Console]::WriteLine('FRAME_RATE=' + $env:LARP_FRAME_RATE)
    } else {
        [Console]::WriteLine('FRAME_RATE=<unset>')
    }
    exit 0
}
& ./bin/launch.ps1
"""


class LauncherFrameRateTests(unittest.TestCase):
    def test_frame_rate_at_process_start(self):
        shell = shutil.which("powershell") or shutil.which("pwsh")
        self.assertIsNotNone(shell, "Install Windows PowerShell or pwsh to run this test")
        flags = ["-NoProfile", "-NonInteractive"]
        if os.name == "nt":
            flags.extend(["-ExecutionPolicy", "RemoteSigned"])
        stock_options = (PACKAGE / "options.ini").read_text(encoding="utf-8-sig")
        cases = [
            ("no options file", None, "<unset>"),
            ("missing key", "stream_budget = default", "<unset>"),
            ("commented", ";frame_rate = 60", "<unset>"),
            ("default", "frame_rate = default", "<unset>"),
            ("15 FPS", "frame_rate = 15", "15"),
            ("20 FPS", "frame_rate = 20", "20"),
            ("25 FPS", "frame_rate = 25", "25"),
            ("30 FPS", "frame_rate = 30", "30"),
            ("40 FPS", "frame_rate = 40", "40"),
            ("stock 60 FPS", stock_options, "60"),
            ("unsupported FPS", "frame_rate = 45", None),
        ]
        for label, options, expected in cases:
            with self.subTest(label=label), tempfile.TemporaryDirectory() as temp:
                folder = Path(temp)
                (folder / "bin").mkdir()
                shutil.copyfile(PACKAGE / "bin" / "launch.ps1", folder / "bin" / "launch.ps1")
                (folder / "game-dir.txt").write_text(str(folder), encoding="utf-8-sig")
                (folder / "game_scarlett_master.exe").touch()
                if options is not None:
                    (folder / "options.ini").write_text(options, encoding="utf-8-sig")
                result = subprocess.run(
                    [shell, *flags, "-Command", CAPTURE],
                    cwd=folder,
                    env={**os.environ, "LARP_FRAME_RATE": "144"},
                    stdout=subprocess.PIPE,
                    stderr=subprocess.STDOUT,
                    encoding="utf-8",
                    errors="replace",
                    timeout=30,
                )
                captured = [s for s in result.stdout.splitlines() if s.startswith("FRAME_RATE=")]
                if expected is None:
                    self.assertNotEqual(result.returncode, 0, result.stdout)
                    self.assertEqual(captured, [])
                    self.assertIn("frame_rate is", result.stdout)
                else:
                    self.assertEqual(result.returncode, 0, result.stdout)
                    self.assertEqual(captured, ["FRAME_RATE=" + expected])


if __name__ == "__main__":
    unittest.main()
