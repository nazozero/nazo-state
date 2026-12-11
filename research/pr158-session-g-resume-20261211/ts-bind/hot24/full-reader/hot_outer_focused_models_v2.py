#!/usr/bin/env python3
"""Focused follow-up to preserved first fixture error and command-roster gap.

No original artifact, product, service, benchmark or network is accessed.
Already executed source, lifetime, RESP/public-query and metrics cases are not
rerun. Snapshot negatives require the intended semantic ValueError; fixture
KeyError/TypeError exceptions never count as a successful rejection.
"""
import argparse
import datetime as dt
import json
from pathlib import Path
import re
import sys
from types import SimpleNamespace

sys.dont_write_bytecode = True
from hot_evidence_v1 import file_identity, need
from hot_outer_models_v1 import Model, ROOT, snapshot_model, state_model, pack
from hot_outer_v1 import DECLARED, schedule, verify_command_roster
from hot_source_v1 import BASE, CANDIDATE, PREFIX, Sources

FROZEN = {
    "hot_source_v1.py": "6c6bb85181fdfde6ab77e23c93af0231caf2fcd9cab1d71837c95faefc763057",
    "hot_outer_v1.py": "970200bb4993eda0d0ee9598bebc73bbf419d9c681d135cb4101e72f0c7f03c7",
    "hot_functional_v1.py": "68ccf24ccc7a968a0b355a12fe9249483df70b1baeb7be241683a2eeba3da3b6",
    "hot_resp_v1.py": "0bb00ffc2bfafde42ddb2a8736f429f786acfeb1cedd79982c983f469a896aed",
    "hot_evidence_v1.py": "cca917cfcce749f9fe94f625c680d0ed5b42f2f9440c560243920042a63a1c14",
    "hot_outer_models_v1.py": "41630b5496c3d8916861b9dda4aa4912b393c3cba01808ee15b53b8898e30b31",
}
ZERO = dt.datetime(2026, 12, 11, tzinfo=dt.timezone.utc)


def stamp(n):
    return (ZERO + dt.timedelta(microseconds=n)).isoformat()


def snapshot_case(kind=None):
    context = snapshot_model(**({kind: True} if kind else {}))
    answer = context.snapshot("snapshot", [0])
    need(len(answer) == 6 and len(context.capture_periods) == 13,
         "positive snapshot includes helper and all six keys")
    return {"checks": context.checks, "keys": len(answer), "capture_records": len(context.capture_periods)}


def changed_snapshot():
    old = snapshot_model().snapshot("snapshot", [0])
    return snapshot_model(dump_prefix=b"new-dump-").snapshot("snapshot", [0], old)


def schedule_fixture():
    source = Sources(Model({}), None, {})
    source.study_root, source.output_root = "/original/repo", ROOT
    source.report = {"run_config": {"affinity": {"controller": [3]}}}
    order = [["candidate", "control"], ["control", "candidate"],
             ["control", "candidate"], ["candidate", "control"],
             ["candidate", "control"], ["control", "candidate"]]
    plan = {"cells_in_order": [{} for _ in range(24)], "pair_order": order}
    source.cfg = {"measurement": plan, "products": {"old_failed_fixture_candidate": "f" * 40},
                  "inheritance": {"shared": {"commit": "e" * 40}}}
    commands, processes = {}, {}
    for i, name in enumerate(DECLARED):
        start = (i + 1) * 10000
        argv = ["python3", source.study_root + "/" + PREFIX + "observe.py", "--output", ROOT,
                "--folder", name, "--action", "untimed" if name == "untimed" else "cell"]
        if name.startswith("cells/"):
            _, number, phase = name.split("/")
            argv += ["--cell", str(int(number)), "--phase", phase]
        launch = dict(argv=argv, cwd=source.study_root, own_process_group=True,
                      inherited_process_group=None, affinity_cpus=[3], timeout_seconds=360,
                      started_ns=start, started_at=stamp(start), pid=200 + i)
        done = dict(launch, ended_ns=start + 1000, ended_at=stamp(start + 1000), exit_code=0)
        commands["commands/" + name] = dict(started=True, finished=True, launch=launch, completion=done)
        if name.startswith("build-"):
            source.commands["commands/" + name] = done
        if name.startswith("cells/"):
            for pair, roles in enumerate(order):
                for position, role in enumerate(roles):
                    folder = name + f"/pair-{pair}-{position}-{role}/measurement"
                    at = start + 10 + (pair * 2 + position) * 50
                    child = dict(started_ns=at, ended_ns=at + 30,
                                 started_at=stamp(at), ended_at=stamp(at + 30), pid=1000 + len(processes))
                    processes[folder] = child
                    commands[folder] = dict(started=True, finished=True,
                                            launch=dict(started_ns=at), completion=dict(child, exit_code=0))
    preflight = dict(started_ns=100, ended_ns=200, pid=100)
    source.commands["source-preflight-command"] = preflight
    commands["source-preflight-command"] = dict(started=True, finished=True,
        launch={"started_ns": 100}, completion=dict(preflight, exit_code=0))
    cells = []
    for i in range(24):
        stages = {}
        for phase in ("aa", "ab"):
            observations = [dict(directory=f"cells/{i:02d}/{phase}/pair-{pair}-{pos}-{role}", present=True)
                            for pair, roles in enumerate(order) for pos, role in enumerate(roles)]
            stages[phase] = dict(present=True, producer_complete_claim=True, observations=observations,
                recomputed={"numeric_aa_stable": True, "outer_gates": True})
        cells.append(dict(index=i, stages=stages, aa_to_ab={"skip_record_present": False}))
    _, state = state_model(True)
    return source, SimpleNamespace(processes=processes), {"cells": cells}, {
        "original_commands": commands, "failures": []}, state


