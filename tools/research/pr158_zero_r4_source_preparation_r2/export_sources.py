#!/usr/bin/env python3
"""Expose generated text source bytes for root review; no Git mutation or execution."""
import base64
import hashlib
import json
from pathlib import Path, PurePosixPath
import sys
root = Path(sys.argv[1]).resolve()
status_path = root.with_name(root.name + ".preparation.json")
status_raw = status_path.read_bytes()
status = json.loads(status_raw)
print("PREPARATION_STATUS_BEGIN")
sys.stdout.write(status_raw.decode("utf-8"))
print("PREPARATION_STATUS_END")
if status.get("complete") is not True:
    raise SystemExit(1)
publication = json.loads((root / "publication-files.json").read_bytes())
names = sorted({row["local_path"] for row in publication["source_files"]} | {"publication-files.json"})
actual = sorted(p.relative_to(root).as_posix() for p in root.rglob("*") if p.is_file())
if names != actual or len(names) > 100:
    raise ValueError("generated source roster differs or exceeds source export bound")
total = 0
for name in names:
    rel = PurePosixPath(name)
    if not name or rel.is_absolute() or ".." in rel.parts or str(rel) != name:
        raise ValueError("invalid generated source path")
    path = root / name
    if path.is_symlink() or not path.resolve().is_relative_to(root):
        raise ValueError("generated source is not a confined regular file")
    body = path.read_bytes()
    body.decode("utf-8")
    total += len(body)
    if len(body) > 2 * 1024 * 1024 or total > 8 * 1024 * 1024:
        raise ValueError("generated source export exceeds fixed text budget")
    for entry in publication["source_files"]:
        if entry["local_path"] == name and (entry["bytes"] != len(body) or entry["sha256"] != hashlib.sha256(body).hexdigest()):
            raise ValueError("generated publication source identity differs")
    chunks = [body[i:i+8192] for i in range(0, len(body), 8192)]
    header = {"path": name, "bytes": len(body), "sha256": hashlib.sha256(body).hexdigest(), "chunks": len(chunks)}
    print("SOURCE_FILE " + json.dumps(header, sort_keys=True), flush=True)
    for index, chunk in enumerate(chunks):
        print("SOURCE_PART " + json.dumps({"path": name, "part": index, "base64": base64.b64encode(chunk).decode("ascii")}, sort_keys=True), flush=True)
    print("SOURCE_END " + name, flush=True)
print("SOURCE_EXPORT_COMPLETE " + json.dumps({"files": len(names), "bytes": total, "products_executed": 0}, sort_keys=True), flush=True)
