#!/usr/bin/env python3
"""Replay the new parser against the exact failed R1 raw log, without product execution."""
import argparse
import hashlib
import json
from pathlib import Path

from cargo_messages import parse_cargo_output

def require(ok, message):
    if not ok:
        raise ValueError(message)

p = argparse.ArgumentParser()
p.add_argument("--archive", type=Path, required=True)
p.add_argument("--output", type=Path, required=True)
a = p.parse_args()
a.output.mkdir(parents=True, exist_ok=False)
execution_bytes = (a.archive / "execution.json").read_bytes()
require(hashlib.sha256(execution_bytes).hexdigest() ==
        "54e849ae21048edd6427e3c71cb72cd9fd2661ee305cf5c58ca5b054855268d5", "original execution identity differs")
execution = json.loads(execution_bytes)
require(execution["error"] == {"message": "Expecting value: line 1 column 2 (char 1)",
                              "type": "JSONDecodeError"}, "wrong original failure")
require(execution["diagnostic_execution_complete"] is False and not execution["probes"]
        and len(execution["stages"]) == 1 and execution["stages"][0]["runner"]["complete"]
        and execution["stages"][0]["runner"]["quiescent"]
        and execution["stages"][0]["runner"]["exit_code"] == 0,
        "original stage was not the completed normal build")
raw = (a.archive / "full-build/runner.stdout.log").read_bytes()
inventory = json.loads((a.archive / "inventory.json").read_text())
pin = inventory["files"]["full-build/runner.stdout.log"]
require(len(raw) == pin["bytes"] and hashlib.sha256(raw).hexdigest() == pin["sha256"],
        "original stdout body differs")
try:
    [json.loads(line) for line in raw.decode().splitlines() if line.strip()]
except json.JSONDecodeError:
    old_rejected = True
else:
    old_rejected = False
require(old_rejected, "original parser failure did not reproduce")
messages, annotations = parse_cargo_output(raw.decode())
require(annotations, "no actual verbose annotations found")
require([row.get("success") for row in messages if row["reason"] == "build-finished"] == [True],
        "original successful build-finished missing")
artifacts = [row for row in messages if row["reason"] == "compiler-artifact"]
require(artifacts and all(row["profile"]["test"] is False for row in artifacts),
        "old compiler stream includes test artifacts")
core = ["fixed-clock", "json", "key-watch", "persistence", "probabilistic",
        "replication", "search", "timeseries", "vector"]
service = ["cluster", "default", "json", "lua", "probabilistic", "replication",
           "search", "sentinel", "timeseries", "vector"]
selected = []
for name, kind, expected in [("nazo_state", ["lib"], core),
                              ("nazo_state_server", ["lib"], service),
                              ("nazo-state-server", ["bin"], service)]:
    rows = [r for r in artifacts if r["target"]["name"] == name and r["target"]["kind"] == kind]
    require(len(rows) == 1 and rows[0]["features"] == expected and rows[0]["fresh"] is False,
            "old normal compiler feature/freshness roster differs")
    selected.append(rows[0])
malformed = ["unclassified output\n", '{"reason":\n', "[]\n", "null\n"]
for text in malformed:
    try:
        parse_cargo_output(text)
    except ValueError:
        pass
    else:
        raise ValueError("new parser accepted malformed control")
result = {"schema": "timeseries-cargo-parser-original-raw-replay-r1", "complete": True,
          "original_parser_rejects_same_bytes": old_rejected, "new_parser_accepts_same_bytes": True,
          "raw": pin, "annotations": annotations, "message_count": len(messages),
          "compiler_artifact_count": len(artifacts), "selected_normal_records": selected,
          "malformed_controls_rejected": len(malformed), "product_executions": 0,
          "old_normal_ELF_body_verified": False, "old_two_peer_diagnosis_complete": False,
          "scope": "Parser/source-record replay only. Old ELF bodies were not archived or verified; new execution must rebuild fresh closures."}
(a.output / "replay.json").write_text(json.dumps(result, indent=2, sort_keys=True) + "\n")
print("CARGO_PARSER_REPLAY " + json.dumps({"complete": True, "messages": len(messages),
      "artifacts": len(artifacts), "annotations": annotations, "products_executed": 0,
      "original_parser_rejects": old_rejected, "malformed_controls_rejected": len(malformed)}, sort_keys=True))
