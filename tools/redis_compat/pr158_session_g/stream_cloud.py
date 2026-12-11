#!/usr/bin/env python3
"""Exact-head HLL stream study; preparation is inert until explicitly executed.

The cf95 runner, builder, driver, source-v1 bounds and measurement gates remain
byte-identical. Only source selection and the declaration are new. The old
overlay selector is never called. Unbound or disabled contracts cannot execute.
"""
import argparse
import copy
import hashlib
import importlib.util
import json
import math
import os
from pathlib import Path
import shutil
import signal
import statistics
import sys
import traceback

sys.dont_write_bytecode = True
HERE = Path(__file__).resolve().parent
SPEC = importlib.util.spec_from_file_location("pr158_g_cf95_cloud", HERE / "cloud.py")
shared = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(shared)
PHASE = "full-hll-stream"
NAME = "hll-stream"
CONTRACT_PATH = HERE / "stream-contract.json"
EMPTY_SHA = hashlib.sha256(b"").hexdigest()
require, save, sha, receipt = shared.require, shared.save, shared.sha, shared.receipt


def read_contract(path=CONTRACT_PATH):
    contract = json.loads(Path(path).read_text())
    require(contract["schema"] == "pr158.session-g.hll-stream.contract.v1", "Unknown contract")
    require(contract["baseline"] == {"commit": shared.BASE, "tree": shared.BASE_TREE}, "Baseline differs")
    require(contract["phase"] == PHASE, "Phase differs")
    pairs, seed, orders = shared.pair_contract(shared.RESTORED_PHASE)
    require(contract["pairs"] == pairs == 6 and contract["seed"] == seed == 15807
            and contract["schedule_per_cell"] == orders, "Inherited schedule differs")
    require(contract["window_ms"] == {"aa": 1000, "ab": 3000}
            and shared.ab_milliseconds(shared.RESTORED_PHASE) == 3000, "Windows differ")
    require(contract["cells_in_order"] == [list(cell) for cell in shared.RESTORED_CELLS]
            and len(contract["cells_in_order"]) == 33, "Fixed complete panel differs")
    require(contract["aa_bounds_inclusive"] == shared.AA_BOUNDS, "Measurement gates differ")
    require(contract["profile"] == shared.PROFILE and contract["core_features_exact"] == shared.CORE
            and contract["server_features_exact"] == shared.SERVER, "Profile or features differ")
    require(contract["samples"] == {"minimum": 1000, "maximum": 100000000, "warmup_batches": 4},
            "Sample contract differs")
    require(contract["caps"] == {"cell_max_ms": 15000, "wal_mib": 512, "study_seconds": 6600,
            "build_seconds": 1200, "stage_seconds": 240, "barrier_seconds": 90}, "Budget differs")
    require(contract["wal_bound_profile"] == "source-v1", "WAL bound profile differs")
    for name, expected in contract["inherited_files"].items():
        path = HERE / name
        require(path.is_file() and path.stat().st_size == expected["bytes"]
                and sha(path) == expected["sha256"], "Inherited harness changed: " + name)
    return contract


def candidate_bound(contract):
    candidate = contract.get("candidate")
    return isinstance(candidate, dict) and all(
        isinstance(candidate.get(key), str) and len(candidate[key]) == 40
        and all(c in "0123456789abcdef" for c in candidate[key]) for key in ("commit", "tree"))


def execution_guard(contract):
    require(candidate_bound(contract), "Candidate commit/tree are unbound; no build or measurement allowed")
    require(contract.get("execution_enabled") is True, "Prepared contract is disabled; no execution allowed")
    require(contract["candidate"]["commit"] not in (shared.BASE, shared.HLL, shared.HLL_RESTORED),
            "The new stream candidate cannot be baseline, e87 or ba452")
    evidence = contract.get("candidate_correctness_evidence")
    require(isinstance(evidence, dict) and evidence.get("commit") == contract["candidate"]["commit"]
            and evidence.get("scope") == "workflow_job" and evidence.get("job_name") == "correctness"
            and evidence.get("status") == "completed" and evidence.get("conclusion") == "success"
            and isinstance(evidence.get("run_id"), int) and isinstance(evidence.get("job_id"), int)
            and evidence.get("url") == "https://github.com/nazozero/nazo-state/actions/runs/"
                + str(evidence["run_id"]) + "/job/" + str(evidence["job_id"]),
            "Exact completed correctness-job evidence is pending; run/release status is not a substitute")


