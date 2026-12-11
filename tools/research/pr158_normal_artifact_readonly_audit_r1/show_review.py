#!/usr/bin/env python3
"""Expose existing read-only review; no mutation or product execution."""
import hashlib
import json
import sys
from pathlib import Path
path = Path(sys.argv[1]) / "review.json"
if not path.is_file():
    print("NORMAL_REVIEW_MISSING")
    raise SystemExit(1)
body = path.read_bytes()
review = json.loads(body)
print("NORMAL_REVIEW_IDENTITY " + json.dumps({"bytes": len(body), "sha256": hashlib.sha256(body).hexdigest()}, sort_keys=True))
for group, value in review.get("groups", {}).items():
    print("NORMAL_GROUP " + json.dumps({"group": group, "complete": value.get("complete"), "equal_normal_feature_closure": value.get("equal_normal_feature_closure"), "cross_role_elf_equal": value.get("cross_role_elf_equal")}, sort_keys=True))
    for role, item in value.get("roles", {}).items():
        names = ("complete", "phase", "error_type", "reason", "source", "tree", "harness", "run_id", "artifact_id", "zip", "archive", "normal_artifacts", "fresh_local_producers", "normal_libraries", "successful_stages", "elf_bodies", "records")
        row = {name: item[name] for name in names if name in item}
        row.update(group=group, role=role)
        print("NORMAL_ROLE " + json.dumps(row, sort_keys=True))
print("NORMAL_REVIEW_RAW_BEGIN")
sys.stdout.write(body.decode("utf-8"))
print("NORMAL_REVIEW_RAW_END")
