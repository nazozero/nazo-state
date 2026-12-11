#!/usr/bin/env python3
"""One finite, independent longer-window follow-up to the preserved field A/A stop.

Each invocation owns exactly one complete field panel. --plan-only freezes its
declaration, original harness and plans without invoking any subprocess.
"""
import argparse
from pathlib import Path
import signal
import sys
import time
import traceback

sys.dont_write_bytecode = True
import field_study as fields


shared = fields.shared
PANELS = ("query", "refresh", "rebuild")
PAIRS = 6
MILLISECONDS = 5_000
DRIVER_SHA256 = "5da7f6f61457e117669c40517dad98b101ceb0ec59c8369d8d34001c56a11d68"
EXTRA_HARNESS = (*fields.EXTRA_HARNESS, "field_continuation.py", "README-field-continuation.md")


class FieldContinuation(fields.FieldStudy):
    def execute(self):
        self.toolchain()
        baseline = self.build("baseline")
        self.verify_lineage()
        candidate = self.build("box")
        for name, binary in (("baseline", baseline), ("box", candidate)):
            self.panel(name + "-preflight", self.preflight,
                       {"same_binary_a": binary, "same_binary_b": binary},
                       1, 1, functional=True)
        labels = self.panels[self.args.panel]
        self.panel(self.args.panel + "-aa", labels,
                   {"baseline_a": baseline, "baseline_b": baseline},
                   PAIRS, MILLISECONDS, gate=True)
        self.panel(self.args.panel + "-ab", labels,
                   {"baseline": baseline, "candidate": candidate},
                   PAIRS, MILLISECONDS)
        self.report.update(status="completed", performance_acceptance=None)
        return True


def declaration(args, catalog, specifications, panels, preflight):
    # Inherit the original field model, timing/memory scope, lineage and bounds.
    # Only this follow-up's schedule and fixed observation windows differ.
    result = fields.declaration(args, catalog, specifications, panels, [], preflight)
    result.update(
        schema="pr158-session-e-field-continuation-v1",
        panel=args.panel,
        original_field_panel=list(panels[args.panel]),
        early_aa=[],
        field_driver_sha256=DRIVER_SHA256,
        preserved_predecessor={
            "run": 48771722935,
            "attempt": 1,
            "research_commit": "3258334140f726d0d6458d3127873dcaccc8f21f",
            "artifact_id": 16517741293,
            "artifact_url": "https://github.com/nazozero/nazo-state/actions/runs/48771722935/artifacts/16517741293",
            "artifact_sha256": "e49700843c7c3ebd7715fc4d8366ca419923bdc420ce85bc5b43e7b94c2410f3",
            "outcome": "query A/A stopped: f0 and f9 Hash P99, plain TCP KV CPU/op and P99; all 228 completed driver runs verified; no A/B, refresh or rebuild panel executed",
            "rule": "Retain every predecessor observation; never replace, pool, trim, subtract or bias-correct it",
        },
        reason="One predeclared follow-up after the one-second field A/A failure; five-second windows and balanced six-pair schedules do not guarantee validity",
        followup_policy="Exactly one separately declared invocation per complete panel; no automatic retry, duration escalation, case removal or gate change",
        schedule="Build and freeze baseline and Box serially at the same absolute product source path; validate all 25 original finite cases twice per version; then complete-panel A/A immediately followed by A/B only when every original A/A gate passes; no early A/A stage",
        execution="One independent Linux runner per panel; serial builds, links and driver processes within the runner; inherited owned-process-group timeout cleanup and failure retention; no local or automatic retry",
        minimum_timed_intervals_seconds=len(panels[args.panel]) * 2 * (PAIRS + PAIRS) * MILLISECONDS / 1000,
        expected_completed_runs_if_all_stages_pass=4 * len(preflight) + 2 * (PAIRS + PAIRS) * len(panels[args.panel]),
        job_timeout_minutes=55,
        performance_acceptance=None,
    )
    result["aa"].update(
        pairs=PAIRS, milliseconds=MILLISECONDS,
        statistic="per-case median of complete paired baseline_b/baseline_a ratios",
        failure="Any case/metric outside the original inclusive bounds stops this independent job before A/B; low P99 count never waives a gate",
    )
    result["ab"].update(pairs=PAIRS, milliseconds=MILLISECONDS)
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--panel", choices=PANELS, required=True)
    parser.add_argument("--repo", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--cargo", help="real Cargo executable; otherwise rustup which --toolchain 1.100.0")
    parser.add_argument("--rustc", help="real rustc executable; otherwise rustup which --toolchain 1.100.0")
    parser.add_argument("--remote", default="origin")
    parser.add_argument("--plan-only", action="store_true",
                        help="freeze declaration/harness/plans only; no subprocess/build/measurement")
    args = parser.parse_args()
    args.started_monotonic = time.monotonic()
    args.repo, args.output = args.repo.resolve(), args.output.resolve()
    args.aa_pairs = args.ab_pairs = PAIRS
    args.budget_seconds, args.build_timeout, args.link_timeout, args.run_timeout = 3120, 660, 180, 900
    shared.require(sys.platform == "linux", "Process cost observations require Linux")
    shared.require(args.repo.is_dir() and not args.output.is_relative_to(args.repo),
                   "Output must be outside the source checkout")
    args.output.mkdir(parents=True, exist_ok=False)
    study = None
    initial = {"status": "preparing", "started": shared.now(), "plan_only": args.plan_only,
               "source": "independent finite field follow-up; no earlier study is resumed or altered"}
    shared.save(args.output / "result.json", initial)
    try:
        all_cases, all_specs, original_panels, _, preflight = fields.blueprint()
        labels = list(original_panels[args.panel])
        wanted = set(labels + preflight)
        catalog = {key: value for key, value in all_cases.items() if key in wanted}
        plan_keys = {case["plan_key"] for case in catalog.values() if "plan_key" in case}
        specifications = {key: value for key, value in all_specs.items() if key in plan_keys}
        panels = {args.panel: labels}
        shared.save(args.output / "declaration.json",
                    declaration(args, catalog, specifications, panels, preflight))
        harness = shared.freeze_harness(args.output, extra_files=EXTRA_HARNESS)
        shared.require(shared.sha(harness / "field_driver.rs") == DRIVER_SHA256,
                       "The field driver differs from the preserved first study")
        shared.prepare_plans(args.output, harness, catalog, specifications)
        shared.save(args.output / "resolved-cases.json", catalog)
        if args.plan_only:
            shared.save(args.output / "result.json", {
                **initial, "status": "planned_only", "finished": shared.now(),
                "declaration": shared.receipt(args.output / "declaration.json"),
            })
            shared.progress("field-continuation-planned-only", panel=args.panel, output=str(args.output))
            return 0
        study = FieldContinuation(args, args.output, harness, catalog, panels, [], preflight,
                                  refs=fields.REFS, driver_names=fields.DRIVERS,
                                  summary_fn=fields.field_summary)
        study.checkpoint()
        return 0 if study.execute() else 1
    except BaseException as error:
        report = study.report if study else initial
        report.update(status="failed", failure={"type": type(error).__name__, "message": str(error),
                      "traceback": traceback.format_exc()}, finished=shared.now())
        shared.save(args.output / "result.json", report)
        shared.progress("field-continuation-failed-preserved", panel=args.panel,
                        output=str(args.output), error=str(error))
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
