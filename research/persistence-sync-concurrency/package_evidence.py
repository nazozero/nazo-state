#!/usr/bin/env python3
"""Pack, verify, or unpack the exact research receipts without overwriting data."""
import argparse
import hashlib
import io
import json
from pathlib import Path, PurePosixPath
import tarfile

ROOT = Path(__file__).resolve().parent
ARCHIVE = ROOT / "evidence.tar.xz"
INDEX = ROOT / "evidence-index.json"


def sha(data):
    return hashlib.sha256(data).hexdigest()


def create():
    if ARCHIVE.exists() or INDEX.exists():
        raise ValueError("refusing to replace a fixed evidence package")
    entries = {}
    paths = sorted(p for p in (ROOT / "evidence").rglob("*")
                   if p.is_file() and "__pycache__" not in p.parts)
    # Archive creation is CPU/I/O work and shares the experiment exclusion lock.
    import fcntl
    with open("/tmp/nazo-state-round5-timing.lock", "a") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        with tarfile.open(ARCHIVE, "w:xz", preset=6) as archive:
            for path in paths:
                if path.is_symlink():
                    raise ValueError(f"unexpected evidence symlink: {path}")
                data = path.read_bytes()
                rel = path.relative_to(ROOT).as_posix()
                entries[rel] = {"bytes": len(data), "sha256": sha(data)}
                member = tarfile.TarInfo(rel)
                member.size = len(data)
                member.mode = path.stat().st_mode & 0o777
                member.mtime = 0
                archive.addfile(member, io.BytesIO(data))
        for rel, expected in entries.items():
            if sha((ROOT / rel).read_bytes()) != expected["sha256"]:
                raise ValueError(f"evidence changed while packing: {rel}")
        result = {"schema": "nazo-sync-evidence-v1", "archive": ARCHIVE.name,
                  "archive_bytes": ARCHIVE.stat().st_size,
                  "archive_sha256": sha(ARCHIVE.read_bytes()), "files": entries,
                  "scope": "complete research/evidence files, excluding Python bytecode; recorded source/build identities remain original",
                  "executables": "main measured ELFs remain identified by their actual build hashes; they are not claimed to be included unless present in files"}
        INDEX.write_text(json.dumps(result, indent=2, sort_keys=True) + "\n")
        verify(False)


def verify(unpack):
    index = json.loads(INDEX.read_text())
    if sha(ARCHIVE.read_bytes()) != index["archive_sha256"]:
        raise ValueError("archive SHA-256 mismatch")
    expected = index["files"]
    seen = set()
    with tarfile.open(ARCHIVE, "r:xz") as archive:
        for member in archive:
            rel = member.name
            path = PurePosixPath(rel)
            if (not member.isfile() or path.is_absolute() or ".." in path.parts
                    or not path.parts or path.parts[0] != "evidence"
                    or rel not in expected or rel in seen):
                raise ValueError(f"unexpected archive member: {rel}")
            data = archive.extractfile(member).read()
            if len(data) != expected[rel]["bytes"] or sha(data) != expected[rel]["sha256"]:
                raise ValueError(f"member integrity mismatch: {rel}")
            seen.add(rel)
            if unpack:
                output = ROOT / rel
                if any(p.is_symlink() for p in [output, *output.parents]):
                    raise ValueError(f"refusing symlink destination: {rel}")
                if output.exists():
                    if not output.is_file() or output.read_bytes() != data:
                        raise ValueError(f"refusing to overwrite different data: {rel}")
                else:
                    output.parent.mkdir(parents=True, exist_ok=True)
                    with output.open("xb") as file:
                        file.write(data)
                    output.chmod(member.mode & 0o777)
    if seen != set(expected):
        raise ValueError("archive is missing indexed members")
    print(json.dumps({"passed": True, "files": len(seen), "unpacked": unpack,
                      "archive_sha256": index["archive_sha256"]}))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("action", choices=["create", "verify", "unpack"])
    args = parser.parse_args()
    create() if args.action == "create" else verify(args.action == "unpack")
