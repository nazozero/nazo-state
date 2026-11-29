#!/usr/bin/env python3
"""Replay the archived 145 base-only RUP trails; never run a SAT search.

First restore reviews/rank-cuts/preflight-raw.tar.xz into a work directory.
Pass that directory's validation subdirectory as the sole argument.
"""
import hashlib
import importlib.util
import json
import pathlib
import sys

root = pathlib.Path(__file__).resolve().parent
evidence = pathlib.Path(sys.argv[1])
spec = importlib.util.spec_from_file_location("cut_replay", root / "reviews/rank-cuts/verify_added_cuts_rup.py")
checker = importlib.util.module_from_spec(spec)
spec.loader.exec_module(checker)
expected = {
    "base-rank-m4.cnf": "1755edca6b0c1a484f74c2656c79737be251985ae9188923569eb627b9cd7353",
    "cuts-m4-d1.cnf": "569f3586bb9d06a57863c3b9aba9e6e058f3419dd0206be9bd19c073357eee68",
    "rup-traces.json": "8f5924fcd749034c8a9a0d6dc6e843a5ff77457436818961bfff07cd96d1570e",
}
observed = {name: hashlib.sha256((evidence / name).read_bytes()).hexdigest() for name in expected}
checker.require(observed == expected, "evidence identities differ from frozen reviewed artifacts")
variables, base = checker.read_cnf(evidence / "base-rank-m4.cnf")
aug_variables, augmented = checker.read_cnf(evidence / "cuts-m4-d1.cnf")
traces = json.loads((evidence / "rup-traces.json").read_bytes())
checker.require(variables == aug_variables == 1053, "wrong variable count")
checker.require(len(base) == 31579 and len(augmented) == 31724 and len(traces) == 145, "wrong clause count")
checker.require(augmented[:len(base)] == base, "base clause sequence changed")
for index, (cut, record) in enumerate(zip(augmented[len(base):], traces, strict=True), 1):
    checker.require(record["cut_index"] == index and tuple(record["cut"]) == cut, "trace/candidate mismatch")
    checker.replay_rup(variables, base, cut, record["proof"])
print(json.dumps({
    "base_cnf_sha256": observed["base-rank-m4.cnf"],
    "augmented_cnf_sha256": observed["cuts-m4-d1.cnf"],
    "trace_sha256": observed["rup-traces.json"],
    "replayer_sha256": hashlib.sha256((root / "reviews/rank-cuts/verify_added_cuts_rup.py").read_bytes()).hexdigest(),
    "wrapper_sha256": hashlib.sha256(pathlib.Path(__file__).read_bytes()).hexdigest(),
    "accepted_cuts": len(traces),
    "propagated_literals": sum(len(row["proof"]["unit_steps"]) for row in traces),
    "producer_or_solver_run": False,
    "conclusion": "all exact added clauses follow independently from the base; no satisfiability verdict",
}, indent=2))
