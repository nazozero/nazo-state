#!/usr/bin/env python3
"""Serial Session B independent ring-position study; --plan-only starts no subprocess.

Compare 9282 directly with a Head::position candidate based only on 9282.
Keep ordinary, wrapped, endpoint, queue, GET, SET and mixed controls visible.
The seven build/measurement files are byte-identical to the first study.
AA and AB keep their original timing, summaries, pairs and failure retention.
Two source refs share the first study's same absolute owned source path on
a fresh runner. Performance claims never transfer across runner machines.
All declared cells run; A/A limits interpretation without stopping A/B.
Both product refs are immutable; no result from another study is transferred.
"""
import argparse
from datetime import datetime, timezone
import fcntl
import hashlib
import importlib.util
import json
import os
from pathlib import Path
import platform
import shutil
import signal
import subprocess
import sys
import time
import traceback

sys.dont_write_bytecode = True
HERE = Path(__file__).resolve().parent
REFS = {
    "baseline": {"commit": "9282c53e288455277cdcaee80ec9246690f9c3bf", "tree": "314b4dba5aea00605f5f5cb8b1f57aa0572b0999"},
    "position": {"commit": "030bf898872f7a13059aa744416d4c419a1af903", "tree": "9eaae57fa776248a78718111c731334860275876",
                 "sole_parent": "9282c53e288455277cdcaee80ec9246690f9c3bf"},
}
STAGES = [
    {"id": "position", "parent": "baseline", "candidate": "position",
     "native_panels": [{"suite": "list", "workloads": ["range", "range-skip-left", "range-skip-right",
                                                        "lindex-front", "lindex-back", "lindex-middle"], "duration_ms": 800},
                       {"suite": "control", "duration_ms": 800}],
     "tcp_panels": [{"suite": "list", "mode": "memory", "duration_ms": 800, "pipeline": 16, "max_wal_mib": 128},
                    {"suite": "lindex", "mode": "memory", "workloads": ["lindex_front", "lindex_back", "lindex_middle"],
                     "duration_ms": 800, "pipeline": 16, "max_wal_mib": 128},
                    {"suite": "list", "mode": "write", "workloads": ["list_range"],
                     "duration_ms": 800, "pipeline": 16, "max_wal_mib": 128},
                    {"suite": "lindex", "mode": "write", "workloads": ["lindex_front", "lindex_back"],
                     "duration_ms": 800, "pipeline": 16, "max_wal_mib": 128},
                    {"suite": "list", "mode": "sync", "workloads": ["list_range"],
                     "duration_ms": 800, "pipeline": 16, "max_wal_mib": 128},
                    {"suite": "lindex", "mode": "sync", "workloads": ["lindex_front", "lindex_back"],
                     "duration_ms": 800, "pipeline": 16, "max_wal_mib": 128}],
     "allocation_workloads": ["range", "range-skip-left", "lindex-front", "lindex-back", "lindex-middle", "lindex-skip-right"],
     "purpose": "independent 9282 to Head::position-only comparison; no skip_many chain or transfer of another study's outcomes"},
]
HARNESS = ("ci_study.py", "build.py", "run_native.py", "native_probe.rs", "run_tcp.py", "tcp_probe.py", "wire_probe.rs", "wire_measure.py")
PROFILE = {"opt_level": 3, "lto": "off", "debug": 0, "codegen_units": 128, "jobs": 2, "rust": "1.100.0"}
AA_BOUNDS = {"throughput": [0.95, 1.05], "cpu": [0.95, 1.05], "p99": [0.85, 1.15]}


def require(condition, message):
    if not condition:
        raise RuntimeError(message)


def clock():
    return {"utc": datetime.now(timezone.utc).isoformat(), "realtime_ns": time.time_ns(),
            "monotonic_ns": time.monotonic_ns(), "source": "remote GitHub Actions runner CLOCK_REALTIME" if os.environ.get("GITHUB_ACTIONS") == "true" else "execution host CLOCK_REALTIME",
            "external_clock_tool_used": False}


def sha(path):
    with Path(path).open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def save(path, value):
    Path(path).write_text(json.dumps(value, indent=2, sort_keys=True, allow_nan=False) + "\n")


