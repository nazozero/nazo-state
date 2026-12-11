#!/usr/bin/env python3
"""One-runner G phase: smoke, Native screening, or a fixed full diagnostic.

This adapter leaves build.py, run.py, durability.py and driver.rs unchanged.
Only --execute permits subprocesses, builds or measurements. --phase smoke
never supplies performance evidence. Output must be a new, external directory.

The small Commands/receipt/host scaffold is adapted from session E's local
ci_study.py draft read on 2026-12-11T10:08:16Z (SHA256 below). It is frozen as
G code here, not attributed to an unpublished E commit. G owns its identity,
source isolation, feature checks, scheduling and measurement decisions.
"""
import argparse
from datetime import datetime, timezone
import hashlib
import json
import math
import os
from pathlib import Path
import platform
import random
import shutil
import signal
import subprocess
import sys
import time
import traceback

sys.dont_write_bytecode = True
HERE = Path(__file__).resolve().parent
BASE = "3207c15d75d926846fde6d3e368d4de81a4dca3d"
BASE_TREE = "c91a238e945668baa3a291efc6ee47609bcacc4b"
CACHE = "6f3e7a0807aafeb78c6c3f14b57a4218d0695649"
TWA = "5f4e63e692ee553e4019dde6493ab9e94262e5cc"
GORILLA = "c7f2beee91768bf0b73d5db8ad3ca2fc528ab753"
CAPACITY = "8c10ea01c39e34a34d4f0cc6b14e63a73745cc7b"
ZERO = "f3e3b70319a869f8763db7b6e26d01359a9a8bbc"
HLL = "e87f0f643264cc73960f729c7283587175644a1e"
HLL_RESTORED = "ba452da7de0f9959eac6b16e0ad019e5a9db978c"
HLL_RESTORED_TREE = "e399d60829eb279e599f36b8b8dfb005f31b82fc"
RESTORED_PHASE = "full-hll-restored"
RESTORED_NAME = "hll-restored"
DRIVER_SHA = "1068c4c3392a9737c6031b34d447265da477571333227a1b0c9080e6bca0ca15"
E_PROVENANCE = {
    "path": "research/pr158-session-e-20261211/ci_study.py",
    "sha256": "ecffda208162dba2c620ab7f4c7b94e7c9ea94eaea84ecee70a959e881e85efa",
    "read_at_utc": "2026-12-11T10:08:16Z", "status": "local draft; no E commit asserted",
    "reuse": "bounded serial command groups, command receipts, host snapshot",
}
INHERITED_COUNTEREXAMPLES = [{
    "url": "https://github.com/nazozero/nazo-state/pull/158#issuecomment-7617204248",
    "reported_at_utc": "2026-12-11T10:18:41Z", "session": "D",
    "observation": "Four remote paired jobs could read the baseline in the input object store, "
                   "but shared clones failed to read its tree during checkout.",
    "consequence": "Use one detached worktree in the original object store; no clone retry, "
                   "cross-object-store copy, permission workaround or invented objects.",
}]
CORE = sorted("fixed-clock json key-watch persistence probabilistic search timeseries vector".split())
SERVER = sorted("default probabilistic sentinel timeseries vector".split())
PROFILE = "research-o3-lto-off-cgu128-debug0"
SOURCE_MANIFEST = "docs/convergence/source-manifest.json"
TOPK_PATH = "src/native/probabilistic/topk.rs"
RECIPES = {
    "baseline": [],
    "topk-cache": [(BASE, CACHE, [TOPK_PATH])],
    "twa": [(CACHE, TWA, ["src/native/timeseries/aggregate.rs"])],
    "gorilla": [(TWA, GORILLA, ["src/native/timeseries/chunk.rs"])],
    "capacity": [(GORILLA, CAPACITY, ["src/native/timeseries.rs", "src/native/timeseries/context.rs"])],
    "topk-zero": [(BASE, CACHE, [TOPK_PATH]), (CAPACITY, ZERO, [TOPK_PATH])],
    "hll": [(BASE, HLL, ["src/native/hyperloglog.rs", "src/native/hyperloglog/tests.rs",
                         "src/native/hyperloglog/tests/parent_3207.rs"])],
}
RECIPES[RESTORED_NAME] = [*RECIPES["hll"], (HLL, HLL_RESTORED, ["src/native/hyperloglog.rs"])]
# Each target retains ordinary-path and unused-capability controls. The zero
# contrast has cache as its control; it never claims a baseline-only effect.
PANELS = {
    "topk-cache": ["topk-collision-high", "topk-collision-small", "topk-matched", "topk-decay-one"],
    "twa": ["ts-twa-regular", "ts-twa-irregular", "ts-twa-trailing-nan", "ts-range-irregular"],
    "gorilla": ["ts-range-regular", "ts-range-irregular", "ts-upsert-irregular", "ts-append-regular"],
    "capacity": ["ts-upsert-regular", "ts-upsert-irregular", "ts-append-irregular", "ts-range-regular"],
    "topk-zero": ["topk-collision-high", "topk-collision-small", "topk-matched", "topk-decay-one"],
    "hll": ["hll-cached-dense", "hll-cached-sparse", "hll-refresh", "hll-pfadd-existing", "hll-missing"],
}
# The new full phase does not expand the original native-screen default panel.
NATIVE_CANDIDATES = tuple(PANELS)
PANELS[RESTORED_NAME] = PANELS["hll"]
PRIMARY = {
    "topk-cache": ["topk-collision-high"],
    "twa": ["ts-twa-regular", "ts-twa-irregular", "ts-twa-trailing-nan"],
    "gorilla": ["ts-range-regular", "ts-range-irregular", "ts-upsert-irregular", "ts-append-regular"],
    "capacity": ["ts-upsert-regular", "ts-upsert-irregular", "ts-append-irregular"],
    "topk-zero": ["topk-collision-high", "topk-collision-small"],
    "hll": ["hll-cached-dense", "hll-cached-sparse"],
}
PRIMARY[RESTORED_NAME] = PRIMARY["hll"]
PERSISTENT = {"topk-cache": "topk-collision-high", "topk-zero": "topk-collision-high",
              "gorilla": "ts-upsert-irregular", "capacity": "ts-upsert-irregular",
              "twa": "ts-twa-irregular", "hll": "hll-refresh"}
