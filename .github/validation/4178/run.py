"""Measure the parent and PR's actual index and snapshot code. Run from the repo root."""
from pathlib import Path
import os
import shutil
import subprocess
import tempfile

BASE = "4cca837568d80d2fc18f9d56168821ad0c1f9eed"
HEAD = "086b819e518f0bc88e593c9abb0ff5089fc5a15e"
FIX = "e8aec6c1c592058b261df126c88065aa531fb908"
HERE = Path(__file__).resolve().parent


def source(ref, path):
    return subprocess.check_output(["git", "show", f"{ref}:crates/larp-gpu/src/{path}"], text=True)


def between(text, start, end):
    begin = text.index(start)
    return text[begin:text.index(end, begin)]


for ref in (BASE, HEAD, FIX):
    draw = source(ref, "draw.rs")
    stage = source(ref, "descriptor/stage.rs")
    host = source(ref, "host.rs")
    hasher = between(stage, "pub(crate) struct KeyHasher", "/// A kept view:")
    aliases = between(host, "pub(crate) type FastHash", "pub(crate) type FastSet")
    support = "mod descriptor { pub mod stage { use std::hash::Hasher; #[derive(Default)]\n" + hasher + "}}\n"
    support += "mod host { " + aliases + "}\n"
    types = between(draw, "struct Picked", "/// Per host view heap:")
    impl = between(draw, "impl Picks {" if ref == BASE else "impl<T> Picks<T> {", "    /// What a look at a slot") + "}\n"
    if ref == BASE:
        replace = "picks.take(slot); picks.put(slot, picked);"
        snapshot = between(draw, "let spans: Vec<(std::sync::Arc<crate::shadow::Shadow>", "        drop(kept);")
    else:
        replace = "picks.update(slot, Some(picked));"
        snapshot = "let spans = picks.published_spans();"
    glue = "fn replace(picks: &mut Picks, slot: u32, picked: Picked) {" + replace + "}\n"
    glue += "fn publish(picks: &mut Picks) {" + snapshot + " assert_eq!(spans.len(), COPIES); std::hint::black_box(spans); }\n"
    expected = 12800 if ref == HEAD else 6400
    glue += f"const EXPECTED_BEFORE_PUBLISH: usize = {expected};\n"
    with tempfile.TemporaryDirectory() as tmp:
        work = Path(tmp)
        shutil.copy(HERE / "measure.rs", work)
        (work / "source.rs").write_text(support + types + impl + glue, encoding="utf-8")
        exe = work / ("probe.exe" if os.name == "nt" else "probe")
        subprocess.run(["rustc", "--edition=2024", "-O", "-A", "dead_code", "-A", "unused_imports",
                        str(work / "measure.rs"), "-o", str(exe)], check=True)
        for _ in range(3):
            print(ref[:8], subprocess.check_output([exe], text=True).strip(), flush=True)
