"""Measure the implementation at two exact revisions. Run on a native Windows D3D12 runner."""
import os
import re
from pathlib import Path
import subprocess
import sys
import tempfile

def run(args, cwd=None, env=None):
    subprocess.run(args, cwd=cwd, env=env, check=True)

shadow_setup = """
#[cfg(test)]
pub(crate) fn register_ia_probe_buffer(buffer: ID3D12Resource, address: u64, length: u64) {
    register(address as usize, address, length);
    let shadow = Arc::new(Shadow::pieces(buffer, address, length));
    buffers_mut().get_mut(&(address, address as usize)).unwrap().shadow = Some(shadow);
}
"""

def measure(root, path, revision, variant):
    run(["git", "worktree", "add", "--detach", str(path), revision], root)
    gpu = path / "crates/larp-gpu/src"
    source = gpu / "draw.rs"
    code = source.read_text(encoding="utf-8")
    # Each observer runs only after the genuine D3D12 COM call returns.
    for needle, slot in [("l.IASetVertexBuffers(0, Some(&views[..count]));", 0),
                         ("unsafe { l.IASetIndexBuffer(Some(&view)) };", 1)]:
        assert code.count(needle) == 1, needle
        code = code.replace(needle, f"{needle}\n                    #[cfg(test)] ia_probe::emitted({slot});")
    source.write_text(code + '\n#[cfg(test)]\n#[path = "ia_probe.rs"]\nmod ia_probe;\n', encoding="utf-8")
    (gpu / "ia_probe.rs").write_bytes((Path(__file__).parent / "ia-probe.rs").read_bytes())
    with (gpu / "shadow.rs").open("a", encoding="utf-8") as f:
        f.write(shadow_setup)
    env = dict(os.environ, IA_MEASURE_VARIANT=variant, CARGO_TARGET_DIR=str(root / "target"))
    assert subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=path, text=True).strip() == revision
    command = ["cargo", "test", "--locked", "-p", "larp-gpu", "--lib", "draw::ia_probe::recorded_ia_calls", "--",
               "--exact", "--nocapture", "--test-threads=1"]
    result = subprocess.run(command, cwd=path, env=env, stdout=subprocess.PIPE, text=True)
    print(result.stdout, flush=True)
    result.check_returncode()
    if ("1 passed; 0 failed" not in result.stdout or result.stdout.count("IA_MEASURE ") != 10
            or "64 no-slot nonindexed mesh-shaped inputs" not in result.stdout):
        raise RuntimeError("missing measured cases or test result")
    return int(re.search(r"IA_MEASURE State size=(\d+) bytes", result.stdout).group(1))

if __name__ == "__main__":
    root = Path.cwd()
    # The CI checkout is disposable. Keep both worktrees and their logs until the job ends.
    parent = Path(tempfile.mkdtemp(prefix="larp-ia-"))
    sizes = {}
    for variant, revision in zip(("parent", "pr"), sys.argv[1:], strict=True):
        print(f"Measuring {variant} {revision}", flush=True)
        sizes[variant] = measure(root, parent / variant, revision, variant)
    print(f"State bytes: {sizes}, delta={sizes['pr'] - sizes['parent']}", flush=True)
