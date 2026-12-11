#!/usr/bin/env python3
"""Verify this immutable evidence bundle without executing its contents."""
import hashlib
import json
from pathlib import Path, PurePosixPath
import tarfile


def main():
    root = Path(__file__).resolve().parent
    manifest = json.loads((root / "artifact-manifest.json").read_text())
    expected_archive = manifest["archive"]
    path = root / expected_archive["path"]
    raw = path.read_bytes()
    assert len(raw) == expected_archive["bytes"], "archive size"
    assert hashlib.sha256(raw).hexdigest() == expected_archive["sha256"], "archive SHA256"
    observed = []
    with tarfile.open(path, "r:xz") as archive:
        for member in archive.getmembers():
            parts = PurePosixPath(member.name)
            assert member.isfile() and not parts.is_absolute() and ".." not in parts.parts
            body = archive.extractfile(member).read()
            observed.append({"path": member.name, "bytes": len(body),
                             "sha256": hashlib.sha256(body).hexdigest()})
    assert observed == manifest["files"], "member identity/order"
    assert len(observed) == manifest["uncompressed_files"]
    assert sum(item["bytes"] for item in observed) == manifest["uncompressed_bytes"]
    copies = {
        "evidence-report.md": "evidence/README.md",
        "independent-summary.json": "evidence/independent-audit/audit.json",
        "pair-lifecycle.json": "evidence/independent-audit/pair-lifecycle.json",
        "ci-review.json": "evidence/ci-review-v2/review.json",
    }
    indexed = {item["path"]: item for item in observed}
    for local, archived in copies.items():
        body = (root / local).read_bytes()
        assert len(body) == indexed[archived]["bytes"]
        assert hashlib.sha256(body).hexdigest() == indexed[archived]["sha256"]
    print(json.dumps({"verified": True, "files": len(observed),
                      "bytes": manifest["uncompressed_bytes"],
                      "archive_sha256": expected_archive["sha256"],
                      "archived_code_executed": False, "browsing_copies": len(copies)}))


if __name__ == "__main__":
    main()