PERSISTENT[RESTORED_NAME] = PERSISTENT["hll"]
AA_BOUNDS = {"commands_per_second": [0.95, 1.05], "cpu_ns_per_command": [0.95, 1.05],
             "p99_us": [0.85, 1.15], "rss_kib": [0.95, 1.05], "pss_kib": [0.95, 1.05]}
METRICS = tuple(AA_BOUNDS)
PAIRS, SCHEDULE_SEED = 4, 15813
FULL_DIAGNOSTICS = {"full-topk-zero": "topk-zero", "full-hll": "hll",
                    "full-topk-cache": "topk-cache", "full-twa": "twa", "full-capacity": "capacity",
                    RESTORED_PHASE: RESTORED_NAME}
FULL_REASONS = {
    "topk-zero": "Exact-zero SplitMix draw skipping, with cached-likelihood control",
    "hll": "Borrowed cached PFCOUNT with complete sparse validation",
    "topk-cache": "Reuse unchanged collision likelihood while preserving every random observation",
    "twa": "Stream the same adjacent-point integration without the temporary point Vec",
    "capacity": "Reserve the complete exact TimeSeries encoded length once",
    RESTORED_NAME: "Retain the borrowed cached PFCOUNT path while restoring the baseline public dense/decode bodies",
}
NATIVE_SCREEN_EVIDENCE = {
    "run_id": 48764248662, "job_id": 149911783437, "artifact_id": 16514025609,
    "zip_sha256": "8d61ebcfdcff0578e3f3cfc572266f97906cc5b16267666cdd6b8428d57b4532",
    "eligible": ["topk-cache", "twa", "capacity"],
    "not_accepted": "This declares their first complete service-build follow-up, not automatic integration.",
    "rejected": "Word-wide Gorilla: regular range 0.7695x throughput/1.2995x CPU; no full follow-up scheduled.",
}
RISK_PHASE = "full-hll-risk"
RISK_CELLS = [
    ("commands", "memory", "hll-pfadd-existing"), ("commands", "memory", "kv-get"),
    ("commands", "sync", "hll-refresh"), ("commands", "sync", "kv-set"),
    ("native", "sync", "hll-refresh"), ("native", "sync", "kv-set"),
    ("native", "write", "hll-refresh"), ("native", "write", "kv-set"),
    ("commands", "write", "hll-refresh"), ("commands", "write", "kv-set"),
    ("tcp", "write", "hll-refresh"), ("tcp", "write", "kv-set"),
    ("tcp", "memory", "hll-missing"), ("tcp", "memory", "kv-get"),
]
RISK_EVIDENCE = {
    "run_id": 48764248662, "job_id": 149911782830, "artifact_id": 16512548275,
    "zip_sha256": "c349f7a1c2b6d92e1ebb96c0a957a52e0ac4e6373cf2755cf3bcb93b3db3a57c",
    "observed": "Commands PFADD-existing 0.9493x throughput with heterogeneous pairs; Commands Sync refresh "
                "0.9592x/1.0692x CPU; five Write A/A cells stopped at conservative WAL caps; Native Sync "
                "refresh A/A CPU exceeded 5%; TCP missing 0.9717x throughput. Original rows are retained.",
    "decision": "Same frozen product sources; fixed six longer pairs, associated ordinary controls, "
                "source-derived WAL caps. This is not an automatic retry or a replacement of the first study.",
}
RESTORED_CELLS = [
    (surface, mode, workload)
    for surface in ("native", "commands", "tcp")
    for mode, workloads in (("memory", PANELS["hll"] + ["kv-get", "kv-set"]),
                            ("write", ["hll-refresh", "kv-set"]),
                            ("sync", ["hll-refresh", "kv-set"]))
    for workload in workloads
]
RESTORED_FOLLOWUP = {
    "harness_base": "9200740bb0ca24f23b8b12785895952c17dc5edb",
    "candidate_commit": HLL_RESTORED, "candidate_tree": HLL_RESTORED_TREE,
    "inherited_hll_commit": HLL, "previous_full_study": RISK_EVIDENCE,
    "previous_risk_study": {
        "run_id": 48772292795, "artifact_id": 16518796766,
        "zip_sha256": "b6fa35614e9a61d5fdc73ed272c988945aa5ce9f20d361f215a51cbd4b9c8ce1",
        "observed": "Commands Write refresh throughput 0.8701855475512066x, CPU/command 1.1491636299339743x; "
                    "TCP Write refresh P99 1.43023868362192x. These original e87 risks remain recorded; "
                    "the new source is a hypothesis to test, not an assumed repair.",
    },
    "source_change": "Only restore the baseline bodies of public HyperLogLog::dense and ::decode; "
                     "the borrowed cached-count path and its differential tests remain from e87f0f6.",
    "decision": "Declare the entire 33-cell panel with the same six pairs and windows before this new source "
                "is measured. No old absolute result or ratio is pooled with this within-runner comparison. "
                "Neither this declaration nor an older candidate's success accepts the restored candidate.",
    "cells_in_order": RESTORED_CELLS,
}


