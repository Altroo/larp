import os
from pathlib import Path
import subprocess
import tempfile
import statistics

path = "crates/larp-hle/src/modules/files.rs"
parent = "e668060def2ac3e33fa8fec0478171307ac75626"
candidate = "d09073264cd3012a90ae3d7b93950deff7b20431"
smoke = "use std::{fs, path::Path};\nuse std::os::windows::ffi::OsStrExt;\n#[link(name = \"kernel32\")]\nunsafe extern \"system\" { fn GetFileAttributesW(path: *const u16) -> u32; }\nfn main() {\n    let arg = std::env::args_os().nth(1).unwrap();\n    let root = fs::canonicalize(Path::new(&arg)).unwrap();\n    let wide: Vec<u16> = root.as_os_str().encode_wide().collect();\n    assert!(wide.starts_with(&VERBATIM));\n    let tail: Vec<u16> = \"/data/map.bin\".encode_utf16().collect();\n    let translated = rewrite_with_root(&wide, false, &tail);\n    assert_eq!(translated.last(), Some(&0));\n    // SAFETY: translated is NUL-terminated and lives through the call.\n    let attrs = unsafe { GetFileAttributesW(translated.as_ptr()) };\n    println!(\"{attrs}\");\n}\n"
benchmark = "\nuse std::hint::black_box;\nuse std::time::Instant;\nfn main() {\n    let tests = [\n        (\"plain local\", r\"C:\\Games\\Title\", r\"\\data\\map.bin\"),\n        (\"prefixed local\", r\"\\\\?\\C:\\Games\\Title\", r\"\\data\\map.bin\"),\n        (\"mixed prefixed local\", r\"\\\\?\\C:\\Games\\Title\", \"/data/map.bin\"),\n        (\"mixed prefixed UNC\", r\"\\\\?\\UNC\\server\\share\\Title\", \"/data/map.bin\"),\n    ];\n    for (name, root, tail) in tests {\n        let root: Vec<u16> = root.encode_utf16().collect();\n        let tail: Vec<u16> = tail.encode_utf16().collect();\n        let start = Instant::now();\n        for _ in 0..1_000_000 {\n            black_box(rewrite_with_root(black_box(&root), black_box(false), black_box(&tail)));\n        }\n        println!(\"{} {}\", name, start.elapsed().as_nanos());\n    }\n}\n"
with tempfile.TemporaryDirectory() as temp:
    root = Path(temp)
    (root / "data").mkdir()
    (root / "data" / "map.bin").write_bytes(b"example")
    for version, rev in [("parent", parent), ("patch", candidate)]:
        source = subprocess.check_output(["git", "show", f"{rev}:{path}"], text=True, encoding="utf-8")
        helper = source[source.index("const SEPARATORS:"):source.index("/// The host path, NUL-terminated, for")]
        for name, driver in [("smoke", smoke), ("bench", benchmark)]:
            rust = root / f"{name}_{version}.rs"
            exe = rust.with_suffix(".exe")
            rust.write_text(helper + "\n" + driver, encoding="utf-8")
            subprocess.run(["rustc", "--edition=2024", "-O", str(rust), "-o", str(exe)], check=True)
        attrs = int(subprocess.check_output([str(root / f"smoke_{version}.exe"), str(root)], text=True))
        print(f"{version} GetFileAttributesW result: {attrs}", flush=True)
        if (attrs == 0xFFFFFFFF) != (version == "parent"):
            raise SystemExit(f"unexpected result for {version}")

    times = {}
    for i in range(8):
        versions = ["parent", "patch"] if i % 2 == 0 else ["patch", "parent"]
        for version in versions:
            output = subprocess.check_output([str(root / f"bench_{version}.exe")], text=True)
            if i > 0:
                for row in output.splitlines():
                    case, ns = row.rsplit(" ", 1)
                    times.setdefault((version, case), []).append(float(ns)/1_000_000)
    for (version, case), values in times.items():
        print(f"{version} {case}: {statistics.median(values):.2f} ns/op median (7 runs)")
