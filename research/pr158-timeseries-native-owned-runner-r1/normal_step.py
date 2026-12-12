#!/usr/bin/env python3
"""Run the unchanged normal diagnostic and retain its exact expected-negative exit."""
import argparse
import json
from pathlib import Path
import subprocess
import sys
import run as normal
from owned import require, save

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("--arm", choices=tuple(normal.SOURCES), required=True)
parser.add_argument("--repo", type=Path, required=True)
parser.add_argument("--target", type=Path, required=True)
parser.add_argument("--output", type=Path, required=True)
args = parser.parse_args()
command = [sys.executable, "-B", str(Path(__file__).with_name("run.py")),
           "--arm", args.arm, "--repo", str(args.repo.resolve()),
           "--target", str(args.target.resolve()), "--output", str(args.output.resolve()),
           "--execute"]
completed = subprocess.run(command, check=False)
public = args.output.resolve().with_name(args.output.name + "-public")
receipt = json.loads((public / "execution.json").read_text())
result = dict(original_command=command, original_exit=completed.returncode,
              arm=args.arm, diagnostic_execution_complete=receipt.get("diagnostic_execution_complete"),
              all_owned_stages_quiescent=receipt.get("all_owned_stages_quiescent"),
              state=receipt.get("state"), product_contract_passed=receipt.get("product_contract_passed"),
              expected_negative_observed=receipt.get("expected_negative_observed"),
              original_receipt_sha256=normal.digest(public / "execution.json"))
save(public / "wrapper-result.json", result)
print("NATIVE_TS_NORMAL_RESULT " + json.dumps(result, sort_keys=True), flush=True)
require(result["diagnostic_execution_complete"] is True
        and result["all_owned_stages_quiescent"] is True, "normal diagnostic incomplete")
if args.arm == "parent":
    require(completed.returncode == 1 and result["state"] == "counterexample-observed"
            and result["product_contract_passed"] is False
            and result["expected_negative_observed"] is True,
            "parent expected negative not exactly captured")
else:
    require(completed.returncode == 0 and result["state"] == "lua-dependency-hypothesis-refuted"
            and result["product_contract_passed"] is True
            and result["expected_negative_observed"] is False,
            "candidate did not pass the original complete contract")
