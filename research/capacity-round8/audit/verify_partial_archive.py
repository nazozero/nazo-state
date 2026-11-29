#!/usr/bin/env python3
"""Audit the sealed 253-observation Q8 prefix without relaxing the full gate.

This entry point imports only the independent verifier's pure evidence checks.
It never imports either runner, starts an engine, or changes the input archive.
Metadata may use .json.gz and raw streams may be in raw/ or raw.tar.gz.
"""
import argparse
from collections import Counter, defaultdict
import datetime
import gzip
import hashlib
import importlib.util
import json
from pathlib import Path
import sys
import tarfile

sys.dont_write_bytecode = True
HERE = Path(__file__).resolve().parent
SPEC = importlib.util.spec_from_file_location("q8_independent_evidence", HERE / "verify_results.py")
V = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(V)
SEALED = "38730090c7e428c1aeb50da96625d55e3ccbe0e085e902225ad576fd5b6fb31a"
ORIGINAL = "86e6fe9b73c137ff1db4cee7ad7fa6453e3b815191e5058b17fe6bb923d83e3b"
CONTROLLER = "87361552874aec09ccdf3b71557f294fc3af99307b78b62800543efc67670af4"
TERMINATION = "7a2acc3a86b80f5506f9eedf426135e91848d37e59d29932a8ce37202463f08e"
PREFIX, PRIOR, TOTAL = 253, 181, 342


def sha(data):
    return hashlib.sha256(data).hexdigest()


class Archive:
    def __init__(self, directory):
        self.directory = directory
        self.packed = {}
        self.archive_sha256 = None
        archives = [directory / name for name in ("raw.tar.gz", "raw.tar") if (directory / name).is_file()]
        V.demand(len(archives) <= 1, "ambiguous raw archives")
        if archives:
            self.archive_sha256 = sha(archives[0].read_bytes())
            with tarfile.open(archives[0]) as stream:
                for member in stream:
                    if member.isdir():
                        continue
                    V.demand(member.isfile() and member.name.startswith("raw/")
                             and ".." not in Path(member.name).parts, "unexpected raw archive member")
                    V.demand(member.name not in self.packed, "duplicate raw archive member")
                    self.packed[member.name] = stream.extractfile(member).read()
        self.disk = {str(p.relative_to(directory)): p for p in (directory / "raw").rglob("*") if p.is_file()}
        for name in self.disk.keys() & self.packed.keys():
            V.demand(self.disk[name].read_bytes() == self.packed[name], "raw directory/archive copies differ")

    def raw(self, name):
        return self.disk[name].read_bytes() if name in self.disk else self.packed[name]

    def names(self):
        return self.disk.keys() | self.packed.keys()


def paired_stats(values):
    return dict(V.distribution(values), below_one=sum(x < 1 for x in values),
                equal_one=sum(x == 1 for x in values), above_one=sum(x > 1 for x in values))


