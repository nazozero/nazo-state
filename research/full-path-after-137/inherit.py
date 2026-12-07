"""Verify the tracked #131 and #136 receipts, including every archived payload."""
import csv
import hashlib
import io
from pathlib import Path
import tarfile
import zipfile

root = Path(__file__).resolve().parents[2]
out = Path(__file__).with_name("inherited.csv")
receipts = [
    *sorted((root / "research/unified-collections").glob("*.tar.gz")),
    *sorted((root / "research/state-change-costs/receipts").iterdir()),
    *[root / "research" / name for name in [
        "encoded-engine/ADOPTION.md", "path-decoupling/README.md",
        "encoded-path-costs/README.md", "type-aware-costs/README.md",
        "type-aware-costs/receipts/hosted-rollups.tar.gz"]],
]
with out.open("w") as output:
    writer = csv.writer(output, lineterminator="\n")
    writer.writerow(["source", "sha256", "members", "expanded_bytes", "payload_digest"])
    for path in receipts:
        data = path.read_bytes()
        digest = hashlib.sha256()
        members = size = 0
        def count(name, payload):
            global members, size
            members += 1
            size += len(payload)
            digest.update(name.encode() + b"\0" + hashlib.sha256(payload).digest())
        if path.name.endswith(".tar.gz"):
            with tarfile.open(fileobj=io.BytesIO(data)) as archive:
                for entry in archive:
                    if entry.isfile():
                        count(entry.name, archive.extractfile(entry).read())
        elif path.suffix == ".zip":
            with zipfile.ZipFile(io.BytesIO(data)) as archive:
                for entry in archive.infolist():
                    if not entry.is_dir():
                        count(entry.filename, archive.read(entry))
        else:
            count(path.name, data)
        writer.writerow([path.relative_to(root), hashlib.sha256(data).hexdigest(), members,
                         size, digest.hexdigest()])
