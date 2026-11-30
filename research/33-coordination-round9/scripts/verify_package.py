#!/usr/bin/env python3
"""Verify the sealed Git artifact inventory and, optionally, original local ELFs."""
import argparse
import hashlib
import json
from pathlib import Path, PurePosixPath

HERE = Path(__file__).resolve().parents[1]
REPO = HERE.parents[1]


def sha(path):
    h = hashlib.sha256()
    with path.open("rb") as f:
        for block in iter(lambda: f.read(1024 * 1024), b""):
            h.update(block)
    return h.hexdigest()


parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("--binary-dir", type=Path)
args = parser.parse_args()
manifest = json.loads((HERE / "audit/FINAL_INTEGRITY.json").read_text())
paths = set()
for row in manifest["files"]:
    relative = PurePosixPath(row["path"])
    assert not relative.is_absolute() and ".." not in relative.parts
    assert row["path"] not in paths
    paths.add(row["path"])
    path = REPO / relative
    assert path.is_file() and not path.is_symlink(), str(path)
    assert path.stat().st_size == row["bytes"] and sha(path) == row["sha256"], str(path)
frozen = json.loads((HERE / "validation/FROZEN.json").read_text())
for path, expected in frozen["inputs"].items():
    assert sha(REPO / path) == expected, path
binaries = []
if args.binary_dir:
    for name, expected in frozen["binaries"].items():
        path = args.binary_dir / name
        assert sha(path) == expected, str(path)
        binaries.append(name)
print(json.dumps({"files_verified": len(paths), "frozen_inputs_verified": len(frozen["inputs"]),
                  "local_binaries_verified": binaries,
                  "note": "A package hash check is not a new measurement or a physical-isolation certificate."}))
