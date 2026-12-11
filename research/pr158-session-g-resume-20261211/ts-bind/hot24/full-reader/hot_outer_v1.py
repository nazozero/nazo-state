#!/usr/bin/env python3
"""Independent Hot24 original artifact audit; never executes or adopts product.

Identity and implementation hashes must be published before the first actual
artifact audit. All successful, adverse, unknown and interrupted prefixes stay
in the report. Source failures do not suppress available numerical raw evidence.
"""
import argparse
import datetime as dt
import importlib.util
import json
from pathlib import Path, PurePosixPath
import sys

sys.dont_write_bytecode = True
from hot_evidence_v1 import (CachedStreamEvidence, ZipEvidence, decode_json,
                             file_identity, need, sha)
from hot_source_v1 import BASE, CANDIDATE, MEASUREMENT, PREFIX, Sources, stripped_taskset
from hot_functional_v1 import Functional

METRICS_SHA = "045ba3976490ae60c5010beadcf0add87343a02afe711e2211d8c79cb55d61d7"
OBJECTS_SHA = "3a818cdfabb3a9f20a8cc104f6406e03434b1079997a5666535cddefbd6ea69d"
DECLARED = ["build-baseline", "build-candidate", "untimed"] + [f"cells/{i:02d}/{p}" for i in range(24) for p in ("aa", "ab")]


def module(path, expected, name):
    need(file_identity(path)["sha256"] == expected, "exact frozen independent module: " + name)
    spec = importlib.util.spec_from_file_location(name, path)
    value = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(value)
    return value


def checked_json(path, expected):
    body = Path(path).read_bytes()
    need(sha(body) == expected, "exact original metadata/identity file")
    return decode_json(body)


def command_union(evidence):
    starts = {x[:-len("/command.json")] for x in evidence.names if x.endswith("/command.json")}
    ends = {x[:-len("/completion.json")] for x in evidence.names if x.endswith("/completion.json")}
    rows, failures = {}, []
    for folder in sorted(starts | ends):
        row = dict(path=folder, started=folder in starts, finished=folder in ends)
        try:
            a = evidence.json(folder + "/command.json") if folder in starts else None
            b = evidence.json(folder + "/completion.json") if folder in ends else None
            row.update(pid=(b or a).get("pid"), exit_code=None if b is None else b.get("exit_code"),
                       timed_out=None if b is None else b.get("timed_out", False),
                       launch=a, completion=b)
            if a is not None and b is not None:
                need(all(b.get(k) == v for k,v in a.items()), "original command/completion fields disagree")
            if a is None or b is None:
                row["unresolved"] = "missing original launch or completion; finished time not invented"
            elif b.get("timed_out", False) or (b.get("exit_code") not in (0, -9)):
                row["failure"] = "actual nonzero exit/timeout"
            elif b.get("exit_code") == -9:
                need(b.get("actual_stop_signal") == "SIGKILL"
                     and b.get("binary", {}).get("role") == "server", "negative exit is only expected source-bound server SIGKILL")
            if folder + "/stderr.log" in evidence.names:
                row["stderr"] = evidence.body(folder + "/stderr.log")
        except Exception as error:
            row["verification_error"] = repr(error)
        if any(k in row for k in ("unresolved", "failure", "verification_error")):
            failures.append({k: v for k,v in row.items() if k not in ("launch", "completion")})
        rows[folder] = row
    return dict(started_count=len(starts), completed_count=len(ends), original_commands=rows,
                failures=failures, orphan_starts=sorted(starts-ends), orphan_completions=sorted(ends-starts))