def pair_contract(phase):
    if phase in (RISK_PHASE, RESTORED_PHASE):
        return 6, 15807, [["candidate", "control"], ["control", "candidate"],
                          ["control", "candidate"], ["candidate", "control"],
                          ["candidate", "control"], ["control", "candidate"]]
    return PAIRS, SCHEDULE_SEED, [["control", "candidate"], ["candidate", "control"]] * 2


def ab_milliseconds(phase):
    return 3000 if phase in (RISK_PHASE, RESTORED_PHASE) else 1500


def require(ok, message):
    if not ok:
        raise RuntimeError(message)


def finite_positive(value):
    return value is not None and math.isfinite(value) and value > 0


def failed_aa_metrics(medians):
    return [metric for metric, (low, high) in AA_BOUNDS.items()
            if not finite_positive(medians[metric]) or not low <= medians[metric] <= high]


def now():
    return datetime.now(timezone.utc).isoformat()


def sha(path):
    with Path(path).open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def save(path, value):
    Path(path).write_text(json.dumps(value, indent=2, ensure_ascii=False) + "\n")


def receipt(path):
    path = Path(path).resolve()
    return {"path": str(path), "sha256": sha(path), "bytes": path.stat().st_size}


def host():
    def read(path):
        return Path(path).read_text().strip() if Path(path).is_file() else None
    return {"at": now(), "uname": platform.uname()._asdict(), "python": sys.version,
            "affinity": sorted(os.sched_getaffinity(0)), "cpuinfo": read("/proc/cpuinfo"),
            "loadavg": read("/proc/loadavg"), "meminfo": read("/proc/meminfo"),
            "cpu_stat": read("/proc/stat"), "cgroup_cpu_max": read("/sys/fs/cgroup/cpu.max"),
            "boot_id": read("/proc/sys/kernel/random/boot_id")}


class Commands:
    """Session E's serial child-group/receipt design, adapted without its study."""
    def __init__(self, root, budget):
        self.root, self.deadline, self.index = root, time.monotonic() + budget, 0
        root.mkdir()

    @staticmethod
    def stop(process):
        for sig in (signal.SIGTERM, signal.SIGKILL):
            try:
                os.killpg(process.pid, sig)
            except ProcessLookupError:
                return
            try:
                process.wait(timeout=3)
            except subprocess.TimeoutExpired:
                pass

    def run(self, label, argv, cwd, timeout=120, env=None):
        timeout = min(timeout, self.deadline - time.monotonic())
        require(timeout > 0, "Study budget exhausted; this output will not be resumed")
        directory = self.root / f"{self.index:03d}-{label}"
        self.index += 1
        directory.mkdir()
        argv = [str(item) for item in argv]
        record = {"argv": argv, "cwd": str(cwd), "started": now(), "timeout_seconds": timeout,
                  "complete": False}
        save(directory / "command.json", record)
        started, process = time.monotonic(), None
        print(json.dumps({"at": now(), "command": label, "event": "start"}), flush=True)
        try:
            with (directory / "stdout").open("wb") as out, (directory / "stderr").open("wb") as err:
                process = subprocess.Popen(argv, cwd=cwd, env=env, stdout=out, stderr=err,
                                           start_new_session=True)
                while True:
                    try:
                        process.wait(timeout=min(20, max(0.01, timeout - (time.monotonic() - started))))
                        break
                    except subprocess.TimeoutExpired:
                        require(time.monotonic() - started < timeout, f"Command budget exhausted: {label}")
                        print(json.dumps({"at": now(), "command": label, "event": "running"}), flush=True)
                require(process.returncode == 0, f"Command failed ({process.returncode}): {label}")
                record["complete"] = True
        except BaseException as error:
            record["error"] = {"type": type(error).__name__, "message": str(error)}
            if process is not None:
                self.stop(process)
            raise
        finally:
            record.update(finished=now(), elapsed_seconds=time.monotonic() - started,
                          returncode=process.returncode if process else None,
                          stdout=receipt(directory / "stdout"), stderr=receipt(directory / "stderr"))
            save(directory / "result.json", record)
            print(json.dumps({"at": now(), "command": label, "event": "finish",
                              "complete": record["complete"]}), flush=True)
        return directory

    def text(self, label, argv, cwd, **kwargs):
        return (self.run(label, argv, cwd, **kwargs) / "stdout").read_text().strip()


def freeze_harness(args):
    root = args.output / "harness" / "tools" / "redis_compat"
    target = root / "pr158_session_g"
    target.mkdir(parents=True)
    files = {}
    names = ("build.py", "run.py", "durability.py", "driver.rs", "README.md", "wal-bound-proof.md")
    if args.phase == RESTORED_PHASE:
        names += ("restored-contract.md", "restored_preflight.py")
    for name in names:
        source, destination = args.harness_root / name, target / name
        shutil.copy2(source, destination)
        require(sha(source) == sha(destination), "Harness changed while freezing: " + name)
        files[name] = receipt(destination)
    shutil.copy2(__file__, target / "cloud.py")
    files["cloud.py"] = receipt(target / "cloud.py")
    helper = root / "pr158_performance" / "run.py"
    helper.parent.mkdir()
    source = args.harness_root.parent / "pr158_performance" / "run.py"
    shutil.copy2(source, helper)
    require(sha(source) == sha(helper), "Transitive helper changed while freezing")
    files["../pr158_performance/run.py"] = receipt(helper)
    require(files["driver.rs"]["sha256"] == DRIVER_SHA, "Driver differs from the declared repaired 1068c4c3 source")
    for item in files.values():
        Path(item["path"]).chmod(0o444)
    save(args.output / "harness-manifest.json", files)
    return target


