#!/usr/bin/env python3
"""Focused impossible-histogram and legal-boundary counterexamples; no product."""
from datetime import datetime, timezone
import hashlib
import importlib.util
import json
from pathlib import Path
import sys

HERE = Path(__file__).resolve().parent

def load(name, path):
    spec = importlib.util.spec_from_file_location(name, path)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module

models = load("elapsed_fixture_models", HERE / "hot_metrics_models_v1.py")
new = models.metrics
old = load("old_metrics_0a42", HERE / "pre-elapsed-bound-0a42/hot_metrics_v1.py")
contract_path, output = map(Path, sys.argv[1:3])
contract = json.loads(contract_path.read_bytes())
plan = new.frozen_measurement(contract_path)
cases = []

def check(name, passed):
    if not passed:
        raise AssertionError(name)
    cases.append({"case": name, "passed": True})

clean, refs = models.model(plan, 0, phases=("aa",))
result = new.audit_metrics(models.MemoryEvidence(clean), contract, refs)
check("original feasible six-pair schedule remains valid", result["verification_error_count"] == 0)
data, refs = models.model(plan, 0, phases=("aa",))
folder = "cells/00/aa/pair-0-0-candidate"
upper = (2000 << 10) | ((1 << 10) - 1)
raw = json.loads(data[folder + "/measurement/driver-raw.json"])
raw["p50_us"] = raw["p99_us"] = upper / 1000
models.put(data, folder + "/measurement/driver-raw.json", raw)
data[folder + "/measurement/histogram.txt"] = f"{upper} 1000\n".encode()
data[folder + "/measurement/stdout.log"] = models.dump({"phase": "ready"}) + models.dump({"phase": "measured"}) + models.dump(raw)
row = json.loads(data[folder + "/result.json"])
row["raw"] = raw
row["metrics"]["p99_us"] = upper / 1000
models.put(data, folder + "/result.json", row)
stage = json.loads(data["cells/00/aa/result.json"])
stage["comparison"]["ratios"]["p99_us"][0] = upper / 1000
models.put(data, "cells/00/aa/result.json", stage)
old_report = old.audit_metrics(models.MemoryEvidence(data), contract, refs)
new_report = new.audit_metrics(models.MemoryEvidence(data), contract, refs)
check("preserved0a42 accepted source-shaped self-consistent impossible histogram", old_report["verification_error_count"] == 0 and old_report["cells"][0]["stages"]["aa"]["recomputed"]["numeric_aa_stable"])
check("new cross-evidence gate rejects same unchanged impossible input", any("minimum sample total exceeds" in e["error"] for e in new_report["errors"]) and len(new_report["cells"]) == 24)
hist = new.histogram(b"1 1000\n", 1000, new.Checks())
check("exact lower sum independently known", hist["minimum_sample_total_ns"] == 1000)
new.check_histogram_elapsed(hist, 1000 / 1e9, new.Checks())
check("equal elapsed lower bound accepted", True)
new.check_histogram_elapsed(hist, 999 / 1e9, new.Checks())
check("one nanosecond floating boundary allowance accepted", True)
try:
    new.check_histogram_elapsed(hist, 998 / 1e9, new.Checks())
except new.Invalid:
    check("two nanosecond impossible deficit rejected", True)
else:
    check("two nanosecond impossible deficit rejected", False)
coarse = new.histogram(f"{upper} 1\n".encode(), 1, new.Checks())
new.check_histogram_elapsed(coarse, 2048000 / 1e9, new.Checks())
check("coarse inclusive upper may exceed elapsed while its lower remains valid", coarse["minimum_sample_total_ns"] == 2048000)
new.check_histogram_elapsed(hist, 15.001, new.Checks())
check("no invented hard MAX_MS ceiling added", True)
inputs = {name: {"bytes": len(body), "sha256": hashlib.sha256(body).hexdigest()} for name, body in sorted(data.items())}
manifest_raw = json.dumps(inputs, sort_keys=True, separators=(",", ":")).encode()
report = {"schema": "pr158.g.ts-hot.histogram-elapsed-models.v1", "finished_at_utc": datetime.now(timezone.utc).isoformat(),
          "synthetic_only": True, "future_artifact_read": False, "product_execution": False,
          "case_count": len(cases), "cases": cases, "passed": True,
          "module_sha256": hashlib.sha256((HERE / "hot_metrics_v1.py").read_bytes()).hexdigest(),
          "old_module_sha256": hashlib.sha256((HERE / "pre-elapsed-bound-0a42/hot_metrics_v1.py").read_bytes()).hexdigest(),
          "model_sha256": hashlib.sha256(Path(__file__).read_bytes()).hexdigest(),
          "contract_sha256": hashlib.sha256(contract_path.read_bytes()).hexdigest(),
          "counterexample": {"samples": 1000, "driver_seconds": 1.0, "bucket_upper_ns": upper,
              "bucket_lower_ns": 2048000, "minimum_sample_total_ns": 2048000000,
              "raw_input_members": len(data), "raw_input_manifest_sha256": hashlib.sha256(manifest_raw).hexdigest(),
              "old_verification_errors": old_report["verification_error_count"],
              "new_verification_errors": new_report["verification_error_count"],
              "new_errors": new_report["errors"]},
          "changed_scope": "Histogram lower-sum <= whole elapsed seconds*1e9+1ns only. Frozen sample counts, denominators, thresholds, roles and duration controls unchanged."}
output.write_text(json.dumps(report, indent=2, sort_keys=True) + "\n")
print(json.dumps({"passed": True, "cases": len(cases), "old_errors": old_report["verification_error_count"], "new_errors": new_report["verification_error_count"], "module_sha256": report["module_sha256"]}))
