#!/usr/bin/env python3
"""Validate every backend/type path; these small runs are not timing evidence."""
import fcntl
import hashlib
import importlib.util
import json
from pathlib import Path
import subprocess
import time

HERE = Path(__file__).resolve().parent
receipt = json.loads((HERE / "audit/BUILD.json").read_text())
plan = json.loads((HERE / "PLAN.json").read_text())
spec = importlib.util.spec_from_file_location("q8_runner", HERE / "run.py")
runner = importlib.util.module_from_spec(spec)
spec.loader.exec_module(runner)
rows = []
with open(plan["lock_path"], "a") as lock:
    start = time.monotonic()
    announced = -30
    while True:
        try:
            fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
            break
        except BlockingIOError:
            elapsed = time.monotonic() - start
            if elapsed - announced >= 30:
                print(f"Smoke waiting for shared lock: {elapsed:.0f}s", flush=True)
                announced = elapsed
            time.sleep(0.25)
    for mode, kind in [("throughput", "normal"), ("latency", "normal"), ("census", "census")]:
        binary = receipt["binaries"][kind]
        assert runner.sha(binary["path"]) == binary["sha256"]
        for layout in ["scalar", "inline4096", "box4096", "owned64", "bytes64", "bytes4096"]:
            for engine, policy in [("f7", "retain"), ("q8", "retain"), ("q8", "shrink"), ("kevy", "retain")]:
                if engine == "kevy" and not layout.startswith("bytes"):
                    continue
                for scenario in ["capacity"] if layout.startswith("bytes") else ["capacity", "sweep"]:
                    if scenario == "sweep" and policy == "shrink":
                        continue
                    job = dict(scenario=scenario, engine=engine, layout=layout, policy=policy,
                               n=256, shards=16, ops=1024, mode=mode, seed=42, denom=64)
                    argv = [binary["path"]] + [str(v) for v in job.values()]
                    result = subprocess.run(argv, capture_output=True, timeout=20)
                    assert result.returncode == 0, result.stderr.decode()
                    data = runner.validate_stream(result.stdout, job, plan)
                    rows.append({"job": job, "rows": len(data), "binary_sha256": binary["sha256"],
                        "stdout_sha256": hashlib.sha256(result.stdout).hexdigest(),
                        "stderr": result.stderr.decode(),
                        "geometry": next(x["geometry"] for x in data if x.get("phase") in ["grow", "expiry_fill"]),
                        "sweep_allocation": next((x["allocation"] for x in data if x.get("phase") == "sweep"), None),
                        "after_close_allocation": data[-1]["allocation"]})
output = {"kind": "frozen-binary semantic smoke; no performance claims", "runs": rows,
          "build_receipt_sha256": runner.sha(HERE / "audit/BUILD.json")}
runner.write_json(HERE / "audit/SMOKE.json", output)
print(json.dumps({"passed": len(rows), "receipt": str(HERE / "audit/SMOKE.json")}), flush=True)
