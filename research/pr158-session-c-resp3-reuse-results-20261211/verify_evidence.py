#!/usr/bin/env python3
"""Check the archived bytes, without executing archived research code."""
import hashlib
import json
from pathlib import Path, PurePosixPath
import tarfile


def main():
    root = Path(__file__).resolve().parent
    meta = json.loads((root / "artifact-manifest.json").read_text())
    expected = meta["archive"]
    path = root / expected["path"]
    body = path.read_bytes()
    assert len(body) == expected["bytes"]
    assert hashlib.sha256(body).hexdigest() == expected["sha256"]
    rows = []
    with tarfile.open(path, "r:xz") as archive:
        for item in archive.getmembers():
            name = PurePosixPath(item.name)
            assert item.isfile() and not name.is_absolute() and ".." not in name.parts
            body = archive.extractfile(item).read()
            rows.append({"path": item.name, "bytes": len(body),
                         "sha256": hashlib.sha256(body).hexdigest()})
    assert rows == meta["files"]
    assert len(rows) == meta["uncompressed_files"]
    assert sum(item["bytes"] for item in rows) == meta["uncompressed_bytes"]
    by_path = {item["path"]: item for item in rows}
    copies = {"mechanism-report.md": "evidence/README.md",
              "independent-summary.json": "evidence/independent/audit.json",
              "product-ci-review.json": "product-ci/review.json"}
    for name, archived in copies.items():
        body = (root / name).read_bytes()
        assert len(body) == by_path[archived]["bytes"]
        assert hashlib.sha256(body).hexdigest() == by_path[archived]["sha256"]
    print(json.dumps({"verified": True, "files": len(rows),
                      "uncompressed_bytes": meta["uncompressed_bytes"],
                      "archive_sha256": expected["sha256"],
                      "archived_code_executed": False}))


if __name__ == "__main__":
    main()
