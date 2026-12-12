"""Replay PR #158 slow-log interleaving and count metadata lookups. No timing."""
import argparse
import os
from pathlib import Path
import subprocess as sp

HERE = Path(__file__).resolve().parent
PR = "1f146de293fc478e190aad1dd33cf4fe2500e68b"
CAP = "bff10726805c2f02301d7baaac30e292d905043c"
GATE = "a27a8ce188d47aff606ff131118cf974ee7b823b"
SERVER = Path("crates/nazo-state-server/src")
DIAG = SERVER / "diagnostics.rs"


def hook(tree):
    p = tree / DIAG
    s = p.read_text(encoding="utf8")
    line = "        let (address, name) = client.slow_identity();"
    assert s.count(line) == 1 and "mod slow_hold;" not in s
    s = s.replace(line, "        #[cfg(test)]\n        slow_hold::before_publish();\n" + line)
    p.write_bytes((s + "\n#[cfg(test)]\npub(crate) mod slow_hold;\n").encode())
    fixture = (HERE / "slow_hold.rs").read_bytes().replace(b"\r\n", b"\n")
    (p.with_suffix("") / "slow_hold.rs").write_bytes(fixture)
    p = tree / SERVER / "commands/metadata.rs"
    s = p.read_text(encoding="utf8")
    line = "pub(crate) fn names() -> &'static [Metadata] {\n"
    assert s.count(line) == 1
    s = s.replace(line, line + "    #[cfg(test)]\n    crate::diagnostics::slow_hold::METADATA.update(|n| n+1);\n")
    p.write_bytes(s.encode())


def replay(root, arm, changes, archive, prepare):
    tree = root / arm
    tree.mkdir()
    sp.run(["tar", "-xf", archive, "-C", tree], check=True)
    for rev in changes:
        patch = sp.check_output(["git", "diff", rev + "^", rev, "--", DIAG.as_posix()])
        sp.run(["git", "apply", "-"], input=patch, cwd=tree, check=True)
    hook(tree)
    for src in (DIAG, SERVER / "commands/metadata.rs", SERVER / "diagnostics/slow_hold.rs"):
        print(arm, src, sp.check_output(["git", "hash-object", "--no-filters", tree / src], text=True).strip())
    if prepare:
        return
    env = dict(os.environ, CARGO_TARGET_DIR=str(root / (arm + "-target")),
               CARGO_PROFILE_TEST_DEBUG="0", CARGO_PROFILE_DEV_DEBUG="0", CARGO_INCREMENTAL="0")
    cmd = ["cargo", "test", "--locked", "-p", "nazo-state-server", "--lib", "--",
           "diagnostics::slow_hold::", "--nocapture", "--test-threads=1"]
    run = sp.run(cmd, cwd=tree, env=env, stdout=sp.PIPE, stderr=sp.STDOUT)
    (root / (arm + ".txt")).write_bytes(run.stdout)
    out = run.stdout.decode(errors="replace")
    for line in out.splitlines():
        if any(s in line for s in ("CONFIG=", "capacity_full", "threshold=", "test result:", "error:")):
            print(arm, line)
    expected = 101 if not changes else 0
    assert run.returncode == expected and "logged SET=64 GET=64 MGET=64 RESET=1" in out
    assert ("LEN_after_SET=[58, 49, 13, 10]" if not changes else "LEN_after_SET=[58, 48, 13, 10]") in out
    assert ("2 passed; 1 failed" if not changes else "3 passed; 0 failed") in out
    for op in ("GET", "MGET", "SET"):
        for threshold in ("-1", "0"):
            calls = 0 if GATE in changes and threshold == "-1" else 64
            assert f"threshold={threshold} command={op} completed=64 metadata_calls={calls}\n" in out.replace("\r", "")


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("new_output_dir", type=Path)
    parser.add_argument("--prepare-only", action="store_true")
    args = parser.parse_args()
    root = args.new_output_dir.resolve()
    root.mkdir()
    os.chdir(sp.check_output(["git", "-C", HERE, "rev-parse", "--show-toplevel"], text=True).strip())
    archive = root / "pr.tar"
    members = sp.check_output(["git", "ls-tree", "--name-only", PR], text=True).splitlines()
    sp.run(["git", "archive", "--output", archive, PR, "--",
            *(m for m in members if m not in ("research", "docs", ".github"))], check=True)
    for arm, revisions in [("pr", []), ("cap", [CAP]), ("cap-gate", [CAP, GATE])]:
        replay(root, arm, revisions, archive, args.prepare_only)
