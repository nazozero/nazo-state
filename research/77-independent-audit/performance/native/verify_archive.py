"""Bind independently audited local U receipts to U's immutable campaign archive."""
from hashlib import sha256
import json
from pathlib import Path
import sys
import tarfile

source, package, output = map(Path, sys.argv[1:])
manifest = (package / "SHA256SUMS").read_bytes()
expected_hashes = {name: digest for digest, name in
                   (line.split("  ", 1) for line in manifest.decode().splitlines())}
assert set(expected_hashes) == {p.name for p in package.iterdir() if p.is_file()} - {"SHA256SUMS"}
members = set()
raw_members = set()
for name, digest in expected_hashes.items():
    path = package / name
    assert sha256(path.read_bytes()).hexdigest() == digest, name
    if name.endswith(".tar.xz"):
        with tarfile.open(path, "r:xz") as archive:
            for member in archive:
                rel = Path(member.name)
                assert member.isfile() and not rel.is_absolute() and ".." not in rel.parts
                assert member.name not in members
                assert archive.extractfile(member).read() == (source / rel).read_bytes(), member.name
                members.add(member.name)
                if rel.parts[0] in ("raw", "extra-raw"):
                    raw_members.add(member.name)
    else:
        assert path.read_bytes() == (source / name).read_bytes(), name
expected_raw=set()
for plan_file, subdir, count in [("plan.json","raw",360), ("extra-plan.json","extra-raw",180)]:
    rows=json.loads((source / plan_file).read_bytes())["rows"]
    assert len(rows)==count
    for row in rows:
        for suffix in (".started",".receipt.json",".json.gz"):
            expected_raw.add(f"{subdir}/{row['id']}{suffix}")
assert expected_raw==raw_members
output.write_text(json.dumps({"U_manifest_sha256":sha256(manifest).hexdigest(),
                             "manifest_members_without_self":len(expected_hashes),
                             "raw_members_matching_audited_files":len(raw_members),
                             "archive_members_checked":len(members),
                             "assets":expected_hashes},indent=2)+"\n")
