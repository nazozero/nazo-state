#!/usr/bin/env python3
"""Run each frozen job once, serially under the shared full-lifecycle lock."""
import argparse
import fcntl
import gzip
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import time

HERE = Path(__file__).resolve().parents[1]
ROOT = HERE.parents[1]

def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()

def sync_directory(path):
    fd = os.open(path, os.O_RDONLY | os.O_DIRECTORY)
    try:
        os.fsync(fd)
    finally:
        os.close(fd)

def save(path, obj, exclusive=False):
    raw = (json.dumps(obj, indent=2)+"\n").encode()
    target = path if exclusive else path.with_suffix(path.suffix+".tmp")
    with target.open("xb" if exclusive else "wb") as f:
        f.write(raw)
        f.flush()
        os.fsync(f.fileno())
    if not exclusive:
        os.replace(target, path)
    sync_directory(path.parent)

def save_bytes(path, raw):
    with path.open("xb") as f:
        f.write(raw)
        f.flush()
        os.fsync(f.fileno())
    sync_directory(path.parent)

def proc(path):
    try:
        return Path(path).read_text()
    except OSError as e:
        return {"unavailable":str(e)}

def environment():
    return {p:proc(p) for p in ["/proc/stat", "/proc/loadavg", "/proc/pressure/cpu",
            "/proc/pressure/memory", "/sys/fs/cgroup/cpu.stat"]}

parser = argparse.ArgumentParser()
parser.add_argument("--panel", choices=["normal", "durable", "all"], default="all")
parser.add_argument("--binary-dir", required=True, type=Path)
parser.add_argument("--wal-parent", required=True, type=Path)
args = parser.parse_args()
plan_path = HERE / "PLAN.json"
plan = json.loads(plan_path.read_text())
binding = json.loads((HERE/"validation/FROZEN.json").read_text())
assert sha(plan_path) == binding["plan_sha256"]
for name, digest in binding["inputs"].items():
    assert sha(ROOT/name) == digest, f"frozen source changed: {name}"
for name, digest in binding["binaries"].items():
    assert sha(args.binary_dir/name) == digest, f"ELF changed: {name}"
results = HERE/"results/formal"
results.mkdir(parents=True, exist_ok=True)
args.wal_parent.mkdir(parents=True, exist_ok=True)
with open(plan["common_lock"], "a") as lock:
    for job in plan["jobs"]:
        if args.panel != "all" and job["panel"] != args.panel:
            continue
        receipt_path = results/(job["id"]+".receipt.json")
        if receipt_path.exists():
            print(json.dumps({"id":job["id"],"status":"already attempted; not replayed"}), flush=True)
            continue
        fcntl.flock(lock, fcntl.LOCK_EX)
        try:
            # Another queued controller may have attempted it while we waited.
            if receipt_path.exists():
                print(json.dumps({"id":job["id"],"status":"already attempted under lock; not replayed"}), flush=True)
                continue
            assert sha(plan_path) == binding["plan_sha256"], "queued plan changed"
            for name, digest in binding["inputs"].items():
                assert sha(ROOT/name) == digest, f"queued frozen input changed: {name}"
            if shutil.disk_usage(ROOT).free < 536870912:
                raise SystemExit("disk headroom below 512 MiB; unattempted jobs remain")
            for name, digest in binding["binaries"].items():
                assert sha(args.binary_dir/name) == digest
            cmd = [str(args.binary_dir/job["binary"])] + [a.replace("{wal_parent}", str(args.wal_parent)) for a in job["argv"]]
            receipt = dict(job=job, command=cmd, status="attempted", started_wall=time.time(),
                           plan_sha256=binding["plan_sha256"], elf_sha256=binding["binaries"][job["binary"]],
                           environment_before=environment(), shared_lock=True)
            save(receipt_path, receipt, exclusive=True)
            start = time.monotonic()
            try:
                p = subprocess.run(cmd, stdout=subprocess.PIPE, stderr=subprocess.PIPE,
                                   timeout=job["timeout"], check=False,
                                   pass_fds=(lock.fileno(),))
                stdout, stderr, returncode = p.stdout, p.stderr, p.returncode
            except subprocess.TimeoutExpired as e:
                stdout, stderr, returncode = e.stdout or b"", e.stderr or b"", None
                receipt["timeout"] = True
            except OSError as e:
                receipt.update(status="launch_failed", launch_error=repr(e),
                               finished_wall=time.time())
                save(receipt_path, receipt)
                raise SystemExit(f"cannot launch {job['id']}: {e}")
            elapsed = time.monotonic()-start
            for suffix, raw in [("stdout",stdout), ("stderr",stderr)]:
                path = results/(job["id"]+"."+suffix+".gz")
                save_bytes(path, gzip.compress(raw, compresslevel=9, mtime=0))
                receipt[suffix+"_sha256"] = hashlib.sha256(raw).hexdigest()
            receipt.update(returncode=returncode, elapsed_seconds=elapsed,
                           finished_wall=time.time(), environment_after=environment())
            try:
                record = json.loads(stdout)
                assert returncode == 0
                assert record["correct"] is True
                assert record["operations"] == job["operations"]
                receipt["status"] = "complete"
            except (ValueError, AssertionError, KeyError) as e:
                receipt["status"] = "failed"
                receipt["validation_error"] = repr(e)
            save(receipt_path, receipt)
            print(json.dumps({"id":job["id"],"case":job["case"],"backend":job["backend"],
                              "phase":job["phase"],"status":receipt["status"],
                              "seconds":round(elapsed,3)}), flush=True)
        finally:
            fcntl.flock(lock, fcntl.LOCK_UN)
