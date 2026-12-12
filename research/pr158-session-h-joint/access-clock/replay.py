"""Functional controls. The only synthetic input is the access clock."""
import hashlib
import os
from pathlib import Path
import subprocess as sp
import sys

HERE = Path(__file__).resolve().parent
PR = "1f146de293fc478e190aad1dd33cf4fe2500e68b"
FIX = "e139d8c6e11e540a720f1a89882ae04912ccb07d"
SOURCE = "src/byte_memory/access.rs"


def run(root, fixed):
    name = "fixed" if fixed else "pr"
    tree = root / name
    tree.mkdir()
    sp.run(["tar", "-xf", root / "pr.tar", "-C", tree], check=True)
    src = tree / SOURCE
    if fixed:
        assert src.read_bytes() == sp.check_output(["git", "show", FIX + "^:" + SOURCE])
        src.write_bytes(sp.check_output(["git", "show", FIX + ":" + SOURCE]))
    print(name, sp.check_output(["git", "hash-object", "--no-filters", src], text=True).strip())
    key = b"fn seconds() -> u32 {\n"
    data = src.read_bytes()
    assert data.count(key) == 1
    src.write_bytes(data.replace(key, key + b"    #[cfg(test)]\n    if let Some(value)=clock_control::next(){return value;}\n")
                    + b"\n#[cfg(test)]\nmod clock_control;\n")
    module = src.with_suffix("") / "clock_control.rs"
    module.parent.mkdir(exist_ok=True)
    module.write_bytes((HERE / module.name).read_bytes().replace(b"\r\n", b"\n"))
    target = root / (name + "-target")
    env = dict(os.environ, CARGO_TARGET_DIR=str(target), CARGO_PROFILE_TEST_DEBUG="0",
               CARGO_PROFILE_DEV_DEBUG="0", CARGO_INCREMENTAL="0")
    result = sp.run(["cargo", "test", "--locked", "-j5", "-p", "nazo-state", "--lib", "--",
                     "byte_memory::access::clock_control", "--nocapture", "--test-threads=1"],
                    cwd=tree, env=env, stdout=sp.PIPE, stderr=sp.STDOUT)
    (root / (name + ".txt")).write_bytes(result.stdout)
    text = result.stdout.decode(errors="replace")
    for line in text.splitlines():
        if any(key in line for key in ("inspect=[", "overlap at119", "staged=[", "mode=",
                                       "access=[", "test result:", "  left:", " right:")):
            print(line)
    assert result.returncode == (0 if fixed else 101)
    assert ("5 passed; 0 failed" if fixed else "1 passed; 4 failed") in text
    assert text.count("access=[59,60] at119=" + ("6" if fixed else "5")) == 4
    assert ("idle=59 frequency=6" if fixed else "idle=60 frequency=5") in text
    for path in (tree / "Cargo.lock", src, module):
        print(name, path.name, hashlib.sha256(path.read_bytes()).hexdigest())
    for path in target.rglob("nazo_state-*"):
        if path.suffix in ("", ".exe") and path.is_file() and os.access(path, os.X_OK):
            print(name, path.name, hashlib.sha256(path.read_bytes()).hexdigest())


if __name__ == "__main__":
    root = Path(sys.argv[1]).resolve()
    root.mkdir()
    os.chdir(sp.check_output(["git", "-C", HERE, "rev-parse", "--show-toplevel"], text=True).strip())
    sp.run(["git", "archive", "--output", root / "pr.tar", PR, "--", ".", ":(exclude)research",
            ":(exclude)docs", ":(exclude).github"], check=True)
    run(root, False)
    run(root, True)