def original_state(e, identity, check):
    state = e.json("result.json")
    check(state["schema"] == "pr158.g.ts-bind.hot24.v1" and state["study_sha"] == identity["active_sha"]
          and state["study_tree"] == identity["active_tree"] and state["baseline"] == BASE
          and state["candidate"] == CANDIDATE and state["measurement_sha256"] == MEASUREMENT,
          "original terminal state binds exact published study/product/measurement")
    check(type(state["complete"]) is bool and state["adopt"] is False, "original study never silently adopted product")
    names = [x["name"] for x in state["stages"]]
    check(len(names) == len(set(names)) and all(x in DECLARED for x in names), "no duplicate or undeclared original stages")
    check([DECLARED.index(x) for x in names] == sorted(DECLARED.index(x) for x in names), "original declared stage order")
    skip = [f"cells/{x['cell_index']:02d}/ab" for x in state["skipped"]]
    check(len(skip) == len(set(skip)) and not set(skip) & set(names) and all(x in DECLARED for x in skip), "exact separately preserved own-AA skips")
    complete = {x["name"] for x in state["stages"] if x.get("complete") is True}
    check(state["uncompleted"] == [x for x in DECLARED if x not in complete | set(skip)], "entire original uncompleted remainder, no omitted failure")
    if state["complete"]:
        check(state["uncompleted"] == [] and state["status"] == ("complete_with_inconclusive_cells" if skip else "complete"), "original completed state and unknown-skip status agree")
    else:
        check(state["status"] in ("preparing", "measuring", "failed_prefix_preserved"), "original incomplete/failed state is preserved")
    check(state["lock"]["mode"] == "exclusive-nonblocking" and state["lock"]["physical_host_exclusive"] is False,
          "logical process-family heavy lock without physical host claim")
    return state


def verify_observation_lifetimes(processes, plan, check, expected_observations=None):
    """Order entire observed process families in the frozen measurement roster.

    UTC is compared only with UTC. Missing process timestamps stay unknown; an
    expected-but-unparsed observation never acquires a zero-sized interval.
    Without an expected roster this function proves only the supplied prefix.
    """
    roster = [f"cells/{i:02d}/{phase}/pair-{pair}-{position}-{role}"
              for i, _ in enumerate(plan["cells_in_order"])
              for phase in ("aa", "ab")
              for pair, order in enumerate(plan["pair_order"])
              for position, role in enumerate(order)]
    check(len(roster) == len(set(roster)), "unique frozen observation lifetime roster")
    positions = {name: i for i, name in enumerate(roster)}
    groups = {}
    for name, process in processes.items():
        if not name.startswith("cells/"):
            continue
        parts = name.split("/")
        folder = "/".join(parts[:4])
        check(len(parts) > 4 and folder in positions, "process belongs to a declared observation lifetime")
        groups.setdefault(folder, []).append((name, process))
    if expected_observations is None:
        selected = set(groups)
    else:
        check(isinstance(expected_observations, (list, tuple))
              and len(expected_observations) == len(set(expected_observations))
              and all(x in positions for x in expected_observations),
              "expected observations are a unique subset of the frozen lifetime roster")
        selected = set(expected_observations)
        check(set(groups) <= selected, "no parsed process outside the actual expected observation roster")
    intervals, unknown, previous = [], [], None
    for folder in sorted(selected, key=positions.__getitem__):
        children = groups.get(folder, [])
        if not children:
            unknown.append(dict(directory=folder, reason="expected original observation has no parsed process"))
            continue
        times, missing = [], []
        for name, process in children:
            try:
                start, end = (dt.datetime.fromisoformat(process[key]) for key in ("started_at", "ended_at"))
                if any(x.tzinfo is None or x.utcoffset() is None for x in (start, end)):
                    raise ValueError("timezone missing")
            except (KeyError, ValueError, TypeError) as error:
                missing.append(dict(process=name, reason="original aware UTC lifetime unavailable: " + str(error)))
                continue
            check(start <= end, "actual observation child UTC lifetime is ordered")
            times.append((start, end))
        if missing:
            unknown.append(dict(directory=folder, reason="one or more original child UTC lifetimes unavailable", processes=missing))
            continue
        start, end = min(x[0] for x in times), max(x[1] for x in times)
        check(previous is None or previous[1] <= start,
              "entire consecutive observation process lifetimes do not overlap in frozen order")
        intervals.append(dict(directory=folder, started_at=start.isoformat(), ended_at=end.isoformat(),
                              process_count=len(children)))
        previous = (folder, end)
    return dict(observed_observations=len(groups), intervals=intervals, unknown=unknown,
                coverage_expected=expected_observations is not None,
                verified_for_observed=bool(groups) and not unknown,
                clock_scope="aware UTC process family bounds; no UTC/monotonic subtraction")


