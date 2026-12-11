#!/usr/bin/env python3
"""Independent longer-window studies after the preserved first A/A failure."""
import argparse
import copy
from pathlib import Path
import signal
import sys
import time
import traceback

import ci_study as common


P99_SAMPLE_FLOOR = 10_000
TAIL_CASES = (
    "knn-hash-low-native",
    "knn-hash-low-tcp",
    "knn-near-n-native",
    "plain-kv-native",
)


def summary_with_samples(rows, labels, roles, repetitions, aa=False):
    result = common.paired_summary(rows, labels, roles, repetitions, aa=aa)
    for case in result["cases"]:
        selected = [row for row in rows if row["case"]["label"] == case["label"]]
        counts = {
            role: [row["measured"].get("ops", row["measured"].get("operations"))
                   for row in selected if row["role"] == role]
            for role in roles
        }
        common.require(all(isinstance(n, int) and n > 0 for values in counts.values() for n in values),
                       "Missing positive verified operation count")
        case["p99_sample_counts"] = counts
        case["p99_sample_floor"] = P99_SAMPLE_FLOOR
        case["p99_sample_floor_met"] = all(n >= P99_SAMPLE_FLOOR for values in counts.values() for n in values)
        case["p99_sample_interpretation"] = (
            "Descriptive sample P99; the count floor alone is not a confidence or stability guarantee"
            if case["p99_sample_floor_met"] else
            "Below the declared sample floor; no stable tail-improvement claim"
        )
    return result


class Continuation(common.Study):
    def execute(self):
        self.toolchain()
        baseline = self.build("baseline")
        candidate = self.build(self.args.candidate)
        for name, binary in (("baseline", baseline), (self.args.candidate, candidate)):
            self.panel(name + "-preflight", self.preflight,
                       {"same_binary_a": binary, "same_binary_b": binary}, 1, 1, functional=True)
        labels = self.panels[self.args.candidate]
        aliases = {"baseline_a": baseline, "baseline_b": baseline}
        self.panel(self.args.panel + "-aa", labels, aliases,
                   self.args.aa_pairs, self.args.aa_milliseconds, gate=True)
        self.panel(self.args.panel + "-ab", labels, {"baseline": baseline, "candidate": candidate},
                   self.args.ab_pairs, self.args.ab_milliseconds)
        self.report["status"] = "completed"
        self.report["performance_acceptance"] = None
        return True


