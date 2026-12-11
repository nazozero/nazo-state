#!/usr/bin/env python3
"""Exact-head TopK Cow staged study; preparation is inert until explicitly executed.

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
PHASE = "topk-cow-screen-and-conditional-full"
NAME = "topk-cow"
CONTRACT_PATH = HERE / "cow-contract.json"
EMPTY_SHA = hashlib.sha256(b"").hexdigest()
require, save, sha, receipt = shared.require, shared.save, shared.sha, shared.receipt


def read_contract(path=CONTRACT_PATH):
    contract = json.loads(Path(path).read_text())
    require(contract["schema"] == "pr158.session-g.topk-cow.contract.v1", "Unknown contract")
    require(contract["baseline"] == {"commit": shared.CACHE,
            "tree": "fa11bf84d1a857e89fd0af390f655de7fd4ccb36"}, "Baseline differs")
    require(contract["phase"] == PHASE, "Phase differs")
    pairs, seed, orders = shared.pair_contract(shared.RESTORED_PHASE)
    require(contract["pairs"] == pairs == 6 and contract["seed"] == seed == 15807
            and contract["schedule_per_cell"] == orders, "Inherited schedule differs")
    require(contract["window_ms"] == {"aa": 1000, "ab": 3000}
            and shared.ab_milliseconds(shared.RESTORED_PHASE) == 3000, "Windows differ")
    screen = [["native", "memory", "topk-collision-small"], ["native", "memory", "topk-matched"],
              ["commands", "memory", "topk-collision-small"], ["commands", "memory", "topk-matched"],
              ["native", "sync", "topk-decay-one"], ["tcp", "sync", "topk-collision-high"],
              ["native", "memory", "kv-get"], ["native", "memory", "kv-set"]]
    full = [[surface, mode, workload] for surface in ("native", "commands", "tcp")
            for mode, workloads in (("memory", shared.PANELS["topk-cache"] + ["kv-get", "kv-set"]),
                                    ("write", ["topk-collision-high", "topk-decay-one", "kv-set"]),
                                    ("sync", ["topk-collision-high", "topk-decay-one", "kv-set"]))
            for workload in workloads]
    remaining = [cell for cell in full if cell not in screen]
    require(contract["screen_common_cells_in_order"] == screen and len(screen) == 8
            and contract["complete_service_cells_in_order"] == full and len(full) == 36
            and contract["conditional_continuation_cells_in_order"] == remaining and len(remaining) == 28,
            "The fixed 8 + conditional 28 common roster differs")
    require(contract["mechanism_cells_in_order"] == [
            ["mechanism-native", "memory", "topk-cow-wide-borrowed"],
            ["mechanism-owned", "memory", "topk-cow-direct-owned"]], "Mechanism roster differs")
    require(contract["aa_bounds_inclusive"] == shared.AA_BOUNDS, "Measurement gates differ")
    require(contract["profile"] == shared.PROFILE and contract["core_features_exact"] == shared.CORE
            and contract["server_features_exact"] == shared.SERVER, "Profile or features differ")
    require(contract["samples"] == {"minimum": 1000, "maximum": 100000000, "warmup_batches": 4},
            "Sample contract differs")
    require(contract["caps"] == {"cell_max_ms": 15000, "wal_mib": 512, "study_seconds": 6600,
            "build_seconds": 1200, "stage_seconds": 240, "barrier_seconds": 90}, "Budget differs")
    require(contract["wal_bound_profile"] == "source-v1", "WAL bound profile differs")
    for name, expected in {**contract["inherited_files"], **(contract["supplement_files"] or {})}.items():
        path = HERE / name
        require(path.is_file() and path.stat().st_size == expected["bytes"]
                and sha(path) == expected["sha256"], "Frozen harness changed: " + name)
    return contract


def candidate_bound(contract):
    candidate = contract.get("candidate")
    return isinstance(candidate, dict) and all(
        isinstance(candidate.get(key), str) and len(candidate[key]) == 40
        and all(c in "0123456789abcdef" for c in candidate[key]) for key in ("commit", "tree"))


def execution_guard(contract):
    require(candidate_bound(contract), "Candidate commit/tree are unbound; no build or measurement allowed")
    require(contract.get("execution_enabled") is True, "Prepared contract is disabled; no execution allowed")
    require(contract["candidate"]["commit"] not in (shared.BASE, shared.CACHE, shared.ZERO,
                "4540bcad7ca718b87b9b03d1bcb7a20dcf34866f"),
            "The new candidate cannot be an old baseline or endpoint candidate")
    require(contract.get("supplement_files"), "Supplement source identities are unbound")
    evidence = contract.get("candidate_correctness_evidence")
    require(isinstance(evidence, dict) and evidence.get("commit") == contract["candidate"]["commit"]
            and evidence.get("scope") == "workflow_job" and evidence.get("job_name") == "correctness"
            and evidence.get("status") == "completed" and evidence.get("conclusion") == "success"
            and isinstance(evidence.get("run_id"), int) and isinstance(evidence.get("job_id"), int)
            and evidence.get("url") == "https://github.com/nazozero/nazo-state/actions/runs/"
                + str(evidence["run_id"]) + "/job/" + str(evidence["job_id"]),
            "Exact completed correctness-job evidence is pending; run/release status is not a substitute")

    reviews = contract.get("static_reviews", [])
    require(len(reviews) == 2 and len({row.get("reviewer") for row in reviews}) == 2
            and all(row.get("status") == "complete_no_static_blocker" for row in reviews),
            "Two completed static harness reviews are required")
    require(contract.get("static_review_sources") == review_sources(), "Reviewed harness source changed")


def review_sources():
    return {name: {"sha256": sha(HERE / name), "bytes": (HERE / name).stat().st_size}
            for name in ("cow_cloud.py", "cow_preflight.py", "cow_mechanism.py", "cow_mechanism.rs",
                         "cow_oracle.rs", "cow_parent_6f3.rs")}


def declaration(contract):
    return {**copy.deepcopy(contract), "declared_at_utc": shared.now(),
            "candidate_bound": candidate_bound(contract), "automatic_acceptance": False,
            "screen_nominal_timed_seconds_if_all_aa_pass": 10 * 2 * 6 * 4,
            "conditional_nominal_timed_seconds_if_all_aa_pass": 28 * 2 * 6 * 4,
            "maximum_measurement_invocations": 38 * 2 * 6 * 2,
            "inherited_schedule_key": shared.RESTORED_PHASE,
            "schedule_adapter": "Only the inherited six-pair scheduling key is used; all recipe source methods are replaced.",
            "resource_qualification": "The 6600s global command deadline includes both builds, supplement compilation, "
                "correctness smoke, independent durability and all conditionally authorized cells. Per-cell maxima can "
                "exceed this global budget. Exhaustion is incomplete evidence, never permission to rerun or raise a cap.",
            "limits": "Same hosted VM and serial processes do not prove physical isolation. Common TCP CPU is server-only; "
                "supplement CPU includes its driver loop/clock/histogram. P99 is a complete driver batch. "
                "Owned-object results are local diagnostics. Reopen is not a physical power-loss proof. No cross-job pooling."}


def freeze_harness(args, contract):
    root = args.output / "harness" / "tools" / "redis_compat"
    target = root / "pr158_session_g"
    target.mkdir(parents=True)
    files = {}
    names = [*contract["inherited_files"], "cow_cloud.py", "cow_preflight.py",
             "cow-contract.json", "cow-contract.md", "cow_mechanism.py", "cow_mechanism.rs",
             "cow_oracle.rs", "cow_parent_6f3.rs", "README.md"]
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


def assess(rows):
    invalid = [row["name"] for row in rows if not row.get("valid") or row.get("summary") is None]
    adverse = []
    for row in rows:
        if not row.get("valid") or row.get("summary") is None:
            continue
        medians = row["summary"]["paired_medians"]
        failed = [metric for metric, (low, _) in shared.AA_BOUNDS.items()
                  if metric == "commands_per_second" and medians[metric] < low]
        failed += [metric for metric, (_, high) in shared.AA_BOUNDS.items()
                   if metric != "commands_per_second" and medians[metric] > high]
        if failed:
            adverse.append({"stage": row["name"], "metrics": failed})
    return {"invalid_or_unresolved": invalid, "valid_adverse_cells": adverse,
            "all_valid_and_no_adverse": not invalid and not adverse, "automatic_acceptance": False}


def screen_gate(rows):
    require(len(rows) == 10, "The complete ten-cell screen is required")
    result = assess(rows)
    primary = [row for row in rows if row["workload"] == "topk-cow-wide-borrowed"]
    require(len(primary) == 1, "Exactly one borrowed mechanism primary is required")
    row = primary[0]
    metrics = row["summary"]["paired_medians"] if row.get("valid") and row.get("summary") else None
    win = bool(metrics and (metrics["commands_per_second"] > 1.05 or metrics["cpu_ns_per_command"] < 0.95
                            or metrics["p99_us"] < 0.85))
    allowed = result["all_valid_and_no_adverse"] and win
    return {**result, "mechanism_primary_win": win, "continue_to_preregistered_28": allowed,
            "reason": "screen_gate_passed" if allowed else "critical_unknown_or_valid_regression" if not result["all_valid_and_no_adverse"]
                      else "borrowed_mechanism_benefit_not_established", "ten_cells_are_not_final_acceptance": True}


class Study(shared.Study):
    def __init__(self, args, harness, contract):
        self.contract = contract
        self.mechanisms = {}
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
            "research/pr158-session-g/topk-cow-20261211/README.md",
            "research/pr158-session-g/topk-cow-20261211/static-review.json")
        require(all(path in (shared.SOURCE_MANIFEST, "src/native/probabilistic/topk.rs", *permitted_documents)
                    or path.startswith("src/native/probabilistic/topk/") for path in changed),
                "Candidate changes a path outside the isolated TopK module")
        require("src/native/probabilistic/topk/cow_tests/parent_6f3.rs" in changed, "Missing frozen 6f3 oracle")
        wal_diff = self.commands.text("unchanged-wal-core", ["git", "diff", "--name-only", baseline, candidate,
            "--", *self.contract["wal_unchanged_paths"]], self.a.repo)
        require(not wal_diff, "Source-v1 storage/execution dependency changed")
        self.report["candidate_changed_paths"] = changed
        self.report["source_v1_reuse"] = {"unchanged_paths": self.contract["wal_unchanged_paths"],
            "driver_sha256": shared.DRIVER_SHA,
            "qualification": "Same fixed driver and unchanged storage/command path. The independent frozen "
                "parent oracle must pass for the new TopK. Every measured persistent invocation also checks "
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
        for role, item in manifest["binaries"].items():
            binary = Path(item["path"])
            with binary.open("rb") as stream:
                require(stream.read(4) == b"\x7fELF", "Build output is not ELF")
            require(sha(binary) == item["sha256"], "ELF changed before freezing")
            binary.chmod(0o555)
            self.freeze_elf(key + "/" + role, item)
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
        self.build_mechanism(name, path, manifest)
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

    def freeze_elf(self, label, binary):
        source = Path(binary["path"]).resolve()
        require(sha(source) == binary["sha256"], "Actual ELF changed before artifact preservation")
        directory = self.a.output / "elf-bodies"
        directory.mkdir(exist_ok=True)
        target = directory / (binary["sha256"] + ".elf")
        if not target.exists():
            shutil.copyfile(source, target)
            target.chmod(0o444)
        require(sha(target) == binary["sha256"], "Preserved unique ELF body differs")
        entry = self.report.setdefault("elf_bodies", {}).setdefault(binary["sha256"],
            {"body": receipt(target), "consumers": []})
        entry["consumers"].append({"label": label, "original_output_path": str(source)})
        save(self.a.output / "elf-index.json", self.report["elf_bodies"])

    def build_mechanism(self, name, product_path, product):
        directory = product_path.parent
        output = directory / "mechanism-driver"
        library = product["libraries"]["nazo_state"]
        require(sha(library["path"]) == library["sha256"], "Native library changed before supplement linkage")
        command = [self.a.rustc, "--edition=2024", "-C", "opt-level=3", "-C", "lto=off",
                   "-C", "codegen-units=128", "-C", "debuginfo=0", "--extern", "nazo_state=" + library["path"]]
        for path in sorted({str(Path(f).parent) for artifact in product["artifacts"] for f in artifact["filenames"]}):
            command += ["-L", "dependency=" + path]
        command += [self.harness / "cow_mechanism.rs", "-o", output]
        self.commands.run("compile-mechanism-" + name, command, self.a.output, 180, self.env)
        with output.open("rb") as stream:
            require(stream.read(4) == b"\x7fELF", "Supplement output is not ELF")
        output.chmod(0o555)
        self.freeze_elf(name + "/mechanism-driver", {"path": str(output), "sha256": sha(output)})
        binding = {"schema": "pr158.session-g.topk-cow.mechanism-build.v1", "complete": True,
                   "source": product["source"], "profile": product["profile"],
                   "product_manifest": {"path": str(product_path), **receipt(product_path)},
                   "native_library_at_link": library, "core_features_exact": self.contract["core_features_exact"],
                   "rustc": product["rustc"], "compiler_command": list(map(str, command)),
                   "source_files": {name: receipt(self.harness / name) for name in self.contract["supplement_files"]},
                   "binary": {"path": str(output), **receipt(output)},
                   "not_the_common_driver": True, "no_product_receipt_rewritten": True}
        path = directory / "mechanism.json"
        save(path, binding)
        self.mechanisms[name] = path
        self.report.setdefault("mechanism_builds", {})[name] = {"manifest": str(path), **receipt(path)}
        smoke = self.commands.run("mechanism-correctness-" + name,
                                  [output, "self-test"], self.a.output, 90, self.env)
        require(json.loads((smoke / "stdout").read_text()) == {"supplement_correctness": True,
                "complete_state_checks": 264, "not_performance": True}, "Supplement correctness receipt differs")
        self.checkpoint()

    def mechanism_cell(self, name, control, candidate, surface, workload, aa):
        output = self.a.output / "runs" / name
        stage = {"name": name, "surface": surface, "mode": "memory", "workload": workload,
                 "not_end_to_end_service": surface == "mechanism-owned", "supplementary_mechanism": True,
                 "aa_gate": aa, "started": shared.now(), "complete": False}
        self.report["stages"].append(stage)
        self.checkpoint()
        command = [sys.executable, self.harness / "cow_mechanism.py", "--role", "control=" + str(control),
                   "--role", "candidate=" + str(candidate), "--output", output, "--cpus", self.server_cpu,
                   "--workload", workload, "--phase", "aa" if aa else "ab", "--contract", self.harness / "cow-contract.json"]
        self.commands.run(name, command, self.a.output, 240, self.env)
        plan = json.loads((output / "plan.json").read_text())
        expected = [[block, role, [surface, "memory", workload]]
                    for block, pair in enumerate(self.contract["schedule_per_cell"]) for role in pair]
        require(plan["schedule"] == expected, "Supplement schedule differs")
        require(plan["contract_sha256"] == sha(self.harness / "cow-contract.json"), "Supplement contract differs")
        rows = [json.loads(line) for line in (output / "runs.jsonl").read_text().splitlines()]
        require(len(rows) == len(expected), "Missing supplement rows")
        for row, (block, role, shape) in zip(rows, expected, strict=True):
            require([row["surface"], row["mode"], row["workload"]] == shape
                    and (row["block"], row["role"]) == (block, role)
                    and row["final_state_verified"], "Supplement row/oracle differs")
            require(row["mechanism_manifest_sha256"] == sha(control if role == "control" else candidate),
                    "Supplement linked product binding differs")
        summary = json.loads((output / "summary.json").read_text())
        require(len(summary) == 1, "Expected one supplemental summary")
        summary = summary[0]
        computed = independent_ratios(rows, summary)
        stage.update(complete=True, finished=shared.now(), valid=computed["valid"], summary=summary,
                     independent_gate_status="verified")
        save(output / "independent-gate.json", computed)
        stage["independent_gate"] = receipt(output / "independent-gate.json")
        if aa:
            stage.update(failed_metrics=computed["failed_aa_metrics"],
                         passed=computed["valid"] and not computed["failed_aa_metrics"])
            if not stage["passed"]:
                self.report["inconclusive_cells"].append({"stage": name, "reason": "invalid_or_noisy_aa"})
        elif not stage["valid"]:
            self.report["inconclusive_cells"].append({"stage": name, "reason": "ab_sample_time_or_metric_gate"})
        self.checkpoint()
        return stage

    def paired_mechanism(self, surface, workload):
        label = NAME + "-" + surface + "-memory-" + workload
        control, candidate = self.mechanisms["baseline"], self.mechanisms[NAME]
        aa = self.mechanism_cell("aa-" + label, control, control, surface, workload, True)
        if not aa["passed"]:
            skipped = {"name": "ab-" + label, "surface": surface, "mode": "memory", "workload": workload,
                       "valid": False, "summary": None, "skipped": True,
                       "reason": "A/A inconclusive; no A/B attribution", "aa_stage": aa["name"]}
            self.report["stages"].append(skipped)
            self.checkpoint()
            return skipped
        return self.mechanism_cell("ab-" + label, control, candidate, surface, workload, False)

    def execute(self):
        self.prepare()
        control = self.build("baseline", True)
        self.smoke("control-baseline", control)
        candidate = self.build(NAME, True)
        self.smoke(NAME, candidate)
        common = [self.paired(NAME, "baseline", control, candidate, workload, surface, mode)
                  for surface, mode, workload in self.contract["screen_common_cells_in_order"]]
        mechanisms = [self.paired_mechanism(surface, workload)
                      for surface, _, workload in self.contract["mechanism_cells_in_order"]]
        screen = screen_gate(common + mechanisms)
        self.report.update(screen=screen, screen_complete=True, full_service_complete=False,
                           automatic_acceptance=False)
        self.checkpoint()
        if not screen["continue_to_preregistered_28"]:
            self.report.update(complete=True, status="screen_complete_HOLD_continuation_not_triggered",
                continuation={"triggered": False, "reason": screen["reason"],
                              "not_executed_cells": self.contract["conditional_continuation_cells_in_order"]})
            self.checkpoint()
            return
        self.report["continuation"] = {"triggered": True, "same_binaries": True,
            "common_screen_observations_reused": [row["name"] for row in common], "no_reruns": True}
        self.checkpoint()
        remaining = [self.paired(NAME, "baseline", control, candidate, workload, surface, mode)
                     for surface, mode, workload in self.contract["conditional_continuation_cells_in_order"]]
        final = assess(common + remaining + mechanisms)
        self.report.update(full_service_complete=True, complete=True, final_review=final,
            status="full_study_complete_for_independent_review" if final["all_valid_and_no_adverse"]
                   else "full_study_complete_HOLD", automatic_acceptance=False)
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
            common = contract["screen_common_cells_in_order"]
            if study.report.get("continuation", {}).get("triggered"):
                common = common + contract["conditional_continuation_cells_in_order"]
            declared = [f"{kind}-{NAME}-{surface}-{mode}-{workload}"
                        for surface, mode, workload in common + contract["mechanism_cells_in_order"]
                        for kind in ("aa", "ab")]
            completed = {stage["name"] for stage in study.report["stages"]
                         if stage.get("skipped") or stage.get("complete")
                         and stage.get("independent_gate_status") == "verified"}
            study.report["uncompleted_authorized_stages"] = [name for name in declared if name not in completed]
            study.report.update(finished=shared.now(), host_finish=shared.host())
            study.checkpoint()


if __name__ == "__main__":
    def interrupted(signum, _frame):
        raise InterruptedError(f"Received signal {signum}; stop only this study's child group")
    signal.signal(signal.SIGTERM, interrupted)
    signal.signal(signal.SIGINT, interrupted)
    raise SystemExit(main())