def audit(directory, original_directory=None):
    began = datetime.datetime.now(datetime.timezone.utc).isoformat()
    manifest_bytes = V.document_bytes(directory / "manifest.json")
    V.demand(sha(manifest_bytes) == SEALED, "input is not the sealed interruption snapshot")
    m, plan, schedule = (V.load(directory / name) for name in ("manifest.json", "plan.json", "schedule.json"))
    try:
        V.audit(directory, require_binaries=True)
    except AssertionError as error:
        full_rejection = str(error)
    else:
        raise AssertionError("the unchanged full verifier unexpectedly accepted an incomplete matrix")
    V.demand(full_rejection == "campaign is incomplete; no acceptance is claimed", "unexpected full gate result")
    V.demand(m["status"] == "running" and "stop_reason" not in m and "source_after" not in m,
             "original incomplete termination state was rewritten")
    V.demand(m["strict_original_campaign_complete"] is False, "missing original protocol qualification")
    jobs = V.independent_schedule(plan)
    V.same(schedule, jobs, "independent full planned schedule")
    V.same([r["job"] for r in m["runs"]], jobs, "actual planned records")
    V.demand(m["planned"] == len(m["runs"]) == TOTAL, "declared matrix coverage")
    V.demand(all(r["status"] == ("ok" if i < PREFIX else "not_started")
                 for i, r in enumerate(m["runs"])), "archive is not the exact continuous 253 prefix")
    transition_bytes = V.document_bytes(directory / "continuation-receipt.json")
    t = json.loads(transition_bytes)
    V.same(m["protocol_transition"], t, "protocol receipt copy")
    V.demand(sha(transition_bytes) == m["protocol_transition_sha256"], "protocol receipt hash")
    V.demand(t["kind"] == "explicit_tool_termination_recovery" and t["original_status"] == "running"
             and t["original_stop_reason"] is None, "original termination protocol changed")
    old_bytes = V.document_bytes(directory / "original-manifest.json")
    old = json.loads(old_bytes)
    V.demand(sha(old_bytes) == ORIGINAL == t["original_file_sha256"]["manifest.json"], "original manifest copy hash")
    V.demand(old["status"] == "running" and len(old["runs"]) == PRIOR
             and "source_after" not in old and "stop_reason" not in old, "original manifest was finalized retroactively")
    V.same(old["source_before"], m["source_before"], "original and continuation frozen identity")
    for name in ("plan.json", "schedule.json"):
        V.demand(sha(V.document_bytes(directory / name)) == t["original_file_sha256"][name], name + " original byte identity")
    V.demand(sha((directory / t["controller"]["copy"]).read_bytes()) == CONTROLLER == t["controller"]["sha256"],
             "reviewed controller copy hash")
    termination_bytes = V.document_bytes(directory / t["tool_termination_receipt"]["copy"])
    termination = json.loads(termination_bytes)
    V.demand(sha(termination_bytes) == TERMINATION == t["tool_termination_receipt"]["sha256"], "termination receipt copy hash")
    V.demand(termination["original_manifest_sha256"] == ORIGINAL, "termination binds another original")
    V.demand(t["remaining_proven_never_started"] == 160 and t["prefix_preserved"] == PRIOR,
             "prior uncertainty boundary changed")
    V.same(t["uncertain_prior_unarchived_attempt"]["job"], jobs[PRIOR], "uncertain prior job")
    V.demand(t["unknown_prior_queued_tail_seconds"] is None and t["unknown_prior_active_seconds"] is None,
             "unknown original timer was invented")
    V.same(t["predeclared_sensitivity"], termination["predeclared_sensitivity"], "fixed sensitivity rule")
    V.same(t["predeclared_sensitivity"]["exclude_pair_from_sensitivity_only"],
           [jobs[PRIOR-1]["id"], jobs[PRIOR]["id"]], "excluded complete pair")
    reserve = termination["checked_unix"] - termination["guard_receipt"]["released_unix"]
    V.same(t["unknown_activity_budget_reserve_seconds"], reserve, "conservative budget reserve")
    V.same(m["budget_accounted_active_seconds"], m["active_seconds"] + reserve, "accounted budget")
    V.same(m["active_seconds"], m["wall_seconds"] - m["queued_seconds"], "last recorded counters")
    V.demand(m["budget_accounted_active_seconds"] < plan["active_budget_seconds"], "last recorded active budget exceeded")
    first = m["source_before"]
    build_bytes = V.document_bytes(directory / "build-receipt.json")
    V.demand(sha(build_bytes) == first["build_receipt_sha256"] == t["build_receipt_sha256"], "build receipt copy hash")
    V.same(json.loads(build_bytes), first["build_receipt"], "build receipt content")
    V.same(first["build_receipt"]["source_before"], first["build_receipt"]["source_after"], "build-time source identity")
    for path, expected in first["build_receipt"]["source_before"].items():
        V.demand(first["inputs"][path] == expected, "compiled input differs from measurement input")
    V.demand(first["inputs"]["research/capacity-round8/run.py"] == t["frozen_runner_sha256"], "runner source identity")

    archive = Archive(directory)
    original_archive = Archive(original_directory) if original_directory else None
    if original_directory:
        V.demand(V.document_bytes(original_directory / "manifest.json") == old_bytes, "original directory manifest changed")
    expected_raw, rows_by_run, metric_runs = set(), {}, {}
    series = defaultdict(lambda: defaultdict(list))
    coverage = defaultdict(lambda: {"planned": [], "archived": []})
    vmhwm_decreases = []
    for index, (record, job) in enumerate(zip(m["runs"], jobs, strict=True)):
        cell = tuple(job[k] for k in ("condition", "engine", "policy", "mode"))
        coverage[cell]["planned"].append(job["repeat"] + 1)
        expected_class = ("archived_original" if index < PRIOR else
                          "recovery_after_possible_unarchived_attempt" if index == PRIOR else "first_attempt")
        V.demand(record["controller"] == ("original" if index < PRIOR else "continuation")
                 and record["attempt_class"] == expected_class, "record controller/attempt provenance")
        if index >= PREFIX:
            V.same(record, {"job": job, "status": "not_started", "controller": "continuation",
                           "attempt_class": "first_attempt", "reason": "pending_continuation"},
                   "unchanged pending suffix")
            continue
        coverage[cell]["archived"].append(job["repeat"] + 1)
        if index < PRIOR:
            without_labels = {k: val for k, val in record.items() if k not in {"controller", "attempt_class"}}
            V.same(without_labels, old["runs"][index], "original successful record preserved")
        V.demand(record["exit_code"] == 0 and record["termination"] is None and "error" not in record,
                 "archived prefix contains a failed attempt")
        binary = first["build_receipt"]["binaries"]["census" if job["mode"] == "census" else "normal"]["path"]
        argv = ["taskset", "-c", str(plan["cpu"]), binary]
        argv += [str(job[k]) for k in ("scenario", "engine", "layout", "policy", "n", "shards", "ops", "mode", "seed", "denom")]
        V.same(record["argv"], argv, "unchanged arguments " + job["id"])
        for channel, suffix in (("stdout", "stdout.jsonl"), ("stderr", "stderr.txt")):
            meta = record[channel]
            name = f"raw/{job['id']}.{suffix}.gz"
            V.demand(meta["path"] == name and name not in expected_raw, "duplicate/noncanonical raw path")
            expected_raw.add(name)
            packed = archive.raw(name)
            data = gzip.decompress(packed)
            V.demand(sha(packed) == meta["gzip_sha256"] and len(packed) == meta["gzip_bytes"], "gzip identity " + name)
            V.demand(sha(data) == meta["sha256"] and len(data) == meta["bytes"], "stream identity " + name)
            V.COUNTS["raw_streams"] += 1
            if index < PRIOR and original_archive:
                V.demand(original_archive.raw(name) == packed, "original raw copy changed " + name)
            if channel == "stderr":
                V.demand(data == b"", "successful observation has stderr")
                continue
            rows = [json.loads(line) for line in data.splitlines() if line.strip()]
            try:
                checked = V.check_rows(rows, job)
            except Exception as error:
                raise AssertionError(job["id"] + ": " + str(error)) from error
            rows_by_run[job["id"]] = checked
            previous_hwm = None
            for row in checked:
                phase = row["phase"] if row["kind"] == "phase" else "total"
                metrics = V.numeric_metrics(row)
                metric_runs[(*cell, phase, job["repeat"])] = metrics
                for key, val in metrics.items():
                    series[(*cell, phase)][key].append(val)
                hwm = row.get("memory", {}).get("vmhwm_kib") if isinstance(row.get("memory"), dict) else None
                if hwm is not None:
                    if previous_hwm is not None and hwm < previous_hwm:
                        vmhwm_decreases.append({"job": job["id"], "phase": phase, "before": previous_hwm, "after": hwm})
                    previous_hwm = hwm
    V.demand(archive.names() == expected_raw and len(expected_raw) == 506, "complete sealed raw stream set")
    if original_archive:
        V.demand(original_archive.names() == {record[channel]["path"] for record in old["runs"]
                                            for channel in ("stdout", "stderr")}, "original raw set changed")
    mode_counts = {mode: {"planned": sum(j["mode"] == mode for j in jobs),
                         "archived": sum(r["job"]["mode"] == mode for r in m["runs"][:PREFIX])}
                   for mode in ("throughput", "latency", "census")}
    V.same(mode_counts, {"throughput": {"planned": 190, "archived": 190},
                        "latency": {"planned": 114, "archived": 63},
                        "census": {"planned": 38, "archived": 0}}, "sealed mode coverage")
    cells = []
    for key, repeats in sorted(coverage.items()):
        item = dict(zip(("condition", "engine", "policy", "mode"), key))
        item.update(planned_repeats=sorted(repeats["planned"]), archived_repeats=sorted(repeats["archived"]))
        item["complete"] = item["planned_repeats"] == item["archived_repeats"]
        cells.append(item)
    summary_cells = [dict(zip(("condition", "engine", "policy", "mode", "phase"), key),
                          metrics={metric: V.distribution(values) for metric, values in sorted(fields.items())})
                     for key, fields in sorted(series.items()) if key[3] == "throughput"]
    pairs = []
    for condition in plan["conditions"]:
        variants = [tuple(v[k] for k in ("engine", "policy")) for v in condition["variants"]]
        comparisons = {(variants[0], target) for target in variants[1:]}
        if ("q8", "shrink") in variants:
            comparisons.add((("q8", "retain"), ("q8", "shrink")))
        for reference, target in sorted(comparisons):
            for mode, repeats in plan["repetitions"].items():
                if mode != "throughput":
                    continue
                for phase in (V.CAPACITY if condition["scenario"] == "capacity" else V.SWEEP) + ["total"]:
                    ratios, included = defaultdict(list), []
                    for repeat in range(repeats):
                        left = metric_runs.get((condition["id"], *reference, mode, phase, repeat))
                        right = metric_runs.get((condition["id"], *target, mode, phase, repeat))
                        if left is None or right is None:
                            continue
                        included.append(repeat + 1)
                        for metric in left.keys() & right.keys():
                            if left[metric] != 0:
                                ratios[metric].append(right[metric] / left[metric])
                    if included:
                        pairs.append({"condition": condition["id"], "reference": list(reference), "candidate": list(target),
                                      "mode": mode, "phase": phase, "paired_repeats": included,
                                      "planned_repeats": list(range(1, repeats + 1)), "complete": len(included) == repeats,
                                      "candidate_over_reference": {metric: paired_stats(values) for metric, values in sorted(ratios.items())}})
    sensitivity = {"schema": 1, "scope": "predeclared whole-pair removal; primary archive retains all observations",
                   "rule": t["predeclared_sensitivity"], "condition": "native-inline4096-s16", "mode": "throughput",
                   "reference": ["q8", "retain"], "candidate": ["q8", "shrink"], "phases": []}
    for phase in V.CAPACITY + ["total"]:
        metrics = {}
        lefts = [metric_runs[("native-inline4096-s16", "q8", "retain", "throughput", phase, r)] for r in range(5)]
        rights = [metric_runs[("native-inline4096-s16", "q8", "shrink", "throughput", phase, r)] for r in range(5)]
        for metric in sorted(set.intersection(*(set(x) for x in lefts + rights))):
            if any(left[metric] == 0 for left in lefts):
                continue
            ratios = [right[metric] / left[metric] for left, right in zip(lefts, rights, strict=True)]
            full, reduced = paired_stats(ratios), paired_stats(ratios[:4])
            direction = lambda x: (x > 1) - (x < 1)
            metrics[metric] = {"all_five": full, "first_four": reduced,
                               "ratios_in_repeat_order": ratios,
                               "median_direction_changed": direction(full["median"]) != direction(reduced["median"])}
        sensitivity["phases"].append({"phase": phase, "candidate_over_reference": metrics})
    V.demand(V.document_bytes(directory / "manifest.json") == manifest_bytes, "manifest changed during read-only audit")
    report = {"schema": 1, "status": "partial_archive_verified", "reviewer": "/root/experiment_review",
              "full_campaign_accepted": False, "full_gate_rejection": full_rejection,
              "began_utc": began, "finished_utc": datetime.datetime.now(datetime.timezone.utc).isoformat(),
              "manifest_sha256": SEALED, "source_head": first["git_head"], "source_tree": first["git_tree"],
              "original_manifest_sha256": ORIGINAL, "controller_sha256": CONTROLLER,
              "termination_receipt_sha256": TERMINATION, "raw_archive_sha256": archive.archive_sha256,
              "archived_observations": PREFIX, "raw_streams_verified": len(expected_raw), "missing_planned_observations": TOTAL-PREFIX,
              "coverage": mode_counts, "configuration_coverage": cells, "checks": dict(V.COUNTS),
              "original_prefix_records_preserved": PRIOR, "original_raw_copies_compared_in_place": 2*PRIOR if original_archive else None,
              "possible_prior_unarchived_attempts": {"count_range": [0, 1], "job": jobs[PRIOR]["id"]},
              "current_archived_and_possible_physical_attempts_range": [PREFIX, PREFIX+1],
              "next_pending_job": jobs[PREFIX]["id"], "next_pending_intent_marker": "not_started",
              "source_after_available": False, "source_post_stop_receipt_is_separate": True,
              "vmhwm_decreases_preserved": vmhwm_decreases,
              "limitations": ["Both controllers ended without normal finalization; neither manifest was repaired.",
                              "The 342-observation plan is incomplete and the unchanged full gate rejects it.",
                              "No formal census observations exist; requested-allocation and fragmentation claims are not established by this archive.",
                              "Latency coverage is partial; missing repeat/control observations are not filled or cross-paired.",
                              "Current source/ELF/dependency checks are a separate post-stop observation, not a synthesized source_after.",
                              "The recorded timers end at the last archived job, not the tool termination.",
                              "Recovery job 182 may have an unavailable earlier attempt; all five archived throughput pairs and the prespecified four-pair sensitivity are retained."]}
    summary = {"schema": 1, "status": "partial_reconstruction", "full_campaign_accepted": False,
               "manifest_sha256": SEALED, "coverage": mode_counts,
               "aggregation_scope": "complete 190-observation throughput block only; latency remains in per-run raw distributions and coverage",
               "cells": summary_cells, "paired": pairs}
    for name, expected in (("partial-summary.json", summary), ("pair-sensitivity.json", sensitivity)):
        present = V.has_document(directory / name)
        if present:
            V.same(V.load(directory / name), expected, "archived derived artifact " + name)
        report[name + "_independently_verified"] = present
    return report, summary, sensitivity


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("campaign", type=Path)
    parser.add_argument("--original", type=Path)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--summary", type=Path, required=True)
    parser.add_argument("--sensitivity", type=Path, required=True)
    args = parser.parse_args()
    helper_before = sha((HERE / "verify_results.py").read_bytes())
    try:
        report, summary, sensitivity = audit(args.campaign.resolve(), args.original.resolve() if args.original else None)
        V.demand(sha((HERE / "verify_results.py").read_bytes()) == helper_before, "independent full verifier changed during audit")
        report["independent_full_verifier_sha256"] = helper_before
        report["partial_verifier_sha256"] = sha(Path(__file__).read_bytes())
        for path, document in ((args.summary, summary), (args.sensitivity, sensitivity)):
            path.write_text(json.dumps(document, indent=2, ensure_ascii=False) + "\n")
    except Exception as error:
        report = {"schema": 1, "status": "failed", "full_campaign_accepted": False,
                  "error": f"{type(error).__name__}: {error}", "checks": dict(V.COUNTS)}
    args.output.write_text(json.dumps(report, indent=2, ensure_ascii=False) + "\n")
    print(json.dumps({key: value for key, value in report.items() if key not in {"configuration_coverage", "vmhwm_decreases_preserved"}}, indent=2))
    return 0 if report["status"] == "partial_archive_verified" else 1


if __name__ == "__main__":
    raise SystemExit(main())
