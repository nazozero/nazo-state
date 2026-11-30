#!/usr/bin/env python3
"""Short correctness/census admissions; never performance observations."""
import argparse
import fcntl
import gzip
import hashlib
import json
from pathlib import Path
import subprocess
import time

parser = argparse.ArgumentParser()
parser.add_argument("--normal", type=Path, required=True)
parser.add_argument("--census", type=Path, required=True)
args = parser.parse_args()
root = Path(__file__).resolve().parent
destination = root / "audit/admission"
destination.mkdir(exist_ok=True)
cases = []
for strategy in ["baseline_keep", "candidate_shared"]:
    for hasher in ["stable", "random"]:
        for threads in [1, 4]:
            cases.append(("normal", strategy, hasher, threads, 64))
    for size in [64, 4096]:
        cases.append(("census", strategy, "stable", 4, size))
records = []
for kind, strategy, hasher, threads, size in cases:
    ident = f"{kind}-{strategy}-{hasher}-t{threads}-b{size}"
    binary = getattr(args, kind).resolve()
    command = [str(binary), "--mode", strategy, "--hash", hasher, "--pass", "verify",
               "--threads", str(threads), "--bytes", str(size), "--ops", "1000",
               "--warmup-ops", "1000", "--percent", "50,30,10,10", "--seed", "6520"]
    receipt = destination / (ident + ".json")
    if receipt.exists():
        raise RuntimeError("admission already attempted: " + ident)
    with open("/tmp/nazo-state-round5-timing.lock", "a+b") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        started = time.monotonic_ns()
        receipt.write_text(json.dumps({"command": command, "state": "started"}) + "\n")
        result = subprocess.run(command, stdout=subprocess.PIPE, stderr=subprocess.PIPE,
                                pass_fds=(lock.fileno(),), timeout=90, check=False)
        for name, data in [("stdout", result.stdout), ("stderr", result.stderr)]:
            (destination / (ident + "." + name + ".gz")).write_bytes(gzip.compress(data, mtime=0))
        record = {"id": ident, "command": command, "exit_code": result.returncode,
                  "elapsed_ns": time.monotonic_ns() - started,
                  "binary_sha256": hashlib.sha256(binary.read_bytes()).hexdigest(),
                  "stdout_sha256": hashlib.sha256(result.stdout).hexdigest(),
                  "stderr_sha256": hashlib.sha256(result.stderr).hexdigest()}
        receipt.write_text(json.dumps(record, indent=2) + "\n")
        if result.returncode != 0:
            raise RuntimeError(ident + ": " + result.stderr.decode(errors="replace")[-1000:])
        value = json.loads(result.stdout)
        assert value["oracle"]["passed"] and value["oracle"]["verified_keys"] == 65536
        assert value["measurement"]["calls"] == threads * 1000
        assert value["warmup"]["calls"] == threads * 1000
        assert value["measurement"]["timing_admissible"] is False
        assert value["config"]["full_payload_read_validation"] is True
        if kind == "census":
            assert value["census"]["born"] == value["census"]["died"]
            assert value["census"]["per_call_synchronous_drop_checked"]
        records.append({"id": ident, "verified_keys": 65536, "calls_per_phase": threads * 1000,
                        "census": value["census"], "passed": True})
    print(ident + " passed", flush=True)
(destination / "SUMMARY.json").write_text(json.dumps(records, indent=2) + "\n")