def command_case(kind):
    source, functional, metrics, commands, state = schedule_fixture()
    if kind in ("extra-success", "partial-extra", "orphan-start"):
        name = "surprise/command"
        commands["original_commands"][name] = dict(started=True, finished=kind != "orphan-start",
            launch={"started_ns": 5}, completion=None if kind == "orphan-start" else {"ended_ns": 6, "exit_code": 0})
        if kind == "orphan-start":
            commands["failures"].append({"path": name, "unresolved": "missing original completion"})
        if kind == "partial-extra":
            state["complete"] = False
    if kind == "missing-validated-command":
        del commands["original_commands"]["source-preflight-command"]
    if kind.startswith("fetch-"):
        ref = BASE if kind != "fetch-undeclared" else "a" * 40
        folder = "fetch/" + ref
        start = dict(argv=["git", "fetch", "--no-tags", "origin", ref], cwd=source.study_root,
                     pid=77, started_ns=1, own_process_group=True, inherited_process_group=None,
                     timeout_seconds=180)
        if kind == "fetch-wrong-cwd": start["cwd"] = "/unrelated"
        if kind == "fetch-wrong-argv": start["argv"][2] = "--all"
        if kind == "fetch-over-budget": start["timeout_seconds"] = 181
        end = dict(start, ended_ns=2 if kind != "fetch-after-preflight" else 101, exit_code=0, timed_out=False)
        source.e = Model({folder + "/command.json": pack(start), folder + "/completion.json": pack(end)})
        commands["original_commands"][folder] = dict(started=True, finished=True, launch=start, completion=end)
    answer = schedule(Model({}), source, functional, metrics, commands, state, need)
    if kind == "partial-extra":
        need(answer["command_roster"]["unclassified_commands"] == ["surprise/command"]
             and answer["command_roster"]["complete_for_observed"] is False,
             "partial command prefix preserves unknown instead of fabricating complete")
    else:
        need(answer["command_roster"]["complete_for_observed"] is True
             and len(answer["observation_lifetimes"]["intervals"]) == 576,
             "full frozen schedule and command roster positive")
    return {"classified": answer["command_roster"]["classified_commands"],
            "unknown": answer["command_roster"]["unclassified_commands"],
            "observation_intervals": len(answer["observation_lifetimes"]["intervals"])}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", required=True, type=Path)
    args = parser.parse_args()
    need(not args.output.exists(), "new first focused result path required")
    root = Path(__file__).parent
    report = dict(schema="session-g.ts-hot.outer-focused-models.v2", passed=False,
                  no_original_artifact_read=True, no_product_execution=True,
                  repeated_closed_model_suites=False, source_bindings={}, cases=[],
                  previous_first_attempt="outer-models-first.json",
                  fixture_correction="Only snapshot constructor receives measurement={} instead of an absent required key; original model source and first failure preserved.",
                  started_at=dt.datetime.now(dt.timezone.utc).isoformat(), model_source=file_identity(Path(__file__)))
    try:
        for name, expected in FROZEN.items():
            item = file_identity(root / name)
            need(item["sha256"] == expected, "exact frozen reader or corrected fixture: " + name)
            report["source_bindings"][name] = item
        def case(name, call, pattern=None):
            item = dict(name=name, expected="reject" if pattern else "accept", passed=False)
            try:
                value = call()
                item.update(actual="accept", result=value, passed=pattern is None)
            except ValueError as error:
                item.update(actual="semantic_value_error", error=str(error),
                            passed=pattern is not None and re.search(pattern, str(error)) is not None)
            except Exception as error:
                item.update(actual="unexpected_fixture_exception", error=repr(error))
            report["cases"].append(item)
        case("complete-helper-and-six-key-snapshot", snapshot_case)
        for kind, pattern in (("wrong_timestamp", "exact u64 timestamp"), ("wrong_bits", "exact finite f64 bits"),
                              ("wrong_dump", "helper and complete snapshot DUMP agree"),
                              ("bad_boundary", "actual helper boundaries")):
            case(kind, lambda k=kind: snapshot_case(k), pattern)
        case("full-original-DUMP-reopen-mismatch", changed_snapshot, "full original snapshot equals independent baseline")
        for kind, pattern in (
            ("complete", None), ("extra-success", "complete original command roster"),
            ("partial-extra", None), ("orphan-start", "complete original command roster"),
            ("missing-validated-command", "validated process has original launch"),
            ("fetch-valid", None), ("fetch-undeclared", "exact required frozen source"),
            ("fetch-wrong-cwd", "exact command cwd"), ("fetch-wrong-argv", "exact original argv"),
            ("fetch-over-budget", "frozen source budget"), ("fetch-after-preflight", "fetch precedes original source preflight")):
            case(kind, lambda k=kind: command_case(k), pattern)
        report["failed_cases"] = [x["name"] for x in report["cases"] if not x["passed"]]
        report["passed"] = not report["failed_cases"]
    except Exception as error:
        report["setup_error"] = repr(error)
    report["finished_at"] = dt.datetime.now(dt.timezone.utc).isoformat()
    with args.output.open("x") as stream:
        json.dump(report, stream, indent=2, sort_keys=True, allow_nan=False)
        stream.write("\n")
    print(json.dumps({"passed": report["passed"], "cases": len(report["cases"]),
                      "failed_cases": report.get("failed_cases"), "setup_error": report.get("setup_error")}))
    return 0 if report["passed"] else 1


if __name__ == "__main__":
    raise SystemExit(main())