def marker(kind, value):
    print(f"SESSION_B_{kind}_BEGIN\n{json.dumps(value, indent=2, sort_keys=True, allow_nan=False)}\nSESSION_B_{kind}_END", flush=True)


def receipt(path):
    return {"path": str(path), "sha256": sha(path), "bytes": Path(path).stat().st_size}


def load(name, directory):
    spec = importlib.util.spec_from_file_location("session_b_ci_" + name, directory / (name + ".py"))
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def host():
    def read(path):
        return Path(path).read_text().strip() if Path(path).is_file() else None
    cpus = sorted(os.sched_getaffinity(0))
    return {"clock": clock(), "uname": platform.uname()._asdict(), "python": sys.version,
            "available_cpus": cpus, "native_cpu": cpus[0], "server_cpu": cpus[0], "client_cpu": cpus[-1],
            "cpuinfo": read("/proc/cpuinfo"), "meminfo": read("/proc/meminfo"), "loadavg": read("/proc/loadavg"),
            "boot_id": read("/proc/sys/kernel/random/boot_id"), "clock_ticks": os.sysconf("SC_CLK_TCK"),
            "clocksource": read("/sys/devices/system/clocksource/clocksource0/current_clocksource"),
            "cgroup_cpu_max": read("/sys/fs/cgroup/cpu.max"), "cgroup_cpuset": read("/sys/fs/cgroup/cpuset.cpus.effective"),
            "governors": {str(cpu): read(f"/sys/devices/system/cpu/cpu{cpu}/cpufreq/scaling_governor") for cpu in (cpus[0], cpus[-1])}}


def blueprint(native, tcp):
    def selected(cases, selectors):
        if selectors is None:
            return cases
        names = {case["workload"] for case in cases}
        require(set(selectors) <= names, "batch-study selectors must exist in the unchanged catalog")
        result = [case for case in cases if case["workload"] in selectors]
        require(bool(result), "batch-study panel cannot silently select zero cases")
        return result

    panels, allocations = [], []
    for stage in STAGES:
        for entry in stage["native_panels"]:
            cases = selected(native.cases_for(entry["suite"]), entry.get("workloads"))
            for case in cases:
                case["batch"] = 1
            panels.append({**entry, "id": stage["id"] + "-native-" + entry["suite"],
                           "stage": stage["id"], "kind": "native", "cases": cases})
        for entry in stage["tcp_panels"]:
            cases = selected(tcp.cases_for(entry["suite"], entry["mode"]), entry.get("workloads"))
            panels.append({**entry, "id": stage["id"] + "-tcp-" + entry["mode"] + "-" + entry["suite"],
                           "stage": stage["id"], "kind": "tcp", "cases": cases})
        cases = selected(native.cases_for("allocation"), stage["allocation_workloads"])
        for case in cases:
            case["batch"] = 1
        allocations.append({"stage": stage["id"], "workloads": stage["allocation_workloads"], "cases": cases,
                            "rounds": 1, "duration_ms": 200, "batch": 1})
    require(len({panel["id"] for panel in panels}) == len(panels), "all panel IDs must be unique")
    performance_seconds = sum(len(panel["cases"]) * 20 * panel["duration_ms"] / 1000 for panel in panels)
    allocation_seconds = sum(len(item["cases"]) * 2 * item["duration_ms"] / 1000 for item in allocations)
    requested_seconds = performance_seconds + allocation_seconds
    return {"schema": "pr158-session-b-ci-study-v1", "refs": REFS, "stages": STAGES, "profile": PROFILE,
            "core_features_exact": tcp.CORE_FEATURES, "server_features_exact": tcp.SERVICE_FEATURES,
            "panels": panels, "allocation_diagnostics": allocations,
            "aa_rounds": 4, "ab_rounds": 6, "duration_parameters": "each panel's duration_ms is authoritative",
            "native_batch_cycles": 1, "tcp_pipeline_cycles": 16, "aa_bounds": AA_BOUNDS,
            "performance_cells": sum(len(panel["cases"]) * 20 for panel in panels),
            "allocation_cells": sum(len(item["cases"]) * 2 for item in allocations),
            "requested_performance_seconds": performance_seconds, "requested_allocation_seconds": allocation_seconds,
            "minimum_timed_seconds": requested_seconds, "requested_timed_seconds": requested_seconds,
            "timing_note": "the interval sum is the requested schedule, not a realized lower bound when existing TCP caps shorten cells; every limited cell remains in the evidence",
            "prior_evidence": [{"run_id": 48764764701, "head": "842b5bf006f5b744da26f079663ae3074ea21950",
                                "artifact_zip_sha256": "0cde5a7b117900dc3f583f10f2dcc16dd8b16a77cbb9bd3d65d62dbefdd792ea",
                                "supersedes_or_deletes_old_cells": False},
                               {"run_id": 48772362987, "head": "20c84cc2d37a79ba98bc3c1a597b71eb709da833",
                                "artifact_zip_sha256": "b86ea7aab34f3fc952e9a7719ff6caebebe5884535adfff4ee2c45374c2a934d",
                                "supersedes_or_deletes_old_cells": False}],
            "correctness": [{"role": stage["candidate"], "mode": mode, "protocols": [2, 3]} for stage in STAGES for mode in ("memory", "write", "sync")],
            "interpretation": "completed AA: out-of-bounds ratios or limited tail samples mean inconclusive, AB still runs; execution/integrity failures stop with raw evidence; no AA subtraction, cell deletion or automatic adoption",
            "clock": "--actual-time legacy fields receive fresh remote runner UTC; source is recorded separately, not an external clock-tool claim"}