def verify_command_roster(sources, functional, commands, state, check):
    """Bind every original launch/completion, including optional native fetches."""
    rows = commands["original_commands"]
    fetches = []
    refs = {BASE, CANDIDATE, sources.cfg["products"]["old_failed_fixture_candidate"]}
    refs.update(x["commit"] for x in sources.cfg["inheritance"].values())
    for folder in sorted(rows):
        if not folder.startswith("fetch/"):
            continue
        ref = folder[len("fetch/"):]
        check(ref in refs, "native fetch is an exact required frozen source snapshot")
        row = rows[folder]
        if not row.get("started") or not row.get("finished"):
            continue
        done = sources.command(folder, expected=["git", "fetch", "--no-tags", "origin", ref],
                               cwd=sources.study_root, own_group=True)
        check(0 < done["timeout_seconds"] <= 180, "original native fetch bounded by its frozen source budget")
        check(done["ended_ns"] <= sources.commands["source-preflight-command"]["started_ns"],
              "actual source fetch precedes original source preflight")
        fetches.append(folder)
    classified = set(sources.commands) | set(functional.processes)
    classified.update("commands/" + x for x in DECLARED)
    unclassified = sorted(set(rows) - classified)
    absent = sorted((set(sources.commands) | set(functional.processes)) - set(rows))
    check(not absent, "every independently validated process has original launch/completion membership")
    if state["complete"]:
        check(not unclassified and not commands["failures"],
              "complete original command roster has no unclassified, failed, or orphan command")
    return dict(observed_commands=len(rows), classified_commands=len(set(rows) & classified),
                validated_fetches=fetches, unclassified_commands=unclassified,
                complete_for_observed=not unclassified and not commands["failures"])


def schedule(e, sources, functional, metrics, commands, state, check):
    """Cross-stage and child lifetime proof absent from the metrics submodule."""
    rows, present = commands["original_commands"], []
    for name in DECLARED:
        folder = "commands/" + name
        if folder in rows:
            present.append(name)
            row = rows[folder]
            if not row.get("started") or not row.get("finished"):
                continue
            done = row["completion"]
            if name.startswith("build-"):
                continue
            argv = stripped_taskset(done["argv"])
            expected = [sources.study_root + "/" + PREFIX + "observe.py", "--output", sources.output_root,
                        "--folder", name, "--action", "untimed" if name == "untimed" else "cell"]
            if name != "untimed":
                _, number, phase = name.split("/")
                expected += ["--cell", str(int(number)), "--phase", phase]
            check(argv[1:] == expected and done["cwd"] == sources.study_root, "actual complete outer stage argv/cwd")
            check(done["own_process_group"] is True and done["inherited_process_group"] is None
                  and done["affinity_cpus"] == sources.report["run_config"]["affinity"]["controller"]
                  and 0 < done["timeout_seconds"] <= 360, "original owned stage group/controller affinity/frozen budget")
    ended = None
    for name in present:
        row = rows["commands/" + name]
        a, b = row.get("launch"), row.get("completion")
        if a is None:
            continue
        check(ended is None or a["started_ns"] >= ended, "global build/untimed/24-cell AA/AB process sequence has no overlap or reordered stages")
        if b is not None:
            ended = b["ended_ns"]
    for name, process in functional.processes.items():
        if name.startswith("untimed/"):
            parent = "commands/untimed"
        else:
            parent = "commands/" + "/".join(name.split("/")[:3])
        outer = rows[parent]["completion"]
        started = process.get("launch_ns", process.get("started_ns"))
        if started is not None:
            check(outer["started_ns"] <= started <= process["ended_ns"] <= outer["ended_ns"], "actual descendant entire lifetime belongs to its declared outer stage")
        else:
            check(dt.datetime.fromisoformat(outer["started_at"]) <= dt.datetime.fromisoformat(process["started_at"])
                  <= dt.datetime.fromisoformat(process["ended_at"]) <= dt.datetime.fromisoformat(outer["ended_at"]), "actual reopen descendant UTC lifetime belongs to its declared stage")
    for cell in metrics["cells"]:
        i = cell["index"]
        aa, ab = cell["stages"]["aa"], cell["stages"]["ab"]
        if ab["present"]:
            check(aa["recomputed"]["numeric_aa_stable"] and aa["recomputed"]["outer_gates"] is True,
                  "AB is supported by its own independently complete functional/source/AA gate")
        if cell["aa_to_ab"]["skip_record_present"]:
            check(not ab["present"] and not aa["recomputed"]["numeric_aa_stable"], "only same-cell failed/unknown AA causes an explicit AB skip")
        for phase in ("aa", "ab"):
            stage = cell["stages"][phase]
            name = f"cells/{i:02d}/{phase}"
            if stage.get("producer_complete_claim") is True:
                check("commands/" + name in rows and rows["commands/" + name]["completion"]["exit_code"] == 0,
                      "completed observation stage has actual successful outer process")
    expected_observations = [row["directory"] for cell in metrics["cells"]
                             for phase in ("aa", "ab")
                             for row in cell["stages"][phase]["observations"] if row["present"]]
    lifetimes = verify_observation_lifetimes(functional.processes, sources.cfg["measurement"], check,
                                            expected_observations=expected_observations)
    command_roster = verify_command_roster(sources, functional, commands, state, check)
    if state["complete"]:
        declared = {x["name"] for x in state["stages"]}
        check(set(present) == declared and not commands["failures"], "all original completed stages have complete successful process evidence; no orphan launch")
        check(all(x["complete"] is True for x in state["stages"]), "no failed stage promoted by root completed flag")
        check(not lifetimes["unknown"] and lifetimes["verified_for_observed"],
              "completed original process schedule has every expected observation lifetime")
    return dict(observed_outer_stages=present, actual_child_lifetimes=len(functional.processes),
                cross_stage_order_verified=True, build_untimed_timing_separation_verified=True,
                command_roster=command_roster, observation_lifetimes=lifetimes)


