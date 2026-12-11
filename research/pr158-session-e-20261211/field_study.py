#!/usr/bin/env python3
"""Finite, serial paired Box-field study using the shared frozen-build executor.

Only --plan-only avoids compiler/driver execution. This is a separate study;
it never resumes, rewrites, or subtracts observations from an earlier run.
"""
import argparse
import json
import math
from pathlib import Path
import signal
import statistics
import sys
import time
import traceback

sys.dont_write_bytecode = True
import ci_study as shared


REFS = {
    "baseline": {"commit": "3207c15d75d926846fde6d3e368d4de81a4dca3d",
                 "tree": "c91a238e945668baa3a291efc6ee47609bcacc4b"},
    "box": {"commit": "db0c68e76888dfab9f7cb15ba19e027f4bb81852",
            "tree": "8c823ca58e50cd636ca35646c6ded9a233256c8d",
            "expected_parent": "691a6d3d994041728e4b0f8ba3968b62448ce457"},
}
LAYOUT_BASE = {"commit": "691a6d3d994041728e4b0f8ba3968b62448ce457",
               "tree": "4f3e829ed2a890589f9eda577b12cfc05066e041",
               "expected_parent": REFS["baseline"]["commit"]}
FOLLOWUP_PATHS = sorted((
    "docs/convergence/source-manifest.json",
    "research/pr158-session-e-20261211/vector-fields-ci-followup-v1/receipt.json",
    "research/pr158-session-e-20261211/vector-fields-v2/README.md",
    "src/native/search/vector_fields_tests.rs",
))
DRIVERS = ("native", "service", "field")
EXTRA_HARNESS = ("field_study.py", "README-field-study.md", "field_driver.rs", "README-fields.md")
MIN_P99_OPERATIONS = 10_000
AA_MILLISECONDS = 1000
AB_MILLISECONDS = 1500


def blueprint():
    catalog = {}
    specifications = {"plain-kv": {"generator": "kv", "arguments": []}}

    def field(mode, n, fields, source, preflight=False):
        label = f"{'preflight-' if preflight else ''}field-{mode}-{source}-n{n}-d4-f{fields}"
        shared.require(label not in catalog, f"Duplicate case label: {label}")
        catalog[label] = {"label": label, "kind": "field",
                          "args": [mode, n, 4, fields, source],
                          "purpose": "finite correctness only" if preflight else f"independent {mode} control",
                          "p99_minimum_operations": MIN_P99_OPERATIONS}
        return label

    controls = ["plain-kv-native", "plain-kv-embedded", "plain-kv-tcp"]
    catalog[controls[0]] = {"label": controls[0], "kind": "native",
                            "args": ["kv", 4096, 32, 0, "hash"], "purpose": "plain storage control"}
    for surface in ("embedded", "tcp"):
        label = f"plain-kv-{surface}"
        catalog[label] = {"label": label, "kind": "service", "surface": surface,
                          "plan_key": "plain-kv", "purpose": "plain storage control"}

    panels = {
        "query": [*[field("query", 4096, f, "hash") for f in (0, 1, 9, 11, 64)],
                  *[field("query", 512, f, "json") for f in (1, 11)], *controls],
        "refresh": [*[field("refresh", 128, f, "hash") for f in (1, 9, 11, 64)],
                    *[field("refresh", 64, f, "json") for f in (1, 11)], *controls],
        "rebuild": [*[field("rebuild", 64, f, source) for source in ("hash", "json")
                       for f in (1, 11, 64)], *controls],
    }
    early_aa = ["field-query-hash-n4096-d4-f1", "field-query-json-n512-d4-f1",
                "field-refresh-hash-n128-d4-f1", *controls]
    preflight = []
    for source in ("hash", "json"):
        preflight += [field("query", 3, f, source, True) for f in (0, 1, 2, 9, 11, 64, 1023)]
        for mode in ("refresh", "rebuild"):
            preflight += [field(mode, 3, f, source, True) for f in (0, 1023)]
    label = "preflight-plain-kv-native"
    catalog[label] = {"label": label, "kind": "native", "args": ["kv", 17, 32, 0, "hash"],
                      "purpose": "finite correctness only"}
    preflight += [label, "plain-kv-embedded", "plain-kv-tcp"]
    shared.require([len(panel) for panel in panels.values()] == [10, 9, 9], "Field panel budget changed")
    shared.require(len(preflight) == 25 and len(early_aa) == 6, "Finite preflight or early AA changed")
    shared.require(all(catalog[label]["kind"] != "field" or catalog[label]["args"][3] != 1023
                       for panel in panels.values() for label in panel), "1023-field case entered a performance panel")
    return catalog, specifications, panels, early_aa, preflight