class Commands:
    def __init__(self, output, budget):
        self.root, self.deadline, self.index, self.env = output / "commands", time.monotonic() + budget, 0, None
        self.root.mkdir()

    @staticmethod
    def stop(child):
        for sig in (signal.SIGTERM, signal.SIGKILL):
            try:
                os.killpg(child.pid, sig)
            except ProcessLookupError:
                pass
            try:
                child.wait(timeout=3)
            except subprocess.TimeoutExpired:
                pass

    def run(self, label, argv, cwd, timeout=120, check=True):
        timeout = min(timeout, self.deadline - time.monotonic())
        require(timeout > 0, "study budget exhausted; no resume, retries or silent plan truncation")
        directory = self.root / f"{self.index:03d}-{label}"
        self.index += 1
        directory.mkdir()
        record = {"argv": list(map(str, argv)), "cwd": str(cwd), "started": clock(), "timeout_seconds": timeout, "complete": False}
        save(directory / "command.json", record)
        child, started = None, time.monotonic()
        try:
            with (directory / "stdout").open("wb") as out, (directory / "stderr").open("wb") as err:
                child = subprocess.Popen(record["argv"], cwd=cwd, env=self.env, stdout=out, stderr=err, start_new_session=True)
                while child.poll() is None:
                    remaining = timeout - (time.monotonic() - started)
                    if remaining <= 0:
                        raise TimeoutError(label)
                    try:
                        child.wait(timeout=min(20, remaining))
                    except subprocess.TimeoutExpired:
                        print(json.dumps({"stage": label, "clock": clock(), "seconds": time.monotonic() - started}), flush=True)
                record["returncode"] = child.returncode
                require(not check or child.returncode == 0, f"command failed: {label}; logs: {directory}")
                record["complete"] = True
        except BaseException as error:
            record["error"] = repr(error)
            if child is not None:
                self.stop(child)
            raise
        finally:
            record.update(finished=clock(), seconds=time.monotonic() - started, returncode=child.returncode if child else None)
            record["logs"] = {name: receipt(directory / name) for name in ("stdout", "stderr") if (directory / name).is_file()}
            save(directory / "result.json", record)
        return directory

    def text(self, label, argv, cwd, **kwargs):
        return (self.run(label, argv, cwd, **kwargs) / "stdout").read_text().strip()


