#!/usr/bin/env python3
"""Verify compact source and raw receipts. Run in the original Docker study container."""
import argparse,gzip,json
from pathlib import Path
from memory_panel import sha,evaluate

p=argparse.ArgumentParser()
p.add_argument("--open",action="store_true")
a=p.parse_args()
base=Path("/work")
out=base/"out"
source=base/"repo"
manifest=json.loads((source/"docs/convergence/source-manifest.json").read_text())
for name,rec in manifest["files"].items():
    path=source/name
    assert path.stat().st_size==rec["bytes"] and sha(path)==rec["sha256"],name
plan_path=out/"plan.json"
plan=json.loads(plan_path.read_text())
p_sha=sha(plan_path)
rows=[json.loads(x) for x in (out/"fixed-rounds.jsonl").read_text().splitlines()]
assert len(rows)==len(plan["jobs"])==62
for row,job in zip(rows,plan["jobs"],strict=True):
    assert all(row[k]==v for k,v in job.items())
    assert row["plan_sha256"]==p_sha and row["correct"] and row["errors"]==0
    assert row["client_elf_sha256"]==plan["inputs"]["harness_elf"]
    assert row["server_elf_sha256"]==plan["inputs"]["server_elfs"][job["arm"]]
    raw=out/"raw"/(row["id"]+".json")
    err=raw.with_suffix(".log")
    assert row["raw_sha256"]==sha(raw) and row["stderr_sha256"]==sha(err)
    r=json.loads(raw.read_text())
    assert all(row[k]==v for k,v in evaluate(r,job).items())
    if job["fixed_worker_batches"]:
        assert row["operations"]==job["fixed_worker_batches"]*4*32
        assert row["warmup_operations"]==job["warmup_worker_batches"]*4*32
result=dict(frozen_manifest_entries=len(manifest["files"]),fixed_plan_sha256=p_sha,verified_closed=len(rows))
if a.open:
    folder=out/"open"
    open_plan_file=folder/"open-plan.json"
    oid=sha(open_plan_file)
    open_plan=json.loads(open_plan_file.read_text())
    rr=[json.loads(x) for x in (folder/"open-rounds.jsonl").read_text().splitlines()]
    assert len(rr)==len(open_plan["jobs"])==20
    verified=0
    for row,job in zip(rr,open_plan["jobs"],strict=True):
        assert all(row[k]==v for k,v in job.items()) and row["plan_sha256"]==oid
        assert "error" not in row and row["errors"]==0
        tag=f"{job['arm']}-r{job['rep']}-{'on' if job['trace'] else 'off'}"
        raw=folder/"raw"/(tag+".json")
        assert row["stdout_sha256"]==sha(raw)
        assert row["stderr_sha256"]==sha(raw.with_suffix(".log"))
        assert row["offered"]==row["completed"]+row["dropped"]
        assert row["completed"]==row["before_cutoff"]+row["drained"]
        assert row["loader_elf_sha256"]==open_plan["binaries"]["loader"] and row["server_elf_sha256"]==open_plan["binaries"][job["arm"]]
        if job["trace"]:
            assert row["trace_sha256"]==sha(raw.with_suffix(".tsv"))
            assert row["witness"]["windows_captured"]==row["completed"]
            verified+=1
    result.update(open_plan_sha256=oid,verified_open=len(rr),verified_full_traces_on_site=verified)
    (out/"open-rounds.jsonl.gz").write_bytes(gzip.compress((folder/"open-rounds.jsonl").read_bytes(),mtime=0))
(out/"fixed-plan.json.gz").write_bytes(gzip.compress(plan_path.read_bytes(),mtime=0))
(out/"audit.json").write_text(json.dumps(result,indent=2)+"\n")
print(json.dumps(result))