def declaration(args):
    pairs, seed, expected_orders = pair_contract(args.phase)
    ab_ms = ab_milliseconds(args.phase)
    rng = random.Random(seed)
    orders = []
    for _ in range(pairs):
        cases, roles = [0], ["control", "candidate"]
        rng.shuffle(cases)
        rng.shuffle(roles)
        orders.append(roles)
    require(orders == expected_orders,
            "Python random schedule differs; do not run an unbalanced replacement")
    selected = args.candidates if args.phase == "native-screen" else (
        ["hll"] if args.phase == RISK_PHASE else
        [FULL_DIAGNOSTICS[args.phase]] if args.phase in FULL_DIAGNOSTICS else [])
    cells = (len(RISK_CELLS) if args.phase == RISK_PHASE else
             sum(len(PANELS[name]) + 2 for name in selected) if args.phase == "native-screen" else
             3 * sum(len(PANELS[name]) + 2 + 4 for name in selected))
    return {"schema": "pr158.session-g.cloud.v2", "declared_at_utc": now(), "phase": args.phase,
            "baseline": {"commit": BASE, "tree": BASE_TREE}, "recipes": RECIPES,
            "candidate_order": selected, "control": {name: "topk-cache" if name == "topk-zero" else "baseline"
                                                       for name in selected},
            "profile": PROFILE, "core_features_exact": CORE, "server_features_exact": SERVER,
            "driver_sha256": DRIVER_SHA, "e_scaffold_provenance": E_PROVENANCE,
            "inherited_counterexamples": INHERITED_COUNTEREXAMPLES,
            "panels": {name: PANELS[name] + ["kv-get", "kv-set"] for name in selected},
            "primary_cases": PRIMARY, "persistent_workloads": PERSISTENT,
            "schedule_per_cell": orders, "pairs": pairs, "seed": seed,
            "window_ms": {"aa": 1000, "ab": ab_ms},
            "risk_followup": {"evidence": RISK_EVIDENCE, "cells": RISK_CELLS} if args.phase == RISK_PHASE else None,
            "restored_hll_followup": RESTORED_FOLLOWUP if args.phase == RESTORED_PHASE else None,
            "native_screen_followup": NATIVE_SCREEN_EVIDENCE if args.phase in (
                "full-topk-cache", "full-twa", "full-capacity") else None,
            "aa_bounds_inclusive": AA_BOUNDS, "aa_purpose": "validity only; no bias subtraction",
            "screening_rule": "All Native sample/time/P99 gates, no median regression beyond AA tolerances in any cell; "
                         "at least one declared primary cell gains >5% throughput or CPU, or >15% P99. "
                         "This records eligibility for a future separately declared cohort, and never schedules one "
                         "automatically. No acceptance or universal Pareto claim follows.",
            "fixed_full_diagnostics": {name: FULL_DIAGNOSTICS[name] for name in ("full-topk-zero", "full-hll")},
            "diagnostic_selection": ("Complete fixed panel for the restored public-decoder HLL source; see restored_hll_followup." if args.phase == RESTORED_PHASE else
                                    "Explicit fixed risk follow-up after the first HLL full study; see risk_followup." if args.phase == RISK_PHASE else
                                    "First complete-service follow-up after the declared Native screening gate; see native_screen_followup." if args.phase in (
                                        "full-topk-cache", "full-twa", "full-capacity") else
                                    "TopK exact-zero and HLL are fixed before observing Native data. Their independent "
                                    "jobs run even if Native controls are inconclusive; no Native result is an input. "
                                    "All other full candidate cohorts need a later explicit declaration."),
            "full_followup": "Full Native/EmbeddedCommands/TCP memory panels; Write/Sync changed-path plus KV SET "
                             "at 32 TS points; independent untimed Write/Sync controls on BOTH full source arms. "
                             "No absolute results or ratios are combined between runner jobs.",
            "declared_comparison_cells": cells,
            "nominal_timed_intervals_seconds_if_all_aa_pass": cells * 2 * pairs * (1 + ab_ms / 1000),
            "duration_qualification": "Only the requested measured-interval sum, not a completion-time estimate. "
                                      "Setup, minimum-sample extensions, build, verification and artifact costs are additional.",
            "milliseconds": {"smoke": 1, "aa": 1000, "ab": ab_ms},
            "samples": {"smoke": 1, "minimum_performance": 1000, "maximum": 100000000},
            "caps": {"cell_max_ms": 15000, "wal_mib": 512, "job_seconds": args.budget_seconds,
                     "one_build_seconds": args.build_timeout, "wal_bound_profile": args.wal_bound_profile},
            "restored_resource_contract": {
                "comparison_cells": 33, "measurement_stages_if_all_aa_pass": 66,
                "measurement_invocations_if_all_aa_pass": 792,
                "requested_measurement_intervals_seconds": 1584,
                "sum_of_per_invocation_max_ms_seconds": 11880,
                "measurement_stage_subprocess_limit_seconds": 240,
                "total_study_limit_seconds": args.budget_seconds,
                "qualification": "15s is checked between complete batches, not a hard interruption of a batch. "
                    "The theoretical sum when every invocation extends to that limit exceeds the study budget. "
                    "The 6600s global command deadline also pays for two builds, source preparation, smoke and "
                    "durability checks. It is a resource cap, not a promise that every slow legal window completes. "
                    "A budget exhaustion preserves failed/unfinished stages and the declared unexecuted cells; "
                    "it is not a complete or accepted panel. Existing command/stage timeouts are unchanged.",
            } if args.phase == RESTORED_PHASE else None,
            "source_policy": "One fresh private checkout at a constant path; baseline plus only listed commit diffs. "
                             "Full Cargo root/config/lock metadata retained; shared private target; build.py cleans "
                             "nazo-state and nazo-state-server before every build. No cross-path rlib reuse.",
            "failure_policy": "No retry, sample deletion, failed-cell imputation, threshold adjustment, output reuse "
                              "or automatic adoption. A/A runs anew for each candidate/stage/cell. An invalid/noisy "
                              "A/A preserves all declared pairs, skips only that cell's A/B, and makes that candidate's "
                              "automatic promotion inconclusive; other predeclared cells continue. Source, identity, "
                              "profile, scheduling and functional-oracle errors still fail the study.",
            "limits": "Same Linux VM and serial commands do not rule out cloud co-tenancy. P99 describes a complete "
                      "driver batch; command/primary rates keep their recorded batch denominators. TCP is one synchronous "
                      "client; server CPU is reported separately from unmeasured client CPU. Reopen is not a power-loss proof."}