class Study:
    def __init__(self, args, report):
        self.args, self.out, self.report = args, args.output, report
        self.harness, self.source, self.target, self.lock = (self.out / name for name in ("harness", "worktrees/source", "private-target", "heavy.lock"))
        self.harness.mkdir()
        self.hashes = {name: sha(HERE / name) for name in HARNESS}
        for name in HARNESS:
            shutil.copy2(HERE / name, self.harness / name)
            (self.harness / name).chmod(0o444)
        save(self.out / "harness-manifest.json", self.hashes)
        self.native, self.tcp = load("run_native", self.harness), load("run_tcp", self.harness)
        self.plan, self.commands, self.frozen = blueprint(self.native, self.tcp), Commands(self.out, args.budget_seconds), {}
        save(self.out / "declaration.json", self.plan)
        self.report.update(host_start=host(), harness_sha256=self.hashes, declaration=self.plan, builds={}, panels=[], correctness=[], allocations=[])
        require(len(self.report["host_start"]["available_cpus"]) >= 2, "at least two available CPUs required")
        self.server_cpu, self.client_cpu = self.report["host_start"]["server_cpu"], self.report["host_start"]["client_cpu"]

    def checkpoint(self):
        save(self.out / "result.json", self.report)

    def fence(self, artifacts=False):
        require(all(sha(HERE / name) == digest == sha(self.harness / name) for name, digest in self.hashes.items()), "frozen harness drift")
        if artifacts:
            require(all(sha(path) == digest for path, digest in self.frozen.items()), "frozen artifact drift")

    def prepare(self):
        require(all(len(ref[key]) == 40 and all(ch in "0123456789abcdef" for ch in ref[key])
                    for ref in REFS.values() for key in ("commit", "tree")),
                "all follow-up refs must be frozen full SHAs before any build or process starts")
        env = os.environ.copy()
        for key in list(env):
            if key.startswith(("CARGO_PROFILE_", "CARGO_TARGET_")) or key in ("RUSTFLAGS", "CARGO_ENCODED_RUSTFLAGS", "RUSTC_WRAPPER", "RUSTC_WORKSPACE_WRAPPER", "CARGO_BUILD_TARGET", "CARGO_BUILD_RUSTFLAGS"):
                env.pop(key)
        tools = {name: Path(shutil.which(getattr(self.args, name)) or "").resolve() for name in ("cargo", "rustc")}
        require(all(path.is_file() and path.name != "rustup" for path in tools.values()), "supply actual cargo/rustc paths from rustup which --toolchain 1.100.0")
        overrides = {"CARGO": str(tools["cargo"]), "RUSTC": str(tools["rustc"]), "RUSTUP_TOOLCHAIN": "1.100.0", "CARGO_TARGET_DIR": str(self.target), "CARGO_BUILD_JOBS": "2", "CARGO_INCREMENTAL": "0", "CARGO_NET_OFFLINE": "false", "PYTHONDONTWRITEBYTECODE": "1"}
        self.commands.env = {**env, **overrides}
        versions = {name: self.commands.text(name + "-version", [path, "-Vv" if name == "rustc" else "-V"], self.args.repo) for name, path in tools.items()}
        require("release: 1.100.0" in versions["rustc"].splitlines() and versions["cargo"].startswith("cargo 1.100.0 "), "exact Rust/Cargo 1.100.0 required")
        require("host: x86_64-unknown-linux-gnu" in versions["rustc"].splitlines(), "this protocol requires x86-64 Linux")
        self.report.update(toolchain={name: {**receipt(path), "version": versions[name]} for name, path in tools.items()}, environment_overrides=overrides)
        locks = {}
        for role, ref in REFS.items():
            probe = self.commands.run("find-" + role, ["git", "cat-file", "-e", ref["commit"] + "^{commit}"], self.args.repo, check=False)
            if json.loads((probe / "result.json").read_text())["returncode"]:
                self.commands.run("fetch-" + role, ["git", "fetch", "--no-tags", "--no-write-fetch-head", self.args.remote, ref["commit"]], self.args.repo)
            require(self.commands.text("tree-" + role, ["git", "rev-parse", ref["commit"] + "^{tree}"], self.args.repo) == ref["tree"], "exact tree mismatch: " + role)
            parents = self.commands.text("parents-" + role, ["git", "show", "-s", "--format=%P", ref["commit"]], self.args.repo).split()
            require("sole_parent" not in ref or parents == [ref["sole_parent"]], "declared tests-only ancestry differs")
            lock = self.commands.run("lockfile-" + role, ["git", "show", ref["commit"] + ":Cargo.lock"], self.args.repo)
            locks[role] = sha(lock / "stdout")
        require(len(set(locks.values())) == 1, "one fetch is valid only for identical locked dependencies")
        self.report["lockfile_sha256"] = locks
        self.checkpoint()

    def snapshot(self, role, phase):
        identity = self.commands.text(role + "-" + phase + "-identity", ["git", "rev-parse", "HEAD", "HEAD^{tree}"], self.source).splitlines()
        require(identity == [REFS[role]["commit"], REFS[role]["tree"]], "owned source identity changed")
        require(not self.commands.text(role + "-" + phase + "-status", ["git", "status", "--porcelain=v1", "--untracked-files=all"], self.source), "owned source must remain completely clean")
        listing = self.commands.run(role + "-" + phase + "-files", ["git", "ls-files", "-z"], self.source)
        files = {}
        for raw in (listing / "stdout").read_bytes().split(b"\0"):
            if raw:
                path = self.source / os.fsdecode(raw)
                require(path.is_file() and not path.is_symlink(), "incomplete/sparse source or unsupported symlink: " + str(path))
                files[os.fsdecode(raw)] = sha(path)
        save(self.out / (role + "-source-" + phase + ".json"), {"identity": identity, "files": files, "clock": clock()})
        return files

    def build(self, role):
        self.fence(artifacts=True)
        if not self.source.exists():
            self.source.parent.mkdir()
            self.commands.run("source-create", ["git", "worktree", "add", "--detach", self.source, REFS[role]["commit"]], self.args.repo)
        else:
            require(not self.commands.text("source-before-switch", ["git", "status", "--porcelain=v1", "--untracked-files=all"], self.source), "refuse dirty checkout; no force/reset permitted")
            self.commands.run("source-switch-" + role, ["git", "checkout", "--detach", REFS[role]["commit"]], self.source)
        before = self.snapshot(role, "before")
        if not self.report["builds"]:
            self.commands.run("cargo-fetch-locked-once", [self.commands.env["CARGO"], "fetch", "--locked"], self.source, 240)
        directory = self.out / "builds" / role
        self.commands.run("build-" + role, [sys.executable, self.harness / "build.py", "--repo", self.source, "--out", directory, "--target", self.target, "--lock", self.lock, "--actual-time", clock()["utc"], "--freeze-deps", "--driver", self.harness / "native_probe.rs", "--wire-driver", self.harness / "wire_probe.rs"], self.source, self.args.build_timeout)
        require(before == self.snapshot(role, "after"), "source changed during build")
        manifest = directory / "manifest.json"
        data = json.loads(manifest.read_text())
        require(data["head"] == REFS[role]["commit"] and data["head_tree"] == REFS[role]["tree"] and data["source_diff_sha256"] == hashlib.sha256(b"").hexdigest(), "build source receipt differs")
        require(all(before.get(name) == digest for name, digest in data["source_sha256"].items()), "build source hashes disagree")
        native, (service, _) = self.native.load_manifest(manifest), self.tcp.load_service(manifest)
        require(native["driver_source_sha256"] == self.hashes["native_probe.rs"], "Native compiler input differs from frozen harness")
        wire, _ = self.tcp.load_wire(Path(data["wire_driver"]["path"]), manifest, data["rustc"], self.hashes["wire_probe.rs"])
        artifacts = {name: data[name] for name in ("server", "core_rlib", "service_rlib", "wire_driver")}
        artifacts.update(data["drivers"])
        for name, item in artifacts.items():
            path = Path(item["path"])
            require(path.is_relative_to(directory) and sha(path) == item["sha256"], "artifact was not copied into its owned freeze")
            if name not in ("core_rlib", "service_rlib"):
                with path.open("rb") as binary:
                    require(binary.read(4) == b"\x7fELF", "expected ELF: " + name)
            self.frozen[path] = item["sha256"]
        for name, digest in data["frozen_dependencies"].items():
            require(sha(directory / "deps" / name) == digest, "frozen dependency differs")
            self.frozen[directory / "deps" / name] = digest
        self.frozen[manifest] = sha(manifest)
        self.report["builds"][role] = {"manifest": receipt(manifest), "native": native, "service": service, "wire": wire, "artifacts": artifacts, "source_before": receipt(self.out / (role + "-source-before.json")), "source_after": receipt(self.out / (role + "-source-after.json"))}
        self.fence(artifacts=True)
        self.checkpoint()

    def correctness(self, role):
        for mode in ("memory", "write", "sync"):
            self.fence()
            result = self.out / "correctness" / f"{role}-{mode}.jsonl"
            service = self.report["builds"][role]["service"]
            with self.lock.open("a") as lock:
                fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
                self.commands.run("correctness-" + role + "-" + mode, [sys.executable, self.harness / "tcp_probe.py", "--server", service["server"], "--out", result, "--mode", mode, "--correctness", "--server-cpus", self.server_cpu, "--client-cpus", self.client_cpu, "--connection-limit", 64, "--storage", self.out / "correctness" / "stores" / (role + "-" + mode)], self.out, 180)
            rows = [json.loads(line) for line in result.read_text().splitlines() if line.strip()]
            require(len(rows) == 1, "correctness must produce exactly one observation")
            expected = {"status": "passed", "kind": "correctness", "mode": mode, "server_sha256": service["server_sha256"], "protocols": [2, 3], "final_state_verified": True, "reopen_verified": mode != "memory"}
            require(all(rows[0].get(key) == value for key, value in expected.items()), "candidate correctness did not pass its actual contract")
            require(mode == "memory" or rows[0].get("reopen_kind") == "SIGKILL after ACK then native reopen", "missing ACK/reopen evidence")
            item = {"role": role, "mode": mode, "result": receipt(result), "observation": rows[0]}
            self.report["correctness"].append(item)
            marker("CORRECTNESS", item)
            self.checkpoint()

    def panel(self, stage, panel, phase):
        self.fence()
        parent, candidate = stage["parent"], stage["parent"] if phase == "aa" else stage["candidate"]
        paths = [self.report["builds"][role]["manifest"]["path"] for role in (parent, candidate)]
        label = panel["id"] + "-" + phase
        base = self.out / "runs" / label
        common = ["--parent", paths[0], "--candidate", paths[1], "--suite", panel["suite"], "--rounds", 4 if phase == "aa" else 6, "--actual-time", clock()["utc"], "--lock", self.lock, "--seed", 158]
        if panel.get("workloads"):
            common += ["--workloads", *panel["workloads"]]
        if panel["kind"] == "native":
            summary = base.with_suffix(".summary.json")
            argv = [sys.executable, self.harness / "run_native.py", *common, "--out", base.with_suffix(".jsonl"), "--summary", summary, "--duration-ms", panel["duration_ms"], "--batch", 1, "--cpu", self.server_cpu, "--timeout", 60]
            if phase == "allocation":
                argv += ["--workloads", *stage["allocation_workloads"]]
        else:
            wire_role = STAGES[0]["parent"]
            wire = self.report["builds"][wire_role]
            summary = base / "summary.json"
            argv = [sys.executable, self.harness / "run_tcp.py", *common, "--out", base, "--wire-driver", wire["wire"]["binary"], "--wire-manifest", wire["manifest"]["path"], "--mode", panel["mode"], "--duration", panel["duration_ms"] / 1000, "--pipeline", panel["pipeline"], "--server-cpu", self.server_cpu, "--client-cpu", self.client_cpu, "--max-wal-mib", panel["max_wal_mib"], "--max-batches", 100000, "--warmup-batches", 2, "--connection-limit", 64, "--timeout", 300]
        try:
            self.commands.run(label, argv, self.out, self.args.panel_timeout)
        except BaseException as error:
            marker("PANEL_SUMMARY", {"id": label, "status": "incomplete", "expected_cases": panel["cases"], "error": repr(error), "raw_evidence_root": str(base), "no_cells_removed": True})
            raise
        data = json.loads(summary.read_text())
        require([case["case"] for case in data["cases"]] == [case["id"] for case in panel["cases"]], "runner case catalog drift")
        expected_cells = len(panel["cases"]) * (2 if phase == "allocation" else 8 if phase == "aa" else 12)
        require(data["completed_cells"] == expected_cells and (phase != "aa" or data["same_elf_aa"] is True), "incomplete/incorrect paired panel")
        qualification = None
        if phase == "aa":
            metrics = ["commands_per_second", "cpu_ns_per_command", "batch_p99_upper_ns"] if panel["kind"] == "native" else ["commands_per_second", "server_cpu_ns_per_command", "batch_p99_upper_us"]
            checks = []
            for case in data["cases"]:
                limited = bool(case.get("limited_p99_cells")) or any(
                    flags for pair in case["metrics"][metrics[2]]["pairs"] for flags in pair.get("tail_limitations", {}).values())
                for name, metric in zip(("throughput", "cpu", "p99"), metrics):
                    stats = case["metrics"][metric]
                    bounded = stats["median_ratio"] is not None and AA_BOUNDS[name][0] <= stats["median_ratio"] <= AA_BOUNDS[name][1]
                    checks.append({"case": case["case"], "metric": metric, "bounds": AA_BOUNDS[name], "median_ratio": stats["median_ratio"], "valid_ratios": stats["valid_ratios"], "within_bounds": bounded, "p99_limited": name == "p99" and limited, "qualified": bounded and stats["valid_ratios"] == 4 and not (name == "p99" and limited)})
            qualification = {"status": "within_declared_bounds" if all(item["qualified"] for item in checks) else "inconclusive", "checks": checks, "ab_continues": True, "bias_adjustment": None, "adoption_decision": None}
        record = {"id": label, "phase": phase, "parent": parent, "candidate": candidate, "summary": receipt(summary), "aa_qualification": qualification}
        if phase == "ab":
            prior = next(item for item in self.report["panels"] if item["id"] == panel["id"] + "-aa")
            record.update(aa_reference=prior["id"], aa_status=prior["aa_qualification"]["status"], adoption_decision=None)
        self.report["allocations" if phase == "allocation" else "panels"].append(record)
        marker("PANEL_SUMMARY", {**record, "data": data})
        self.fence()
        self.checkpoint()

    def execute(self):
        self.prepare()
        self.build(STAGES[0]["parent"])
        for stage in STAGES:
            require(stage["parent"] in self.report["builds"], "stage parent must already be frozen")
            self.build(stage["candidate"])
            self.correctness(stage["candidate"])
            for panel in self.plan["panels"]:
                if panel["stage"] == stage["id"]:
                    self.panel(stage, panel, "aa")
                    self.panel(stage, panel, "ab")
            for allocation in self.plan["allocation_diagnostics"]:
                if allocation["stage"] == stage["id"]:
                    self.panel(stage, {"id": stage["id"] + "-native", "kind": "native", "suite": "allocation",
                                       "duration_ms": allocation["duration_ms"], "cases": allocation["cases"]}, "allocation")
        self.fence(artifacts=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--repo", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--cargo", default="cargo")
    parser.add_argument("--rustc", default="rustc")
    parser.add_argument("--remote", default="origin")
    parser.add_argument("--budget-seconds", type=int, default=3120)
    parser.add_argument("--build-timeout", type=int, default=660)
    parser.add_argument("--panel-timeout", type=int, default=480)
    parser.add_argument("--plan-only", action="store_true")
    args = parser.parse_args()
    if args.plan_only:
        marker("PLAN", blueprint(load("run_native", HERE), load("run_tcp", HERE)))
        return 0
    args.repo, args.output = args.repo.resolve(strict=True), args.output.resolve()
    require(0 < args.budget_seconds <= 3120 and min(args.build_timeout, args.panel_timeout) > 0, "invalid study budget")
    require(not args.output.exists() and not args.output.is_relative_to(args.repo), "output must be new and outside the source checkout")
    args.output.mkdir(parents=True)
    report = {"status": "running", "started": clock(), "performance_acceptance": None, "clock_field_note": "legacy clock_tool_observation fields contain the explicitly declared runner UTC source"}
    report["github"] = {key: os.environ.get(key) for key in ("GITHUB_REPOSITORY", "GITHUB_SHA", "GITHUB_REF", "GITHUB_RUN_ID", "GITHUB_RUN_ATTEMPT", "GITHUB_JOB")}
    def interrupted(signum, _frame):
        raise KeyboardInterrupt(f"signal {signum}")
    signal.signal(signal.SIGTERM, interrupted)
    code = 1
    try:
        study = Study(args, report)
        study.checkpoint()
        study.execute()
        report["status"], code = "completed", 0
    except BaseException as error:
        report.update(status="failed", error=repr(error), traceback=traceback.format_exc())
    finally:
        report.update(finished=clock(), host_end=host())
        save(args.output / "result.json", report)
        marker("FINAL_REPORT", report)
    return code


if __name__ == "__main__":
    raise SystemExit(main())
