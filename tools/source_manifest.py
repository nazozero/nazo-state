#!/usr/bin/env python3
"""Freeze/check the exact reviewed tree. Runtime outputs are excluded."""
import argparse
import hashlib
import json
from pathlib import Path
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[1]
DEFAULT = ROOT / "docs/convergence/source-manifest.json"


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def inputs(output):
    raw = subprocess.check_output(
        ["git", "-C", str(ROOT), "ls-files", "-z", "--cached", "--others", "--exclude-standard"]
    )
    paths = sorted(set(p.decode() for p in raw.split(b"\0") if p))
    # Read the Git mode even on hosts without a POSIX executable bit.
    staged = subprocess.check_output(["git", "-C", str(ROOT), "ls-files", "-z", "--stage"])
    executable = {row.split(b"\t", 1)[1].decode() for row in staged.split(b"\0")
                  if row.startswith(b"100755 ")}
    entries = {}
    for rel in paths:
        p = ROOT / rel
        if p == output:
            continue
        if p.is_symlink():
            raise ValueError(f"symlink is not a frozen source file: {rel}")
        if not p.is_file():
            continue
        entries[rel] = {"sha256": digest(p), "bytes": p.stat().st_size}
        if rel in executable:
            entries[rel]["executable"] = True
    return entries


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("action", choices=["freeze", "check"])
    args = parser.parse_args()
    actual = inputs(DEFAULT)
    if args.action == "freeze":
        data = {"schema": "nazo-final-source-v1",
                "scope": "tracked/new nonignored files; excludes this manifest and runtime outputs",
                "upstream_main": subprocess.check_output(
                    ["git", "-C", str(ROOT), "rev-parse", "refs/remotes/origin/main"],
                    text=True).strip(),
                "physical_research": "3636369e32088c26218d7a77b3178ccda28458dd",
                "convergence_main": "5498d2ee9c779de99644a19342225681ce82d7e4",
                "native_base": "af3f425c13d345e168eddb91dec60ee53baee237",
                "service_base": "fc14d56a134fd7b1e6bc7bfaaa3b002c96fea746",
                "inherited_f9": "0315067ab2db031e88f5e73a81ff8d7a663ae543",
                "files": actual}
        DEFAULT.write_text(json.dumps(data, indent=2, sort_keys=True) + "\n")
        print(json.dumps({"files": len(actual), "manifest_sha256": digest(DEFAULT)}))
        return 0
    expected = json.loads(DEFAULT.read_text())["files"]
    failures = [{"path": p, "expected": expected.get(p), "actual": actual.get(p)}
                for p in sorted(expected.keys() | actual.keys()) if expected.get(p) != actual.get(p)]
    print(json.dumps({"passed": not failures, "files": len(actual), "failures": failures}, indent=2))
    return 1 if failures else 0


if __name__ == "__main__":
    try:
        sys.exit(main())
    except Exception as error:
        print(json.dumps({"passed": False, "error": str(error)}), file=sys.stderr)
        sys.exit(1)