def declaration(contract):
    return {**copy.deepcopy(contract), "declared_at_utc": shared.now(),
            "candidate_bound": candidate_bound(contract), "automatic_acceptance": False,
            "nominal_timed_seconds_if_all_aa_pass": 33 * 2 * 6 * 4,
            "maximum_measurement_invocations": 33 * 2 * 6 * 2,
            "inherited_schedule_key": shared.RESTORED_PHASE,
            "schedule_adapter": "The unchanged cf95 cell method receives only the inherited schedule key; "
                "the exact-head build/execute methods below replace every recipe-based source operation.",
            "resource_qualification": "The 6600s global command deadline pays for builds, source checks, "
                "smoke, independent durability and 33 AA/eligible AB cells. The sum of all 792 per-invocation "
                "15s caps exceeds that budget. Exhaustion remains failed/incomplete evidence, never acceptance.",
            "limits": "Same Linux hosted VM and serial commands do not prove absence of co-tenancy. "
                "P99 is driver-batch latency. TCP CPU covers the server, not client CPU. One synchronous "
                "TCP client is used. Successful reopen is not a power-loss proof. No cross-job pooling."}


def freeze_harness(args, contract):
    root = args.output / "harness" / "tools" / "redis_compat"
    target = root / "pr158_session_g"
    target.mkdir(parents=True)
    files = {}
    names = [*contract["inherited_files"], "stream_cloud.py", "stream_preflight.py",
             "stream-contract.json", "stream-contract.md", "README.md"]
    for name in names:
        source, destination = HERE / name, target / name
        destination.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(source, destination)
        require(sha(source) == sha(destination), "Harness changed while freezing: " + name)
        files[name] = receipt(destination)
        destination.chmod(0o444)
    save(args.output / "harness-manifest.json", files)
    return target


def independent_ratios(rows, summary):
    """Recompute complete pair medians, retaining unknown values as unknown."""
    indexed = {(row["block"], row["role"]): row for row in rows}
    require(len(indexed) == len(rows), "Duplicate raw pair member")
    blocks = sorted({row["block"] for row in rows})
    require(blocks == list(range(6)), "Missing declared pair")
    ratios, medians = {}, {}
    for metric in (*shared.METRICS, "primary_commands_per_second"):
        observed = []
        for block in blocks:
            require((block, "control") in indexed and (block, "candidate") in indexed,
                    "Incomplete raw pair")
            left, right = indexed[block, "control"][metric], indexed[block, "candidate"][metric]
            value = right / left if shared.finite_positive(left) and shared.finite_positive(right) else None
            observed.append(value if value is not None and math.isfinite(value) else None)
        median = statistics.median(observed) if all(value is not None for value in observed) else None
        require(observed == summary["ratios"][metric] and median == summary["paired_medians"][metric],
                "Raw pair calculation differs: " + metric)
        ratios[metric], medians[metric] = observed, median
    valid = (all(row["minimum_samples_met"] and row["time_target_met"] and row["p99_reportable"]
                 for row in rows) and all(shared.finite_positive(row[m]) for row in rows for m in shared.METRICS)
             and all(shared.finite_positive(medians[m]) for m in shared.METRICS))
    return {"pairs": blocks, "ratios": ratios, "medians": medians, "valid": valid,
            "failed_aa_metrics": shared.failed_aa_metrics(medians)}