def audit(args, report):
    identity = checked_json(args.identity, args.identity_sha256)
    download = checked_json(args.download_receipt, args.download_sha256)
    api = checked_json(args.api_metadata, args.api_sha256)
    report["identity"] = identity
    records = [x for x in api["artifacts"] if x["id"] == download["artifact_id"]]
    need(len(records) == 1, "one exact original artifact in API metadata")
    record = records[0]
    need(record["workflow_run"]["head_sha"] == download["head_sha"] == identity["active_sha"]
         and record["workflow_run"]["id"] == download["run"] == identity["run_id"]
         and record["size_in_bytes"] == download["bytes"]
         and record["digest"] == "sha256:" + download["sha256"], "exact independently supplied original GitHub run/archive identity")
    report["original_artifact"] = {k: download[k] for k in ("run", "job", "head_sha", "artifact_id", "path", "bytes", "sha256")}
    e = (CachedStreamEvidence(args.cache_directory, args.stream_proof, args.stream_proof_sha256)
         if args.cache_directory is not None else ZipEvidence(download["path"], download))
    if args.cache_directory is not None:
        need(e.stream_proof["artifact_id"] == download["artifact_id"]
             and e.stream_proof["archive_sha256"] == download["sha256"], "original inherited one-stream cache proof identity")
    report["evidence_scope"] = e.scope
    report["original_member_count"] = len(e.names)
    checks = {"outer": 0, "native_git": 0}
    def check(value, label):
        checks["outer"] += 1
        need(value, label)
    objects_module = module(args.objects_helper, OBJECTS_SHA, "hot_native_objects")
    def git_check(value, label):
        checks["native_git"] += 1
        need(value, label)
    objects_module.check = git_check
    objects = objects_module.Objects(args.repo, cached={"path": str(args.source_cache), "sha256": args.source_cache_sha256})
    sources = Sources(e, objects, identity)
    functional = None
    try:
        state = original_state(e, identity, check)
        report["original_terminal_state"] = state
        report["commands"] = command_union(e)
        report["source"] = sources.report
        try:
            sources.run()
        except Exception as error:
            sources.report["unknown"].append(repr(error))
            report["verification_errors"].append(dict(scope="source_or_build", error=repr(error)))
        refs = {}
        if sources.report["complete"]:
            functional = Functional(e, sources.report, sources.cfg)
            report["functional"] = dict(oracle=None, native_controls=[], observations=[], errors=functional.errors)
            try:
                report["functional"]["oracle"] = functional.oracle_control()
                records = []
                for arm in ("baseline", "candidate"):
                    for i, cell in enumerate(sources.cfg["measurement"]["native_control"]["functional_cases"]):
                        folder = f"untimed/native-{arm}-{i}"
                        value = functional.kv(folder, cell, arm, cell["ms"], untimed=True)
                        report["functional"]["native_controls"].append(dict(directory=folder, **value))
                        records.append(e.json(folder + "/result.json"))
                untimed = e.json("untimed/result.json")
                ids = {arm: sources.report["aliases"][arm + "/native-driver"]["sha256"] for arm in ("baseline", "candidate")}
                check(untimed["complete"] is True and untimed["not_performance"] is True
                      and untimed["native_controls"] == records and untimed["actual_native_elf_sha256"] == ids
                      and untimed["identity_equal"] is (len(set(ids.values())) == 1), "all four original untimed Native controls and actual ELF identity")
                report["functional"]["untimed_gate"] = True
            except Exception as error:
                functional.errors.append(dict(directory="untimed", error=repr(error)))
                report["functional"]["untimed_gate"] = False
            plan = sources.cfg["measurement"]
            for i, cell in enumerate(plan["cells_in_order"]):
                for phase in ("aa", "ab"):
                    for pair, order in enumerate(plan["pair_order"]):
                        for position, role in enumerate(order):
                            folder = f"cells/{i:02d}/{phase}/pair-{pair}-{position}-{role}"
                            if not any(x.startswith(folder + "/") for x in e.names):
                                continue
                            arm = plan[phase + "_roles"][role]
                            ref = dict(source_arm=arm, independent_functional_gate=None, source_gate=None)
                            refs[folder] = ref
                            if folder + "/result.json" not in e.names:
                                report["functional"]["observations"].append(dict(directory=folder, complete=False, unknown="original observation interrupted before final evidence"))
                                continue
                            try:
                                row = e.json(folder + "/result.json")
                                check(row["pair"] == pair and row["position"] == position and row["role"] == role
                                      and row["phase"] == phase and row["actual_source"] == sources.cfg["products"][arm]["sha"], "exact ordinary observation original role/source identity")
                                method = functional.kv if cell["facet"] == "idle-kv" else functional.ts
                                value = method(folder, cell, arm, plan[phase + "_ms"])
                                binary = value.pop("binary")
                                ref.update(independent_functional_gate=True, source_gate=True,
                                           elf_identity={k: binary[k] for k in ("sha256", "bytes", "role", "source_arm")})
                                report["functional"]["observations"].append(dict(directory=folder, complete=True, **value))
                            except Exception as error:
                                ref.update(independent_functional_gate=False, source_gate=False)
                                functional.errors.append(dict(directory=folder, error=repr(error)))
                                report["functional"]["observations"].append(dict(directory=folder, complete=False, error=repr(error)))
            report["functional"]["checks"] = functional.checks
            if functional.errors:
                report["verification_errors"].append(dict(scope="functional", failed_observations=len(functional.errors)))
        else:
            report["functional"] = dict(complete=False, unknown="actual two-arm source/compiler/ELF gate incomplete", observations=[])
        metric = module(args.metrics_module, METRICS_SHA, "independent_hot_metrics")
        contract = sources.cfg if sources.cfg is not None else e.json("measurement-contract.json")
        report["metrics"] = metric.audit_metrics(e, contract, refs)
        if not report["metrics"]["no_arithmetic_verification_errors"]:
            report["verification_errors"].append(dict(scope="metrics", errors=report["metrics"]["verification_error_count"]))
        if sources.report["complete"] and functional is not None:
            try:
                report["schedule"] = schedule(e, sources, functional, report["metrics"], report["commands"], state, check)
            except Exception as error:
                report["verification_errors"].append(dict(scope="whole_original_schedule", error=repr(error)))
        report["original_run_complete"] = state["complete"]
        report["observed_counts"] = dict(build_processes=sum(x in report["commands"]["original_commands"] for x in ("commands/build-baseline", "commands/build-candidate")),
            actual_ELF_members=sum(x.startswith("bodies/") for x in e.names),
            original_measured_launches=sum(x.startswith("cells/") and x.endswith("/measurement") and r["started"]
                                         for x,r in report["commands"]["original_commands"].items()),
            original_AA_stage_launches=sum(x.startswith("commands/cells/") and x.endswith("/aa") and r["started"] for x,r in report["commands"]["original_commands"].items()),
            original_AB_stage_launches=sum(x.startswith("commands/cells/") and x.endswith("/ab") and r["started"] for x,r in report["commands"]["original_commands"].items()))
    finally:
        try:
            report["inventory"] = e.inventory()
        except Exception as error:
            report["verification_errors"].append(dict(scope="original_inventory_CRC_hash", error=repr(error)))
        report["member_failures"] = dict(e.member_failures)
        report["member_streams_attempted"] = len(e.attempted)
        report["member_proofs_completed"] = len(e.proofs)
        report["checks"] = dict(checks, evidence=e.checks, source=sources.checks,
            functional=0 if functional is None else functional.checks,
            metrics=report.get("metrics", {}).get("checks", 0))
        report["total_checks"] = sum(report["checks"].values())
        report["source_cache_delta"] = dict(previous=objects.cached_entries, new=objects.new_entries, total=len(objects.digests))
        with args.cache_output.open("x") as stream:
            stream.write(json.dumps(dict(schema="pr158.session-g.native-git-blob-digests.v1", entries=objects.digests), sort_keys=True, separators=(",", ":")) + "\n")
        report["new_source_cache"] = dict(path=str(args.cache_output), **file_identity(args.cache_output))
        e.close()
    report["audit_verified"] = not report["verification_errors"]
    metrics = report.get("metrics", {})
    complete = (report["audit_verified"] and report.get("original_run_complete") is True
                and sources.report["complete"] and report["functional"].get("untimed_gate") is True
                and not report["commands"]["failures"] and not metrics.get("unresolved_cells", [None]))
    report["complete_hot_evidence"] = complete
    report["all_frozen_hot_gates_passed"] = complete and not metrics.get("negative_cells", [None])
    report["decision"] = "independently verified evidence, integration decision remains with A/root" if report["all_frozen_hot_gates_passed"] else "HOLD: preserved adverse, unknown, incomplete, or failed evidence"


