"""Expose compressed receipts in the job log as well as the downloadable artifact."""
import base64
import hashlib
import io
from pathlib import Path
import sys
import tarfile

root = Path(sys.argv[1])
files = sorted(p for p in root.rglob("*") if p.is_file())
out = io.BytesIO()
with tarfile.open(fileobj=out, mode="w:gz") as archive:
    for path in files:
        archive.add(path, arcname=path.relative_to(root))
data = out.getvalue()
digest = hashlib.sha256(data).hexdigest()
print("Receipt files", [(str(p.relative_to(root)), p.stat().st_size) for p in files])
print("RECEIPT-SHA256", digest, len(data))
encoded = base64.b64encode(data).decode("ascii")
for start in range(0, len(encoded), 512):
    print("RECEIPT-B64", encoded[start:start + 512])
# Small TSV/CSV files remain readable even when the artifact link expires.
for path in files:
    if path.suffix == ".csv":
        print("CSV-BEGIN", path.relative_to(root))
        print(path.read_text().rstrip())
        print("CSV-END", path.relative_to(root))