def declaration(args, refs, catalog, specifications, panels, preflight):
    labels = panels[args.candidate]
    return {
        "schema": "pr158-session-e-continuation-v1",
        "declared_at": common.now(),
        "panel": args.panel,
        "refs": refs,
        "profile": common.PROFILE,
        "rust_version": "1.100.0",
        "core_features_exact": common.CORE_FEATURES,
        "server_features_exact": common.SERVER_FEATURES,
        "cases": catalog,
        "plan_generators": specifications,
        "panels": panels,
        "preflight": preflight,
        "preserved_predecessor": {
            "research_commit": "860f8998eb295bb94462a4354b333acdac435b23",
            "run": 48764031798,
            "artifact_sha256": "14527815d7a30ec5d2e4f1701bbea9d90cd71a6e92a461b33943af765b7a2c99",
            "outcome": "KNN completed; JSON A/A plain TCP KV CPU ratio 0.9227498813282976 failed; JSON A/B and Vector/refresh not executed",
            "rule": "Never amend, pool, bias-correct, or replace the earlier observations",
        },
        "reason": (
            "Four declared KNN/control cases resolve the earlier sub-10000 query samples and native KV P99 counterexample"
            if args.panel == "knn_tail" else
            "Finish the original complete panel with longer intervals and balanced pairs after the first global A/A stop"
        ),
        "aa": {
            "pairs": args.aa_pairs,
            "milliseconds": args.aa_milliseconds,
            "bounds": common.AA_BOUNDS,
            "statistic": "per-case median of paired baseline_b/baseline_a ratios",
            "failure_policy": "Any case/metric gate failure stops this independent job before A/B; no automatic retry",
            "bias_adjustment": None,
        },
        "ab": {
            "pairs": args.ab_pairs,
            "milliseconds": args.ab_milliseconds,
            "ratio": "candidate/baseline",
            "statistic": "median of paired ratios; retain every pair, no trimming or A/A subtraction",
        },
        "schedule": "The two sources build serially at the same absolute source path; freeze both; common preflights; A/A immediately followed by A/B. Each case has equal AB/BA order counts.",
        "minimum_timed_intervals_seconds": len(labels) * 2 * (
            args.aa_pairs * args.aa_milliseconds + args.ab_pairs * args.ab_milliseconds) / 1000,
        "budgets_seconds": {"study": args.budget_seconds, "build": args.build_timeout,
                            "link": args.link_timeout, "panel": args.run_timeout},
        "p99_sample_floor": P99_SAMPLE_FLOOR,
        "p99_floor_policy": "Report counts for every run; below-floor samples are descriptive only. Meeting the floor is not proof of statistical stability.",
        "cpu": "Native/Embedded includes identical verification driver; TCP server and client counters are separate",
        "memory": "Report ready and measured snapshots; these are process memory with driver/allocator costs, not intrinsic object bytes",
        "cross_node": "Reuse unchanged KNN source's preserved 32 parent-alias and 80 candidate comparison cases from run48764031798. This continuation does not rerun or enlarge that finite correctness scope.",
        "execution": "One independent GitHub runner per panel. No overlapping builds or experiments inside a runner; fail-fast false across panels.",
        "limits": "Same frozen drivers and product commits; longer windows do not rule out VM co-tenancy. No universal winner is selected automatically.",
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--panel", choices=("json", "vector", "refresh", "knn_tail"), required=True)
    parser.add_argument("--repo", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--cargo")
    parser.add_argument("--rustc")
    parser.add_argument("--remote", default="origin")
    parser.add_argument("--plan-only", action="store_true")
    args = parser.parse_args()
    args.started_monotonic = time.monotonic()
    args.repo, args.output = args.repo.resolve(), args.output.resolve()
    args.candidate = "knn" if args.panel == "knn_tail" else args.panel
    args.aa_pairs = args.ab_pairs = 4 if args.panel == "knn_tail" else 6
    args.aa_milliseconds = args.ab_milliseconds = 20_000 if args.panel == "knn_tail" else 5_000
    args.budget_seconds, args.build_timeout, args.link_timeout, args.run_timeout = 3120, 660, 180, 1200
    args.cluster_timeout = 180  # Inherited helper field; no cluster stage is run here.
    common.require(sys.platform == "linux", "Process counters require Linux")
    common.require(args.repo.is_dir() and not args.output.is_relative_to(args.repo), "Output must be outside the source checkout")
    args.output.mkdir(parents=True, exist_ok=False)
    study = None
    initial = {"status": "preparing", "started": common.now(), "plan_only": args.plan_only}
    common.save(args.output / "result.json", initial)
    try:
        all_cases, all_specs, original_panels, _, preflight = common.blueprint()
        labels = list(TAIL_CASES) if args.panel == "knn_tail" else original_panels[args.candidate]
        wanted = set(labels + preflight)
        catalog = {key: value for key, value in all_cases.items() if key in wanted}
        plan_keys = {case["plan_key"] for case in catalog.values() if "plan_key" in case}
        specifications = {key: value for key, value in all_specs.items() if key in plan_keys}
        refs = {key: copy.deepcopy(common.REFS[key]) for key in ("baseline", args.candidate)}
        panels = {args.candidate: labels}
        common.save(args.output / "declaration.json", declaration(args, refs, catalog, specifications, panels, preflight))
        harness = common.freeze_harness(args.output, extra_files=("continuation_study.py", "README-continuation.md"))
        common.prepare_plans(args.output, harness, catalog, specifications)
        common.save(args.output / "resolved-cases.json", catalog)
        if args.plan_only:
            common.save(args.output / "result.json", {**initial, "status": "planned_only", "finished": common.now(),
                        "declaration": common.receipt(args.output / "declaration.json")})
            common.progress("planned-only", output=str(args.output))
            return 0
        study = Continuation(args, args.output, harness, catalog, panels, [], preflight,
                             refs=refs, summary_fn=summary_with_samples)
        study.checkpoint()
        return 0 if study.execute() else 1
    except BaseException as error:
        report = study.report if study else initial
        report.update(status="failed", failure={"type": type(error).__name__, "message": str(error),
                      "traceback": traceback.format_exc()}, finished=common.now())
        common.save(args.output / "result.json", report)
        common.progress("failed-preserved", output=str(args.output), error=str(error))
        return 1
    finally:
        if study:
            study.report.update(finished=common.now(), host_finish=common.host())
            study.checkpoint()


if __name__ == "__main__":
    def interrupted(signum, _frame):
        raise InterruptedError(f"Received signal {signum}; stop only this script's active command group")
    signal.signal(signal.SIGTERM, interrupted)
    signal.signal(signal.SIGINT, interrupted)
    raise SystemExit(main())