class Study(shared.Study):
    def __init__(self, args, harness, contract):
        self.contract = contract
        super().__init__(args, harness)
        self.report.update(complete=False, automatic_acceptance=False, relocations={},
                           exact_products={"baseline": contract["baseline"], NAME: contract["candidate"]})
        self.checkpoint()

    def prepare(self):
        # No original prepare/select_source/build/execute call is permitted: the
        # old recipes intentionally build overlays and have different identity.
        execution_guard(self.contract)
        require(self.commands.text("study-clean", ["git", "status", "--porcelain=v1", "--untracked-files=all"],
                                   self.a.repo) == "", "Study checkout is not clean")
        self.report["study_identity"] = {
            "commit": self.commands.text("study-head", ["git", "rev-parse", "HEAD"], self.a.repo),
            "tree": self.commands.text("study-tree", ["git", "rev-parse", "HEAD^{tree}"], self.a.repo)}
        self.commands.run("study-original-source-manifest",
                          [sys.executable, self.a.repo / "tools/source_manifest.py", "check"], self.a.repo, 180)
        baseline, candidate = self.contract["baseline"]["commit"], self.contract["candidate"]["commit"]
        parent = self.commands.text("candidate-parent", ["git", "show", "-s", "--format=%P", candidate], self.a.repo)
        require(parent.split() == [baseline], "Candidate must be a direct new child of the exact baseline")
        changed = self.commands.text("candidate-paths", ["git", "diff", "--name-only", baseline, candidate],
                                     self.a.repo).splitlines()
        allowed = self.contract["candidate_changed_paths"]
        require(allowed and sorted(changed) == sorted(allowed), "Candidate changed-path declaration differs")
        permitted_documents = (
            "research/pr158-session-g/hll-stream-20261211/README.md",
            "research/pr158-session-g/hll-stream-20261211/static-review.json")
        require(all(path in (shared.SOURCE_MANIFEST, "src/native/hyperloglog.rs", *permitted_documents)
                    or path.startswith("src/native/hyperloglog/") for path in changed),
                "Candidate changes a path outside the isolated HLL module")
        require("src/native/hyperloglog/count.rs" in changed, "Missing new streaming-count implementation")
        wal_diff = self.commands.text("unchanged-wal-core", ["git", "diff", "--name-only", baseline, candidate,
            "--", *self.contract["wal_unchanged_paths"]], self.a.repo)
        require(not wal_diff, "Source-v1 storage/execution dependency changed")
        self.report["candidate_changed_paths"] = changed
        self.report["source_v1_reuse"] = {"unchanged_paths": self.contract["wal_unchanged_paths"],
            "driver_sha256": shared.DRIVER_SHA,
            "qualification": "Same fixed driver and unchanged storage/command path. The independent frozen "
                "parent oracle must pass for the new HLL. Every measured persistent invocation also checks "
                "actual WAL against the unchanged source-v1 setup/completed-batch bound and reopens it."}
        rustc = self.commands.text("rustc-version", [self.a.rustc, "-Vv"], self.a.repo, env=self.env)
        cargo = self.commands.text("cargo-version", [self.a.cargo, "-V"], self.a.repo, env=self.env)
        require("release: 1.100.0" in rustc.splitlines() and "host: x86_64-unknown-linux-gnu" in rustc.splitlines()
                and cargo.startswith("cargo 1.100.0 "), "Expected Rust/Cargo 1.100.0 on x86_64 Linux")
        self.report["toolchain"] = {"rustc": rustc, "cargo": cargo}
        topology = {}
        for cpu in sorted(os.sched_getaffinity(0)):
            path = Path(f"/sys/devices/system/cpu/cpu{cpu}/topology/thread_siblings_list")
            topology.setdefault(path.read_text().strip() if path.is_file() else str(cpu), cpu)
        require(len(topology) >= 2, "Need two disjoint physical CPU groups")
        self.server_cpu, self.client_cpu = list(topology.values())[:2]
        self.report["cpu_allocation"] = {"server": self.server_cpu, "client": self.client_cpu,
                                          "topology": topology, "server_reactors": 1}
        self.checkpoint()

    def select_source(self, name, stage):
        require(name in ("baseline", NAME), "Unknown exact source arm")
        exact = self.contract["baseline" if name == "baseline" else "candidate"]
        self.commands.run("worktree-" + stage, ["git", "-C", self.a.repo, "worktree", "add", "--detach",
                                               self.source, exact["commit"]], self.a.output)
        self.git("full-checkout-" + stage, "sparse-checkout", "disable")
        require(self.git("head-" + stage, "rev-parse", "HEAD") == exact["commit"]
                and self.git("tree-" + stage, "rev-parse", "HEAD^{tree}") == exact["tree"],
                "Exact source identity differs")
        require(not self.git("clean-" + stage, "status", "--porcelain=v1", "--untracked-files=all"),
                "Exact source checkout is not clean")
        self.commands.run("original-source-manifest-" + stage,
                          [sys.executable, self.source / "tools/source_manifest.py", "check"], self.source, 180)
        directory = self.a.output / "sources" / stage
        directory.mkdir()
        shutil.copyfile(self.source / shared.SOURCE_MANIFEST, directory / "source-manifest.json")
        tracked = self.git("source-files-" + stage, "ls-files").splitlines()
        metadata = {}
        for relative in tracked:
            path = Path(relative)
            if path.name in ("Cargo.toml", "Cargo.lock", "rust-toolchain", "rust-toolchain.toml") or (
                    ".cargo" in path.parts and path.name in ("config", "config.toml")):
                destination = directory / "cargo-metadata" / relative
                destination.parent.mkdir(parents=True, exist_ok=True)
                shutil.copyfile(self.source / relative, destination)
                metadata[relative] = receipt(destination)
        # Evidence only: do not apply this patch, stage it, or regenerate a source manifest.
        log = self.commands.run("source-comparison-" + stage,
            ["git", "diff", "--binary", self.contract["baseline"]["commit"], exact["commit"]], self.source)
        shutil.copyfile(log / "stdout", directory / "comparison.patch")
        state = {**exact, "name": name, "clean": True, "repository_at_build": str(self.source),
                 "source_manifest": receipt(directory / "source-manifest.json"),
                 "cargo_metadata": metadata, "comparison_patch": receipt(directory / "comparison.patch"),
                 "patch_applied": False, "source_manifest_rewritten": False}
        save(directory / "source.json", state)
        return state

    def build(self, name, full=True):
        require(full, "This panel requires the complete service feature union")
        key = name + "-full"
        if key in self.builds:
            return self.builds[key]
        source = self.select_source(name, key)
        self.commands.run("cargo-fetch-" + key, [self.a.cargo, "fetch", "--locked"], self.source, 600, self.env)
        output = self.a.output / "builds" / key
        self.commands.run("build-" + key, [sys.executable, self.harness / "build.py", "--repo", self.source,
            "--output", output, "--target-dir", self.target, "--jobs", "2"], self.a.output,
            self.a.build_timeout, self.env)
        path = output / "manifest.json"
        manifest = json.loads(path.read_text())
        require(manifest["complete"] and not manifest["native_only"] and manifest["reused_cargo_json"] is None
                and manifest["profile"] == shared.PROFILE and manifest["driver_source_sha256"] == shared.DRIVER_SHA,
                "Build contract differs")
        require(manifest["repository"] == str(self.source) and manifest["source"] == {
            "head": source["commit"], "tree": source["tree"], "diff_sha256": EMPTY_SHA, "untracked": {}},
            "Build source is not the exact clean committed arm")
        require(manifest["rustc"] == self.report["toolchain"]["rustc"] + "\n"
                or manifest["rustc"].strip() == self.report["toolchain"]["rustc"].strip(), "Compiler differs")
        require(manifest["cargo"] == self.report["toolchain"]["cargo"].strip(), "Cargo differs")
        for key_env, value in {"CARGO_PROFILE_RELEASE_OPT_LEVEL": "3", "CARGO_PROFILE_RELEASE_LTO": "off",
                "CARGO_PROFILE_RELEASE_DEBUG": "0", "CARGO_PROFILE_RELEASE_CODEGEN_UNITS": "128",
                "CARGO_INCREMENTAL": "0", "CARGO_BUILD_JOBS": "2"}.items():
            require(manifest["environment"].get(key_env) == value, "Build environment differs: " + key_env)
        features = {}
        for target, expected in (("nazo_state", shared.CORE), ("nazo_state_server", shared.SERVER)):
            rows = [row for row in manifest["artifacts"] if row["target"]["name"] == target]
            require(rows and {tuple(sorted(row["features"])) for row in rows} == {tuple(expected)},
                    "Actual compiled feature union differs: " + target)
            require(all(row["profile"]["opt_level"] == "3" and not row["profile"]["debug_assertions"]
                        for row in rows), "Cargo profile differs")
            features[target] = expected
        require(set(manifest["binaries"]) == {"native-driver", "commands-driver", "wire-driver", "server"},
                "Missing full-build executables")
        for item in manifest["binaries"].values():
            binary = Path(item["path"])
            with binary.open("rb") as stream:
                require(stream.read(4) == b"\x7fELF", "Build output is not ELF")
            require(sha(binary) == item["sha256"], "ELF changed before freezing")
            binary.chmod(0o555)
        require(sha(self.source / shared.SOURCE_MANIFEST) == source["source_manifest"]["sha256"]
                and not self.git("post-build-clean-" + key, "status", "--porcelain=v1", "--untracked-files=all"),
                "Original source changed during build")
        original_receipt = receipt(path)
        frozen = self.a.output / ("frozen-source-" + name)
        self.commands.run("relocate-source-" + key,
            ["git", "-C", self.a.repo, "worktree", "move", self.source, frozen], self.a.output)
        require(receipt(path) == original_receipt, "A raw build manifest was rewritten during relocation")
        self.report["relocations"][key] = {"original_repository": str(self.source),
            "current_repository": str(frozen), "commit": source["commit"], "tree": source["tree"],
            "original_manifest_unchanged": True}
        self.report["builds"][key] = {"manifest": original_receipt, "source": source,
            "actual_features": features, "libraries": "Link-time hashes; target paths are mutable. ELF copies are frozen."}
        self.builds[key] = path
        self.checkpoint()
        return path

    def cell(self, *args, **kwargs):
        original = self.a
        inherited = copy.copy(original)
        inherited.phase = shared.RESTORED_PHASE
        self.a = inherited
        try:
            stage = super().cell(*args, **kwargs)
        finally:
            self.a = original
        if stage is not None:
            output = self.a.output / "runs" / stage["name"]
            rows = [json.loads(line) for line in (output / "runs.jsonl").read_text().splitlines()]
            stage["independent_gate_status"] = "checking"
            self.checkpoint()
            try:
                computed = independent_ratios(rows, stage["summary"])
                require(computed["valid"] == stage["valid"], "Independent raw validity differs")
                if stage["aa_gate"]:
                    require(stage["passed"] == (computed["valid"] and not computed["failed_aa_metrics"]),
                            "Independent AA decision differs")
            except BaseException:
                stage["independent_gate_status"] = "failed_preserved"
                stage["valid"] = False
                stage["passed"] = False
                self.checkpoint()
                raise
            save(output / "independent-gate.json", computed)
            stage["independent_gate"] = receipt(output / "independent-gate.json")
            stage["independent_gate_status"] = "verified"
            self.checkpoint()
        return stage

    def execute(self):
        self.prepare()
        control = self.build("baseline", True)
        self.smoke("control-baseline", control)
        candidate = self.build(NAME, True)
        self.smoke(NAME, candidate)
        rows = [self.paired("full-" + NAME, "baseline", control, candidate, workload, surface, mode)
                for surface, mode, workload in self.contract["cells_in_order"]]
        gate = shared.Study.promote("hll", rows)
        self.report["fixed_full_diagnostic"] = {
            "candidate": NAME, "control": "baseline", "comparison_cells": len(rows), "accepted": False,
            "all_cells_valid": gate["all_native_cells_valid"],
            "no_regression_beyond_tolerance": gate["no_regression_beyond_tolerance"],
            "primary_wins": gate["primary_wins"],
            "eligible_for_independent_review": gate["eligible_for_service"],
            "reason": "New single-key stream histogram/canonical representation; exact committed source comparison"}
        self.report["complete"] = True
        self.report["status"] = ("study_complete_with_inconclusive_cells" if self.report["inconclusive_cells"]
                                 else "study_complete_no_automatic_acceptance")
        self.checkpoint()


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--repo", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--execute", action="store_true")
    parser.add_argument("--cargo", default="cargo")
    parser.add_argument("--rustc", default="rustc")
    args = parser.parse_args(argv)
    args.repo, args.output = args.repo.resolve(), args.output.resolve()
    require(args.repo.is_dir() and not args.output.is_relative_to(args.repo), "Use a new external output directory")
    contract = read_contract()
    args.phase, args.wal_bound_profile = PHASE, "source-v1"
    args.budget_seconds, args.build_timeout = 6600, 1200
    args.output.mkdir(parents=True, exist_ok=False)
    initial = {"status": "preparing", "started": shared.now(), "executed": False, "complete": False}
    save(args.output / "result.json", initial)
    study = None
    try:
        save(args.output / "declaration.json", declaration(contract))
        harness = freeze_harness(args, contract)
        if not args.execute:
            save(args.output / "result.json", {**initial, "status": "planned_only", "finished": shared.now()})
            print(args.output / "declaration.json")
            return 0
        execution_guard(contract)
        require(sys.platform == "linux", "Measurement requires Linux process counters")
        require(os.environ.get("GITHUB_ACTIONS") == "true" and os.environ.get("RUNNER_ENVIRONMENT") == "github-hosted",
                "This frozen study authorizes an isolated GitHub-hosted runner only")
        study = Study(args, harness, contract)
        study.report["executed"] = True
        study.execute()
        return 0
    except BaseException as error:
        report = study.report if study else initial
        report.update(status="failed_preserved", complete=False,
            error={"type": type(error).__name__, "message": str(error), "traceback": traceback.format_exc()})
        save(args.output / "result.json", report)
        print(json.dumps({"error": str(error), "output": str(args.output)}), file=sys.stderr)
        return 1
    finally:
        if study:
            completed = {stage["name"] for stage in study.report["stages"]
                         if stage.get("skipped") or stage.get("complete")
                         and stage.get("independent_gate_status") == "verified"}
            study.report["uncompleted_declared_stages"] = [f"{kind}-full-{NAME}-{surface}-{mode}-{workload}"
                for surface, mode, workload in contract["cells_in_order"] for kind in ("aa", "ab")
                if f"{kind}-full-{NAME}-{surface}-{mode}-{workload}" not in completed]
            study.report.update(finished=shared.now(), host_finish=shared.host())
            study.checkpoint()


if __name__ == "__main__":
    def interrupted(signum, _frame):
        raise InterruptedError(f"Received signal {signum}; stop only this study's child group")
    signal.signal(signal.SIGTERM, interrupted)
    signal.signal(signal.SIGINT, interrupted)
    raise SystemExit(main())
