#!/usr/bin/env python3
"""Losslessly pack accepted aggregate stdout/stderr; retain original hashes."""
import argparse
import gzip
import hashlib
import io
import json
from pathlib import Path
import tarfile


def digest(data):
    return hashlib.sha256(data).hexdigest()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("campaign", type=Path)
    path = parser.parse_args().campaign
    manifest_bytes = (path / "manifest.json").read_bytes()
    manifest = json.loads(manifest_bytes)
    assert manifest["accepted"] is True
    archive = path / "raw-runs.tar.gz"
    assert not archive.exists(), "do not overwrite existing evidence"
    members = {}
    for run in manifest["runs"]:
        for stream in ["stdout", "stderr"]:
            name = run[stream]
            assert Path(name).name == name
            data = (path / name).read_bytes()
            assert digest(data) == run[f"{stream}_sha256"]
            assert name not in members
            members[name] = data
    with archive.open("xb") as raw:
        with gzip.GzipFile(filename="", mode="wb", fileobj=raw, mtime=0) as compressed:
            with tarfile.open(fileobj=compressed, mode="w") as output:
                for name, data in sorted(members.items()):
                    info = tarfile.TarInfo(name)
                    info.size = len(data)
                    info.mode = 0o644
                    info.mtime = 0
                    output.addfile(info, io.BytesIO(data))
    with tarfile.open(archive, "r:gz") as check:
        assert set(check.getnames()) == set(members)
        for name, data in members.items():
            assert check.extractfile(name).read() == data
    receipt = {
        "archive": archive.name,
        "archive_sha256": digest(archive.read_bytes()),
        "manifest_sha256": digest(manifest_bytes),
        "member_count": len(members),
        "uncompressed_bytes": sum(len(data) for data in members.values()),
        "archive_bytes": archive.stat().st_size,
        "members": {name: digest(data) for name, data in sorted(members.items())},
        "notes": ["All original aggregate rows and empty stderr streams are retained byte-for-byte.",
                  "Manifest and summary are unchanged; per-stream hashes still apply.",
                  "No compiled binaries or per-operation traces are stored.",
                  "Extract this archive into its containing directory for original flat-file paths."],
    }
    (path / "ARCHIVE.json").write_text(json.dumps(receipt, indent=2) + "\n")
    for name in members:
        (path / name).unlink()
    print(json.dumps({key: receipt[key] for key in ["member_count", "uncompressed_bytes", "archive_bytes", "archive_sha256"]}))


if __name__ == "__main__":
    main()
