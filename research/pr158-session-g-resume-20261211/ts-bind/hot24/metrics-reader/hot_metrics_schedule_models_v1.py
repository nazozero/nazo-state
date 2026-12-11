#!/usr/bin/env python3
"""Three focused schedule/prefix models; all inputs are in-memory synthetic bytes."""
import copy
from datetime import datetime, timezone
import hashlib
import importlib.util
import json
from pathlib import Path
import sys

HERE = Path(__file__).resolve().parent
spec = importlib.util.spec_from_file_location("hot_raw_models", HERE / "hot_metrics_models_v1.py")
models = importlib.util.module_from_spec(spec)
spec.loader.exec_module(models)
metrics = models.metrics
contract_path = Path(sys.argv[1])
output = Path(sys.argv[2])
contract = json.loads(contract_path.read_bytes())
plan = metrics.frozen_measurement(contract_path)
rows = []

def check(name, condition):
    if not condition:
        raise AssertionError(name)
    rows.append({"case": name, "passed": True})

data, refs = models.model(plan, 0, phases=("aa",))
for pair, order in enumerate(metrics.PAIR_ORDER):
    for position, role in enumerate(order):
        directory = f"cells/00/aa/pair-{pair}-{position}-{role}"
        before = json.loads(data[directory + "/measurement/ready-processes.json"])
        after = json.loads(data[directory + "/measurement/measured-processes.json"])
        after["processes"]["embedded"]["cpu_ns"] = before["processes"]["embedded"]["cpu_ns"]
        models.put(data, directory + "/measurement/measured-processes.json", after)
        result = json.loads(data[directory + "/result.json"])
        result["after"] = after
        result["metrics"]["cpu_ns_per_command"] = 0
        models.put(data, directory + "/result.json", result)
stage = json.loads(data["cells/00/aa/result.json"])
stage["comparison"]["ratios"]["cpu_ns_per_command"] = [None] * 6
stage["comparison"]["medians"]["cpu_ns_per_command"] = None
stage["comparison"]["aa_stable"] = False
models.put(data, "cells/00/aa/result.json", stage)
models.put(data, "cells/00/ab-skipped.json", {"cell_index": 0, "cell": plan["cells_in_order"][0], "phase": "ab",
    "status": "skipped_own_aa_unstable_or_unknown", "no_rerun": True, "not_verified": True,
    "exact_aa_path": "cells/00/aa/result.json"})
result = metrics.audit_metrics(models.MemoryEvidence(data), contract, refs)
cell = result["cells"][0]
check("complete zero-CPU AA remains unknown and permits only its own recorded skip",
      result["verification_error_count"] == 0 and cell["aa_to_ab"]["status"] == "own_aa_skip_observed"
      and cell["stages"]["aa"]["recomputed"]["ratios"]["cpu_ns_per_command"] == [None] * 6
      and result["counts"]["metric_valid_observations"] == 12
      and not cell["stages"]["aa"]["recomputed"]["independent_complete"])
full, fullrefs = models.model(plan, 0)
continued = copy.deepcopy(data)
continued.pop("cells/00/ab-skipped.json")
continued.update({name: body for name, body in full.items() if name.startswith("cells/00/ab/")})
result = metrics.audit_metrics(models.MemoryEvidence(continued), contract, fullrefs)
check("AB after an unknown AA is rejected without deleting its 12 raw observations",
      result["verification_error_count"] > 0 and result["counts"]["metric_valid_observations"] == 24)
prefix, prefix_refs = models.model(plan, 0, phases=("aa",))
last = "cells/00/aa/pair-5-1-candidate"
prefix.pop(last + "/result.json")
prefix.pop(last + "/measurement/completion.json")
stage = json.loads(prefix["cells/00/aa/result.json"])
stage["complete"] = False
models.put(prefix, "cells/00/aa/result.json", stage)
result = metrics.audit_metrics(models.MemoryEvidence(prefix), contract, prefix_refs)
check("partial final observation preserves 11 completed raw windows and all 24 declared cells",
      result["verification_error_count"] == 0 and len(result["cells"]) == 24
      and result["counts"]["metric_valid_observations"] == 11
      and result["cells"][0]["stages"]["aa"]["recomputed"]["medians"]["cpu_ns_per_command"] is None)
report = {"schema": "pr158.g.ts-hot.metrics-schedule-models.v1", "finished_at_utc": datetime.now(timezone.utc).isoformat(),
          "synthetic_only": True, "future_artifact_read": False, "product_execution": False,
          "case_count": len(rows), "cases": rows, "passed": True,
          "module_sha256": hashlib.sha256((HERE / "hot_metrics_v1.py").read_bytes()).hexdigest(),
          "model_sha256": hashlib.sha256(Path(__file__).read_bytes()).hexdigest(),
          "contract_sha256": hashlib.sha256(contract_path.read_bytes()).hexdigest()}
output.write_text(json.dumps(report, indent=2, sort_keys=True) + "\n")
print(json.dumps({"passed": True, "cases": len(rows), "module_sha256": report["module_sha256"]}))