def phase_counts(n, measured_operations, refresh):
    """Independent source-phase accounting, including the two refresh warmups."""
    warmup = 2 if refresh else 0
    ones = sum((id & 1) ^ (((warmup // n) + (id < warmup % n)
                           + (measured_operations // n if refresh else 0)
                           + (id < measured_operations % n if refresh else False)) & 1)
               for id in range(n))
    return {"0": n - ones, "1": ones}


def field_summary(rows, labels, roles, repetitions, aa=False):
    # All original metrics and all three A/A thresholds apply unchanged, even
    # when the descriptive P99 has too few samples for an improvement claim.
    result = shared.paired_summary(rows, labels, roles, repetitions, aa=aa)
    result["measurement_scope"] = "whole public API operation plus in-process oracle/validation; no cost or A/A subtraction"
    result["winner"] = None
    result["p99_policy"] = {"minimum_operations_per_field_run": MIN_P99_OPERATIONS,
                             "below_minimum": "diagnostic only; no stable tail-latency improvement claim",
                             "aa_bounds_remain_in_force": True,
                             "above_minimum": "necessary study floor, not a confidence guarantee"}
    for case_summary in result["cases"]:
        selected = [row for row in rows if row["case"]["label"] == case_summary["label"]]
        kind = selected[0]["case"]["kind"]
        snapshots, ready_ratios, p99_samples, identities = [], [], [], set()
        for repetition in range(repetitions):
            pair = {row["role"]: row for row in selected if row["repetition"] == repetition}
            ratios = {}
            for output_name, source_name in (("rss_kib", "VmRSS"), ("pss_kib", "Pss")):
                values = [pair[role]["before"][source_name] for role in roles]
                shared.require(all(isinstance(value, (int, float)) and math.isfinite(value) and value > 0
                                   for value in values), "Invalid ready process-memory observation")
                ratios[output_name] = values[1] / values[0]
            ready_ratios.append({"repetition": repetition, "ratios": ratios})
            for role in roles:
                row = pair[role]
                observation = {"repetition": repetition, "role": role,
                               "operations": row["measured"].get("operations", row["measured"].get("ops")),
                               "ready_memory": {"rss_kib": row["before"]["VmRSS"], "pss_kib": row["before"]["Pss"]},
                               "measured_memory": {"rss_kib": row["rss_kib"], "pss_kib": row["pss_kib"]}}
                if kind == "field":
                    mode, n, dim, fields, source = row["case"]["args"]
                    ready, measured = row["ready"], row["measured"]
                    for event in (ready, measured):
                        configuration = event["configuration"]
                        shared.require(all(configuration[key] == value for key, value in (
                            ("mode", mode), ("n", n), ("dim", dim), ("vector_fields", fields),
                            ("source", source), ("precision", "FLOAT64"), ("algorithm", "FLAT"))),
                            "Field driver configuration differs from declared case")
                    shared.require(ready["preflight"]["full_field_document_matrix_verified"] is True,
                                   "Field preflight did not validate the complete matrix")
                    completed = row.get("field_completion", {})
                    shared.require(completed.get("verified") is True
                                   and completed.get("full_field_document_matrix_verified") is True
                                   and completed.get("operations") == measured["operations"],
                                   "Missing field completion or operation/model verification")
                    policy = measured["p99_interpretation"]
                    adequate = measured["operations"] >= MIN_P99_OPERATIONS
                    shared.require(policy["minimum_operations_for_study_comparison"] == MIN_P99_OPERATIONS
                                   and policy["meets_operation_threshold"] is adequate,
                                   "Field driver P99 minimum or adequacy flag differs")
                    rotation = measured["rotation"]
                    shared.require(rotation["complete_field_rounds"] == measured["operations"] // max(1, fields)
                                   and rotation["vector_fields_queried"] == (min(measured["operations"], fields) if fields else 0),
                                   "Field rotation accounting differs from completed operations")
                    identities.add((ready["ready_model_digest"], ready["preflight"]["initial_query_digest"]))
                    p99_samples.append({"repetition": repetition, "role": role,
                                        "operations": measured["operations"], "adequate": adequate})
                    observation.update(
                        ready_model_digest=ready["ready_model_digest"],
                        measured_model_digest=measured["measured_model_digest"],
                        ready_phase_counts=phase_counts(n, 0, mode == "refresh"),
                        measured_phase_counts=phase_counts(n, measured["operations"], mode == "refresh"),
                        measured_source_input_bytes=measured["memory"]["source_input_payload_bytes"],
                        rotation=rotation, work=measured["work"],
                    )
                snapshots.append(observation)
        if kind == "field":
            shared.require(len(identities) == 1, "Field initial model/verified response identity changed across paired runs")
            adequate = all(sample["adequate"] for sample in p99_samples)
            case_summary["p99_sampling"] = {"all_runs_meet_minimum": adequate, "runs": p99_samples,
                "classification": "study minimum satisfied; descriptive paired result" if adequate else "diagnostic only",
                "aa_p99_gate_still_applied": aa}
        case_summary["ready_memory_comparison"] = {
            "scope": "process after the same finite initialization/warmup and before timed work",
            "pairs": ready_ratios,
            "median_ratios": {metric: statistics.median(pair["ratios"][metric] for pair in ready_ratios)
                              for metric in ("rss_kib", "pss_kib")},
        }
        case_summary["state_and_memory_observations"] = snapshots
        case_summary["measured_memory_interpretation"] = (
            "end-of-duration process observation; different operation counts, refresh phases and allocator histories remain visible; "
            "not normalized to a fixed number of mutations or an index-only size")
        case_summary["winner"] = None
    return result


class FieldStudy(shared.Study):
    def verify_lineage(self):
        chain = []
        for name, ref in (("layout-base", LAYOUT_BASE), ("box-followup", REFS["box"])):
            _, found = self.commands.run(f"lineage-find-{name}",
                ["git", "cat-file", "-e", ref["commit"] + "^{commit}"], self.args.repo, 30, allow_failure=True)
            if found["returncode"]:
                self.commands.run(f"lineage-fetch-{name}",
                    ["git", "fetch", "--no-tags", "--no-write-fetch-head", self.args.remote, ref["commit"]],
                    self.args.repo, 120)
            observed, _ = self.commands.text(f"lineage-read-{name}",
                ["git", "show", "-s", "--format=%H%n%T%n%P", ref["commit"]], self.args.repo)
            shared.require(observed.splitlines() == [ref["commit"], ref["tree"], ref["expected_parent"]],
                           f"The frozen independent baseline lineage differs: {name}")
            chain.append({"label": name, **ref, "observed": observed})
        paths, _ = self.commands.text("lineage-followup-paths",
            ["git", "diff", "--name-only", LAYOUT_BASE["commit"], REFS["box"]["commit"]], self.args.repo)
        shared.require(sorted(paths.splitlines()) == FOLLOWUP_PATHS, "The declared test/documentation followup paths changed")
        patch, _ = self.commands.run("lineage-followup-patch",
            ["git", "diff", "--no-ext-diff", LAYOUT_BASE["commit"], REFS["box"]["commit"]], self.args.repo, 30)
        shared.save(self.output / "lineage.json", {"chain": chain, "followup_paths": paths.splitlines(),
                    "followup_diff": shared.receipt(patch / "stdout")})
        self.report["lineage"] = shared.receipt(self.output / "lineage.json")
        self.checkpoint()

    def execute(self):
        self.toolchain()
        baseline = self.build("baseline")
        aliases = {"baseline_a": baseline, "baseline_b": baseline}
        self.panel("baseline-preflight", self.preflight, aliases, 1, 1, functional=True)
        self.panel("baseline-early-aa", self.early_aa, aliases, self.args.aa_pairs, AA_MILLISECONDS, gate=True)
        self.verify_lineage()
        candidate = self.build("box")
        self.panel("box-preflight", self.preflight, {"candidate_a": candidate, "candidate_b": candidate},
                   1, 1, functional=True)
        for name, labels in self.panels.items():
            self.panel(f"{name}-aa", labels, aliases, self.args.aa_pairs, AA_MILLISECONDS, gate=True)
            self.panel(f"{name}-ab", labels, {"baseline": baseline, "candidate": candidate},
                       self.args.ab_pairs, AB_MILLISECONDS)
        self.report["status"] = "completed"
        return True


def declaration(args, catalog, specifications, panels, early_aa, preflight):
    seconds = (2 * args.aa_pairs * AA_MILLISECONDS / 1000 * (len(early_aa) + sum(map(len, panels.values())))
               + 2 * args.ab_pairs * AB_MILLISECONDS / 1000 * sum(map(len, panels.values())))
    return {"schema": "pr158-session-e-field-study-v1", "declared_at": shared.now(),
            "refs": REFS, "layout_base": LAYOUT_BASE, "followup_paths": FOLLOWUP_PATHS,
            "candidate_build_order": ["baseline", "box"], "panel_order": list(panels),
            "driver_names": DRIVERS, "profile": shared.PROFILE, "rust_version": "1.100.0",
            "core_features_exact": shared.CORE_FEATURES, "server_features_exact": shared.SERVER_FEATURES,
            "cases": catalog, "plan_generators": specifications, "panels": panels,
            "early_aa": early_aa, "finite_preflight": preflight,
            "aa": {"pairs": args.aa_pairs, "milliseconds": AA_MILLISECONDS, "bounds": shared.AA_BOUNDS,
                   "purpose": "validity only; never a bias correction", "failure": "any metric/case failure stops all remaining stages"},
            "ab": {"pairs": args.ab_pairs, "milliseconds": AB_MILLISECONDS,
                   "statistic": "median of complete paired candidate/baseline ratios", "trim_or_adjust": False},
            "p99": {"field_minimum_operations_per_run": MIN_P99_OPERATIONS,
                    "below_minimum": "diagnostic only; no stable improvement claim; other raw metrics remain",
                    "aa_gate": "original P99 bounds still apply; low sample count does not relax validity gates",
                    "automatic_winner": None},
            "timing_scope": "whole public API operation plus serialization, independent integer-model scan/full sort, reply validation/digest and result destruction; throughput also includes histogram/timer bookkeeping",
            "memory_scope": "whole process, including storage/catalog/index/oracle/retained allocator pages; both ready and measured snapshots retained, with operation/phase state; no index-only or subtraction claim",
            "rebuild_scope": "whole SearchIndex object drop/new/refresh only; unchanged catalog and sources; not FT.DROP/CREATE or restart recovery",
            "correctness_scope": "finite complete source/field/document/JSON-point checks in each driver plus 25 tiny preflight cases; no new TCP Search or cross-node claim",
            "source_worktree": "one owned fixed absolute output/worktrees/source, clean detached checkout after prior complete freeze; no force/reset",
            "execution": "same host, all builds/links/preflights/panels serial; process-group timeout cleanup; no automatic retry, shrinking or deletion",
            "schedule": "existing (repetition + case_offset) alternating roles; even AB count preserves equal AB/BA",
            "minimum_timed_intervals_seconds": seconds,
            "budgets_seconds": {"study": args.budget_seconds, "build": args.build_timeout,
                                "link": args.link_timeout, "panel": args.run_timeout},
            "limits": "finite shape controls, not an all-workload Box benefit; 1023 fields correctness-only; CPU and throughput include the timed oracle; GitHub runner host isolation is not proven"}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--repo", type=Path, required=True)
    parser.add_argument("--cargo", help="real Cargo executable; otherwise rustup which --toolchain 1.100.0")
    parser.add_argument("--rustc", help="real rustc executable; otherwise rustup which --toolchain 1.100.0")
    parser.add_argument("--remote", default="origin")
    parser.add_argument("--aa-pairs", type=int, choices=(3, 4), default=3)
    parser.add_argument("--ab-pairs", type=int, default=4)
    parser.add_argument("--budget-seconds", type=int, default=3120)
    parser.add_argument("--build-timeout", type=int, default=660)
    parser.add_argument("--link-timeout", type=int, default=180)
    parser.add_argument("--run-timeout", type=int, default=600)
    parser.add_argument("--plan-only", action="store_true", help="freeze declaration/harness/plans only; no subprocess/build/measurement")
    args = parser.parse_args()
    args.started_monotonic = time.monotonic()
    args.repo, args.output = args.repo.resolve(), args.output.resolve()
    shared.require(args.ab_pairs >= 4 and args.ab_pairs % 2 == 0, "AB pairs must be even and at least four")
    shared.require(0 < args.budget_seconds <= 3120 and min(args.build_timeout, args.link_timeout, args.run_timeout) > 0,
                   "Invalid command or total study budget")
    shared.require(args.repo.is_dir() and not args.output.is_relative_to(args.repo), "Output must be outside the source checkout")
    shared.require(sys.platform == "linux", "Process cost observations require Linux")
    args.output.mkdir(parents=True, exist_ok=False)
    study = None
    initial = {"status": "preparing", "started": shared.now(), "plan_only": args.plan_only,
               "source": "independent field study; no earlier study data is resumed or altered"}
    shared.save(args.output / "result.json", initial)
    try:
        catalog, specifications, panels, early_aa, preflight = blueprint()
        shared.save(args.output / "declaration.json", declaration(args, catalog, specifications, panels, early_aa, preflight))
        harness = shared.freeze_harness(args.output, extra_files=EXTRA_HARNESS)
        shared.prepare_plans(args.output, harness, catalog, specifications)
        shared.save(args.output / "resolved-cases.json", catalog)
        if args.plan_only:
            shared.save(args.output / "result.json", {**initial, "status": "planned_only", "finished": shared.now(),
                        "declaration": shared.receipt(args.output / "declaration.json")})
            shared.progress("field-planned-only", output=str(args.output))
            return 0
        study = FieldStudy(args, args.output, harness, catalog, panels, early_aa, preflight,
                           refs=REFS, driver_names=DRIVERS, summary_fn=field_summary)
        study.checkpoint()
        return 0 if study.execute() else 1
    except BaseException as error:
        report = study.report if study else initial
        report.update(status="failed", failure={"type": type(error).__name__, "message": str(error),
                      "traceback": traceback.format_exc()}, finished=shared.now())
        shared.save(args.output / "result.json", report)
        shared.progress("field-failed-preserved", output=str(args.output), error=str(error))
        return 1
    finally:
        if study:
            study.report.update(finished=shared.now(), host_finish=shared.host())
            study.checkpoint()


if __name__ == "__main__":
    def interrupted(signum, _frame):
        raise InterruptedError(f"Received signal {signum}; stop only this study's owned command group")
    signal.signal(signal.SIGTERM, interrupted)
    signal.signal(signal.SIGINT, interrupted)
    raise SystemExit(main())
