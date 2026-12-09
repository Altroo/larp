"""Exercise the Windows package's diagnostic collector under Windows PowerShell 5.1."""
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest
from zipfile import ZipFile


ROOT = Path(__file__).resolve().parents[2]
STUB = """
using System;
using System.IO;

class Collector {
    static int Main(string[] args) {
        if (args.Length != 1 || args[0] != "zip-logs") return 2;
        Console.Error.WriteLine("native collector diagnostic");
        Console.OutputEncoding = new System.Text.UTF8Encoding(false);
        Console.WriteLine("Logs zipped (1 KB): " + Path.GetFullPath("report.zip"));
        return File.Exists("simulate-failure") ? 17 : 0;
    }
}
"""


@unittest.skipUnless(os.name == "nt", "requires Windows PowerShell")
class CollectorTests(unittest.TestCase):
    def test_stderr_and_exit_code(self):
        with tempfile.TemporaryDirectory(prefix="Larp Tëst ") as folder:
            root = Path(folder)
            (root / "bin").mkdir()
            for name in ("collect-logs.cmd", "collect-logs.ps1"):
                shutil.copyfile(ROOT / name, root / name)
            (root / "fixture.cs").write_text(STUB, encoding="ascii")
            subprocess.run(
                ["powershell.exe", "-NoProfile", "-NonInteractive", "-Command",
                 "Add-Type -Path .\\fixture.cs -OutputAssembly .\\bin\\larp.exe "
                 "-OutputType ConsoleApplication -ErrorAction Stop"],
                cwd=root, check=True,
            )

            for exit_code in (0, 17):
                with self.subTest(exit_code=exit_code):
                    if exit_code:
                        (root / "simulate-failure").touch()
                    with ZipFile(root / "report.zip", "w") as archive:
                        archive.writestr("play.log", "fixture log")
                    result = subprocess.run(
                        ["cmd.exe", "/d", "/c", "collect-logs.cmd"], cwd=root,
                        input=b"\r\n", stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                        timeout=45,
                    )
                    self.assertIn(b"native collector diagnostic", result.stdout)
                    self.assertEqual(result.returncode, int(bool(exit_code)), result.stdout)
                    if exit_code:
                        self.assertIn(b"exit code 17", result.stdout)
                    with ZipFile(root / "report.zip") as archive:
                        self.assertEqual(archive.read("play.log"), b"fixture log")
                        self.assertEqual("system-info.txt" in archive.namelist(), exit_code == 0)


if __name__ == "__main__":
    unittest.main()