def main():
    p = argparse.ArgumentParser(description=__doc__)
    for field in ("identity", "download-receipt", "api-metadata", "repo", "source-cache", "cache-output", "output", "objects-helper", "metrics-module"):
        p.add_argument("--" + field, type=Path, required=True)
    for field in ("identity-sha256", "download-sha256", "api-sha256", "source-cache-sha256"):
        p.add_argument("--" + field, required=True)
    p.add_argument("--cache-directory", type=Path)
    p.add_argument("--stream-proof", type=Path)
    p.add_argument("--stream-proof-sha256")
    args = p.parse_args()
    need(not args.output.exists() and not args.cache_output.exists()
         and args.output.resolve() != args.cache_output.resolve(), "new independent report/cache paths required before original artifact read")
    need((args.cache_directory is None) == (args.stream_proof is None) == (args.stream_proof_sha256 is None), "complete optional inherited cache proof inputs")
    report = dict(schema="session-g.ts-hot.independent-outer-audit.v1", audit_verified=False,
        complete_hot_evidence=False, all_frozen_hot_gates_passed=False, adopt=False,
        product_execution=False, measurements_rerun=False, verification_errors=[],
        started_at=dt.datetime.now(dt.timezone.utc).isoformat(),
        metadata_inputs={name: dict(path=str(getattr(args, name)), sha256=getattr(args, key)) for name,key in
                         (("identity", "identity_sha256"), ("download_receipt", "download_sha256"), ("api_metadata", "api_sha256"), ("source_cache", "source_cache_sha256"))},
        source_repo=str(args.repo), implementation=file_identity(Path(__file__)))
    try:
        audit(args, report)
    except Exception as error:
        report["verification_errors"].append(dict(scope="outer", error=repr(error)))
        report["audit_verified"] = False
    finally:
        report["finished_at"] = dt.datetime.now(dt.timezone.utc).isoformat()
        args.output.parent.mkdir(parents=True, exist_ok=True)
        with args.output.open("x") as stream:
            stream.write(json.dumps(report, sort_keys=True, indent=2, allow_nan=False) + "\n")
    print(json.dumps({key: report.get(key) for key in ("audit_verified", "total_checks", "observed_counts", "complete_hot_evidence", "all_frozen_hot_gates_passed", "decision", "verification_errors")}))
    return 0 if report["audit_verified"] else 1


if __name__ == "__main__":
    sys.exit(main())
