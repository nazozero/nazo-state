#!/usr/bin/env python3
"""Retain complete fault evidence compactly after validation has terminated.

Only paths created by this fault validator are removed: its negative build tree,
archived negative checkout, archived fault WALs, archived snapshots, and temporary
interposer binaries/gates. Original command receipts are never rewritten.
"""
import argparse
import hashlib
import json
import lzma
from pathlib import Path
import shutil
import tarfile


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def archive_files(output, files, root):
    entries = [{"path": str(path.relative_to(root)), "bytes": path.stat().st_size, "sha256": digest(path)}
               for path in files]
    with tarfile.open(output, "w:xz", preset=3) as archive:
        for path in files:
            archive.add(path, arcname=str(path.relative_to(root)), recursive=False)
    with tarfile.open(output, "r:xz") as archive:
        for entry in entries:
            blob = archive.extractfile(entry["path"]).read()
            if hashlib.sha256(blob).hexdigest() != entry["sha256"]:
                raise RuntimeError("archive verification failed")
    return {"file": str(output), "sha256": digest(output), "members": entries}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path)
    args = parser.parse_args()
    root = args.directory.resolve()
    if (root / "RETENTION.json").exists():
        parser.error("this validation directory was already compacted")
    if not (root / "validation.json").exists():
        parser.error("validation has not written its final receipt")
    retained = {"archives": [], "compressed_snapshots": [], "not_retained": [],
                "note": "Original absolute ELF/library/WAL paths in command receipts may no longer exist; their original hashes and commands remain unchanged."}
    if (root / "negative-identity.json").exists():
        identity = json.loads((root / "negative-identity.json").read_text())
        negative = Path(identity["cwd"])
        if negative.name != "negative-source":
            raise RuntimeError("unexpected negative source path; refusing removal")
        files = sorted(path for path in negative.rglob("*") if path.is_file())
        retained["archives"].append(archive_files(root / "negative-source.tar.xz", files, negative.parent))
        shutil.rmtree(negative)
        retained["not_retained"].append({"path": str(negative), "reason": "generated negative source retained completely in verified archive; not production source"})
        argv = identity["argv"]
        target = Path(argv[argv.index("--target-dir") + 1])
        if target.name != "negative-target":
            raise RuntimeError("unexpected negative build target; refusing removal")
        binary = Path(identity["executable"])
        if binary.exists() and digest(binary) != identity["executable_sha256"]:
            raise RuntimeError("negative ELF changed after validation")
        count = sum(1 for path in target.rglob("*") if path.is_file())
        size = sum(path.stat().st_size for path in target.rglob("*") if path.is_file())
        shutil.rmtree(target)
        retained["not_retained"].append({"path": str(target), "reason": "reproducible build intermediates and negative ELF; exact source/ELF identity and command retained",
                                       "files": count, "bytes": size, "elf_sha256": identity["executable_sha256"]})
    wal_files = sorted(path for group in [root / "positive-faults", root / "negative-faults"]
                       for store in group.glob("cases/*/store") for path in store.rglob("*") if path.is_file())
    if wal_files:
        retained["archives"].append(archive_files(root / "fault-wals.tar.xz", wal_files, root))
        for group in [root / "positive-faults", root / "negative-faults"]:
            for store in group.glob("cases/*/store"):
                shutil.rmtree(store)
    for path in sorted(root.glob("crash-ledgers/*/recovered-state.bin")):
        raw = path.read_bytes()
        destination = path.with_suffix(".bin.xz")
        destination.write_bytes(lzma.compress(raw, preset=3))
        if lzma.decompress(destination.read_bytes()) != raw:
            raise RuntimeError("snapshot compression check failed")
        retained["compressed_snapshots"].append({"file": str(destination.relative_to(root)), "raw_bytes": len(raw),
                                                   "raw_sha256": hashlib.sha256(raw).hexdigest(), "compressed_sha256": digest(destination)})
        path.unlink()
    for group in [root / "positive-faults", root / "negative-faults"]:
        for path in [group / "interpose.so", *group.glob("cases/*/armed"),
                     *group.glob("cases/*/first-sync-held"), *group.glob("cases/*/release-first")]:
            if path.exists():
                retained["not_retained"].append({"path": str(path.relative_to(root)), "sha256": digest(path),
                                                 "reason": "reproducible controller binary or completed temporary gate"})
                path.unlink()
    (root / "RETENTION.json").write_text(json.dumps(retained, indent=2) + "\n")
    print(json.dumps({"retention": str(root / "RETENTION.json"), "archives": len(retained["archives"]),
                      "snapshots": len(retained["compressed_snapshots"])}))


if __name__ == "__main__":
    main()