class Study:
    def __init__(self, args, harness):
        self.a, self.harness = args, harness
        self.commands = Commands(args.output / "commands", args.budget_seconds)
        self.source = args.output / "source"
        self.target = args.output / "private-target"
        # Cargo creates its own target root and metadata. In particular, do not
        # hand it an artificially pre-created empty directory before clean.
        for name in ("builds", "sources", "runs", "durability", "storage"):
            (args.output / name).mkdir()
        self.builds = {}
        self.report = {"started": now(), "status": "running", "phase": args.phase,
                       "host_start": host(), "builds": {}, "stages": [], "promotions": {},
                       "inconclusive_cells": []}
        self.env = os.environ.copy()
        for key in tuple(self.env):
            if key.startswith("CARGO_PROFILE_") or key.startswith("CARGO_TARGET_") or key in (
                    "RUSTFLAGS", "CARGO_ENCODED_RUSTFLAGS", "RUSTC_WRAPPER", "RUSTC_WORKSPACE_WRAPPER",
                    "CARGO_BUILD_TARGET", "CARGO_BUILD_RUSTFLAGS"):
                self.env.pop(key)
        self.env.update(RUSTUP_TOOLCHAIN="1.100.0", CARGO=args.cargo, RUSTC=args.rustc,
                        CARGO_TARGET_DIR=str(self.target), CARGO_INCREMENTAL="0", CARGO_BUILD_JOBS="2",
                        CARGO_PROFILE_RELEASE_OPT_LEVEL="3", CARGO_PROFILE_RELEASE_LTO="off",
                        CARGO_PROFILE_RELEASE_DEBUG="0", CARGO_PROFILE_RELEASE_CODEGEN_UNITS="128",
                        PYTHONDONTWRITEBYTECODE="1")
        self.report["environment"] = {key: value for key, value in self.env.items()
                                      if key.startswith("CARGO_PROFILE_") or key in ("RUSTUP_TOOLCHAIN", "CARGO", "RUSTC",
                                          "CARGO_HOME", "CARGO_TARGET_DIR", "CARGO_INCREMENTAL", "CARGO_BUILD_JOBS")}
        self.checkpoint()

    def checkpoint(self):
        save(self.a.output / "result.json", self.report)

    def git(self, label, *argv):
        return self.commands.text(label, ["git", *argv], self.source)

    def prepare(self):
        rustc = self.commands.text("rustc-version", [self.a.rustc, "-Vv"], self.a.repo, env=self.env)
        cargo = self.commands.text("cargo-version", [self.a.cargo, "-V"], self.a.repo, env=self.env)
        require("release: 1.100.0" in rustc.splitlines() and "host: x86_64-unknown-linux-gnu" in rustc.splitlines()
                and cargo.startswith("cargo 1.100.0 "), "Expected Rust/Cargo 1.100.0 on x86_64 Linux")
        self.report["toolchain"] = {"rustc": rustc, "cargo": cargo}
        self.commands.run("private-worktree", ["git", "-C", self.a.repo, "worktree", "add", "--detach",
                                              self.source, BASE], self.a.output)
        require(self.git("baseline-tree", "rev-parse", "HEAD^{tree}") == BASE_TREE, "Baseline tree differs")
        # Fetch only locked crate dependencies before any measured interval.
        self.commands.run("cargo-fetch", [self.a.cargo, "fetch", "--locked"], self.source, 600, self.env)
        cpus = sorted(os.sched_getaffinity(0))
        topology = {}
        for cpu in cpus:
            path = Path(f"/sys/devices/system/cpu/cpu{cpu}/topology/thread_siblings_list")
            topology.setdefault(path.read_text().strip() if path.exists() else str(cpu), cpu)
        require(len(topology) >= 2, "Need two disjoint physical CPU groups; do not silently share sibling threads")
        self.server_cpu, self.client_cpu = list(topology.values())[:2]
        self.report["cpu_allocation"] = {"server": self.server_cpu, "client": self.client_cpu,
                                          "topology": topology, "server_reactors": 1}
        self.checkpoint()

    def select_source(self, name, stage):
        directory = self.a.output / "sources" / stage
        directory.mkdir()
        self.git("reset-" + stage, "reset", "--hard", BASE)
        require(not self.git("clean-" + stage, "status", "--porcelain=v1", "--untracked-files=all"),
                "Private checkout has unexpected files; preserve them and fail")
        diffs, touched = [], []
        for index, (parent, commit, paths) in enumerate(RECIPES[name]):
            require(self.git(f"parent-{stage}-{index}", "show", "-s", "--format=%P", commit).split() == [parent],
                    "Recipe commit parent differs")
            changed = self.git(f"changed-{stage}-{index}", "diff", "--name-only", parent, commit).splitlines()
            require(set(changed) == set(paths) | {SOURCE_MANIFEST}, "Unexpected commit change set in recipe")
            log = self.commands.run(f"diff-{stage}-{index}",
                    ["git", "diff", "--binary", parent, commit, "--", *paths], self.source)
            patch = directory / f"{index:02d}.patch"
            shutil.copyfile(log / "stdout", patch)
            require(patch.stat().st_size > 0, "Candidate diff is empty")
            self.commands.run(f"apply-{stage}-{index}", ["git", "apply", "--index", patch], self.source)
            diffs.append({"parent": parent, "commit": commit, "paths": paths, "patch": receipt(patch)})
            touched.extend(paths)
        # Refresh only touched entries, preserving every inherited manifest row
        # and its historical metadata. No sparse-checkout regeneration occurs.
        manifest_path = self.source / SOURCE_MANIFEST
        manifest = json.loads(manifest_path.read_text())
        for relative in sorted(set(touched)):
            item = receipt(self.source / relative)
            manifest["files"][relative] = {"sha256": item["sha256"], "bytes": item["bytes"]}
        if touched:
            save(manifest_path, manifest)
            self.git("index-manifest-" + stage, "add", "--", SOURCE_MANIFEST)
        patch_log = self.commands.run("whole-diff-" + stage, ["git", "diff", "--binary", "HEAD"], self.source)
        shutil.copyfile(patch_log / "stdout", directory / "whole.patch")
        frozen_manifest = directory / "source-manifest.json"
        shutil.copyfile(manifest_path, frozen_manifest)
        # Preserve the complete Cargo metadata closure, not just root package
        # text or a symlink into the mutable build worktree.
        tracked = self.git("source-files-" + stage, "ls-files").splitlines()
        cargo_metadata = {}
        for relative in tracked:
            candidate = Path(relative)
            if candidate.name in ("Cargo.toml", "Cargo.lock", "rust-toolchain", "rust-toolchain.toml") or (
                    ".cargo" in candidate.parts and candidate.name in ("config", "config.toml")):
                destination = directory / "cargo-metadata" / relative
                destination.parent.mkdir(parents=True, exist_ok=True)
                shutil.copyfile(self.source / relative, destination)
                cargo_metadata[relative] = receipt(destination)
        state = {"baseline_head": BASE, "baseline_tree": BASE_TREE, "name": name, "recipes": diffs,
                 "derived_index_tree": self.git("derived-tree-" + stage, "write-tree"),
                 "whole_diff": receipt(directory / "whole.patch"),
                 "status": self.git("status-" + stage, "status", "--porcelain=v1", "--untracked-files=all"),
                 "source_manifest": receipt(frozen_manifest), "cargo_metadata": cargo_metadata}
        save(directory / "source.json", state)
        return state

    def build(self, name, full=False):
        key = name + ("-full" if full else "-native")
        if key in self.builds:
            return self.builds[key]
        source = self.select_source(name, key)
        output = self.a.output / "builds" / key
        command = [sys.executable, self.harness / "build.py", "--repo", self.source,
                   "--output", output, "--target-dir", self.target, "--jobs", "2"]
        if not full:
            command.append("--native-only")
        self.commands.run("build-" + key, command, self.a.output, self.a.build_timeout, self.env)
        path = output / "manifest.json"
        manifest = json.loads(path.read_text())
        require(manifest["complete"] and manifest["profile"] == PROFILE and manifest["driver_source_sha256"] == DRIVER_SHA,
                "Build contract differs")
        require(manifest["source"]["head"] == BASE and manifest["source"]["tree"] == BASE_TREE
                and manifest["source"]["diff_sha256"] == source["whole_diff"]["sha256"]
                and not manifest["source"]["untracked"], "Build source differs from the frozen recipe")
        features = {}
        for target, expected in [("nazo_state", CORE)] + ([("nazo_state_server", SERVER)] if full else []):
            rows = [row for row in manifest["artifacts"] if row["target"]["name"] == target]
            require(rows and {tuple(sorted(row["features"])) for row in rows} == {tuple(expected)},
                    "Actual compiled feature union differs: " + target)
            require(all(row["profile"]["opt_level"] == "3" and not row["profile"]["debug_assertions"]
                        for row in rows), "Cargo artifact is not the declared optimized profile")
            features[target] = expected
        for item in manifest["binaries"].values():
            binary = Path(item["path"])
            with binary.open("rb") as stream:
                require(stream.read(4) == b"\x7fELF", "Build output is not ELF")
            require(sha(binary) == item["sha256"], "ELF changed before freezing")
            binary.chmod(0o555)
        self.report["builds"][key] = {"manifest": receipt(path), "recipe": source, "actual_features": features,
                                      "libraries": "Provenance hashes at link time; target paths are mutable. Drivers/servers are frozen copies."}
        self.builds[key] = path
        self.checkpoint()
        return path

    def cell(self, name, control, candidate, workload, surface="native", mode="memory", aa=False, smoke=False):
        output = self.a.output / "runs" / name
        pairs, seed, orders = pair_contract(self.a.phase)
        command = [sys.executable, self.harness / "run.py", "--role", "control=" + str(control),
                   "--role", "candidate=" + str(candidate), "--output", output,
                   "--storage", self.a.output / "storage", "--server-cpus", self.server_cpu,
                   "--client-cpus", self.client_cpu, "--surfaces", surface, "--modes", mode,
                   "--workloads", workload, "--blocks", 1 if smoke else pairs, "--seed", seed,
                   "--ms", 1 if smoke else 1000 if aa else ab_milliseconds(self.a.phase),
                   "--min-samples", 1 if smoke else 1000,
                   "--max-samples", 1 if smoke else 100000000, "--max-ms", 15000, "--max-wal-mib", 512,
                   "--wal-bound-profile", self.a.wal_bound_profile,
                   "--warmup-batches", 1 if smoke else 4, "--increment", 1024, "--timeout", 90]
        if mode != "memory" and workload.startswith("ts-"):
            command += ["--points", 32]
        if smoke and workload.startswith("ts-"):
            command += ["--points", 17]
        stage = {"name": name, "surface": surface, "mode": mode, "workload": workload,
                 "not_performance": smoke, "aa_gate": aa, "started": now(), "complete": False}
        self.report["stages"].append(stage)
        self.checkpoint()
        self.commands.run(name, command, self.a.output, 240, self.env)
        plan = json.loads((output / "plan.json").read_text())
        expected = [[block, role, [surface, mode, workload]] for block in range(1 if smoke else pairs)
                    for role in orders[block]]
        require(plan["schedule"] == expected, "run.py did not execute the declared balanced schedule")
        rows = [json.loads(line) for line in (output / "runs.jsonl").read_text().splitlines()]
        require(len(rows) == len(expected), "Missing or extra run rows")
        for row, (block, role, case) in zip(rows, expected):
            require((row["block"], row["role"], [row["surface"], row["mode"], row["workload"]]) == (block, role, case)
                    and row["final_state_verified"], "Unexpected/unverified run identity")
        if smoke:
            stage.update(complete=True, passed=True, timing_ignored=True, finished=now())
            self.checkpoint()
            return None
        summary = json.loads((output / "summary.json").read_text())
        require(len(summary) == 1, "Expected exactly one paired case summary")
        summary = summary[0]
        medians = summary["paired_medians"]
        valid = summary["all_sample_and_time_gates_met"] and summary["all_p99_reportable"] and all(
            finite_positive(medians[metric]) for metric in METRICS) and all(
            finite_positive(row[metric]) for row in rows for metric in METRICS)
        stage.update(complete=True, finished=now(), valid=valid, summary=summary)
        if aa:
            stage["failed_metrics"] = failed_aa_metrics(medians)
            stage["passed"] = valid and not stage["failed_metrics"]
            if not stage["passed"]:
                self.report["inconclusive_cells"].append({"stage": name, "reason": "invalid_or_noisy_aa",
                                                          "failed_metrics": stage["failed_metrics"]})
        elif not valid:
            self.report["inconclusive_cells"].append({"stage": name, "reason": "ab_sample_time_or_metric_gate"})
        self.checkpoint()
        return stage

    def durability(self, label, manifest, surfaces):
        self.commands.run("durability-" + label,
            [sys.executable, self.harness / "durability.py", "--manifest", manifest,
             "--output", self.a.output / "durability" / label, "--storage", self.a.output / "storage",
             "--server-cpus", self.server_cpu, "--client-cpus", self.client_cpu,
             "--surfaces", *surfaces, "--modes", "write", "sync", "--budget-seconds", 120],
            self.a.output, 150, self.env)

    def smoke(self, label, manifest, surfaces=("native", "commands", "tcp")):
        for surface in surfaces:
            for workload in ("ts-upsert-irregular", "topk-collision-small", "hll-cached-dense", "kv-set"):
                self.cell(f"smoke-{label}-{surface}-{workload}", manifest, manifest, workload, surface, smoke=True)
        self.durability(label, manifest, surfaces)

    def paired(self, label, control_name, control, candidate, workload, surface="native", mode="memory"):
        aa = self.cell(f"aa-{label}-{surface}-{mode}-{workload}", control, control, workload, surface, mode, aa=True)
        if not aa["passed"]:
            skipped = {"name": f"ab-{label}-{surface}-{mode}-{workload}", "workload": workload,
                       "surface": surface, "mode": mode, "valid": False, "summary": None,
                       "skipped": True, "reason": "A/A inconclusive; no A/B attribution for this cell",
                       "aa_stage": aa["name"], "control_source": control_name}
            self.report["stages"].append(skipped)
            self.checkpoint()
            return skipped
        return self.cell(f"ab-{label}-{surface}-{mode}-{workload}", control, candidate, workload, surface, mode)

    @staticmethod
    def promote(name, rows):
        valid = all(row["valid"] for row in rows)
        safe = valid and all(
            row["summary"]["paired_medians"]["commands_per_second"] >= 0.95 and
            all(row["summary"]["paired_medians"][metric] <= AA_BOUNDS[metric][1]
                for metric in ("cpu_ns_per_command", "p99_us", "rss_kib", "pss_kib")) for row in rows)
        wins = [row["workload"] for row in rows if row["valid"] and row["summary"] is not None
                and row["workload"] in PRIMARY[name] and (
                row["summary"]["paired_medians"]["commands_per_second"] > 1.05 or
                row["summary"]["paired_medians"]["cpu_ns_per_command"] < 0.95 or
                row["summary"]["paired_medians"]["p99_us"] < 0.85)]
        return {"eligible_for_service": safe and bool(wins), "all_native_cells_valid": valid,
                "no_regression_beyond_tolerance": safe, "primary_wins": wins, "accepted": False}

    def execute(self):
        self.prepare()
        if self.a.phase == "smoke":
            baseline = self.build("baseline", full=True)
            self.smoke("baseline", baseline)
            self.report["status"] = "smoke_passed_not_performance"
            return
        if self.a.phase == "native-screen":
            baseline = self.build("baseline")
            self.smoke("baseline-native", baseline, ("native",))
            controls = {"baseline": baseline}
            for name in self.a.candidates:
                control_name = "topk-cache" if name == "topk-zero" else "baseline"
                if control_name not in controls:
                    controls[control_name] = self.build(control_name)
                control = controls[control_name]
                candidate = self.build(name)
                controls[name] = candidate
                self.smoke(name + "-native", candidate, ("native",))
                rows = [self.paired("native-" + name, control_name, control, candidate, workload)
                        for workload in PANELS[name] + ["kv-get", "kv-set"]]
                self.report["promotions"][name] = self.promote(name, rows)
                self.checkpoint()
        elif self.a.phase == RISK_PHASE:
            control, candidate = self.build("baseline", True), self.build("hll", True)
            self.smoke("control-baseline", control)
            self.smoke("hll", candidate)
            rows = [self.paired("risk-hll", "baseline", control, candidate, workload, surface, mode)
                    for surface, mode, workload in RISK_CELLS]
            self.report["risk_followup"] = {"evidence": RISK_EVIDENCE, "accepted": False,
                "comparison_cells": len(rows), "all_cells_valid": all(row["valid"] for row in rows),
                "product_changed_from_first_study": False}
            self.checkpoint()
        else:
            name = FULL_DIAGNOSTICS[self.a.phase]
            control_name = "topk-cache" if name == "topk-zero" else "baseline"
            control = self.build(control_name, True)
            self.smoke("control-" + control_name, control)
            candidate = self.build(name, True)
            self.smoke(name, candidate)
            rows = []
            for surface in ("native", "commands", "tcp"):
                for workload in PANELS[name] + ["kv-get", "kv-set"]:
                    rows.append(self.paired("full-" + name, control_name, control, candidate, workload, surface))
                for mode in ("write", "sync"):
                    for workload in (PERSISTENT[name], "kv-set"):
                        rows.append(self.paired("full-" + name, control_name, control, candidate, workload, surface, mode))
            self.report["fixed_full_diagnostic"] = {"candidate": name, "control": control_name,
                "predeclared_before_native_results": self.a.phase in ("full-topk-zero", "full-hll"), "accepted": False,
                "all_cells_valid": all(row["valid"] for row in rows), "comparison_cells": len(rows),
                "reason": FULL_REASONS[name]}
            self.checkpoint()
        self.report["status"] = ("study_complete_with_inconclusive_cells" if self.report["inconclusive_cells"] else
                                 "study_complete_no_automatic_acceptance")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--repo", type=Path, required=True, help="Read-only object source with all exact commit objects")
    parser.add_argument("--harness-root", type=Path, default=HERE)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--phase", choices=("smoke", "native-screen", *FULL_DIAGNOSTICS, RISK_PHASE), default="smoke")
    parser.add_argument("--candidates", nargs="+", choices=NATIVE_CANDIDATES, default=list(NATIVE_CANDIDATES))
    parser.add_argument("--execute", action="store_true", help="Allow builds/measurements; omitted means plan-only")
    parser.add_argument("--budget-seconds", type=int, default=6600)
    parser.add_argument("--build-timeout", type=int, default=1200)
    parser.add_argument("--wal-bound-profile", choices=("legacy", "source-v1"), default="legacy")
    parser.add_argument("--cargo", default="cargo")
    parser.add_argument("--rustc", default="rustc")
    args = parser.parse_args()
    args.repo, args.harness_root, args.output = args.repo.resolve(), args.harness_root.resolve(), args.output.resolve()
    require(not args.output.is_relative_to(args.repo), "Output must be outside the source repository")
    require(args.repo.is_dir() and args.harness_root.is_dir(), "Missing source or harness")
    require(len(args.candidates) == len(set(args.candidates)), "Duplicate candidate")
    require(0 < args.budget_seconds <= 6600 and args.build_timeout > 0, "Invalid finite budgets")
    if args.phase == RESTORED_PHASE:
        require(args.wal_bound_profile == "source-v1", "Restored HLL panel requires the declared source-v1 WAL bound")
        require(args.budget_seconds == 6600 and args.build_timeout == 1200,
                "Restored HLL panel requires the declared 6600s study and 1200s build budgets")
    args.output.mkdir(parents=True, exist_ok=False)
    study = None
    initial = {"status": "preparing", "started": now(), "executed": args.execute}
    save(args.output / "result.json", initial)
    try:
        save(args.output / "declaration.json", declaration(args))
        harness = freeze_harness(args)
        if not args.execute:
            save(args.output / "result.json", {**initial, "status": "planned_only", "finished": now()})
            print(args.output / "declaration.json")
            return 0
        require(sys.platform == "linux", "Measurement requires Linux process counters")
        study = Study(args, harness)
        study.execute()
        return 0
    except BaseException as error:
        report = study.report if study else initial
        report.update(status="failed_preserved", error={"type": type(error).__name__, "message": str(error),
                       "traceback": traceback.format_exc()})
        save(args.output / "result.json", report)
        print(json.dumps({"error": str(error), "output": str(args.output)}), file=sys.stderr)
        return 1
    finally:
        if study:
            study.report.update(finished=now(), host_finish=host())
            study.checkpoint()


if __name__ == "__main__":
    def interrupted(signum, _frame):
        raise InterruptedError(f"Received signal {signum}; stop only this study's child group")
    signal.signal(signal.SIGTERM, interrupted)
    signal.signal(signal.SIGINT, interrupted)
    raise SystemExit(main())
