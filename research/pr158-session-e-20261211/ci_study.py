#!/usr/bin/env python3
"""Serial, frozen-build PR #158 study for one Linux GitHub Actions runner.

Only --plan-only avoids builds/runs. All four immutable candidate refs are
predeclared below. Existing output directories are never reused or removed.
"""
import argparse
from datetime import datetime, timezone
import hashlib
import importlib.util
import json
import math
import os
from pathlib import Path
import platform
import re
import shutil
import signal
import statistics
import subprocess
import sys
import time
import traceback

sys.dont_write_bytecode = True
HERE = Path(__file__).resolve().parent
REFS = {
    "baseline": {"commit": "3207c15d75d926846fde6d3e368d4de81a4dca3d",
                 "tree": "c91a238e945668baa3a291efc6ee47609bcacc4b"},
    "knn": {"commit": "1395340ae7d4c9235f27a489a42c68c9feec4766",
            "tree": "1560c8fd012ad41a0f1f6000dc2d154400af66f4"},
    "json": {"commit": "7f65b24ea6a9fffc1456b3972470570995577a36",
             "tree": "3d40300bdb2129abf56a0670b90286d96bae8337"},
    "vector": {"commit": "6b5c298a979587d078bf95f0b7fe62221c20964a",
               "tree": "d7f7aa1b69dfe7a71b79f37dee6cc304b6b89f2a"},
    "refresh": {"commit": "82be0d914b1e0bc52fde85115092fc92d6e21d09",
                "tree": "0bd12c3b3b4b3a0130db355157331f60c312740c"},
}
CORE_FEATURES = sorted(("fixed-clock", "json", "key-watch", "persistence",
                        "probabilistic", "search", "timeseries", "vector"))
SERVER_FEATURES = sorted(("default", "probabilistic", "sentinel", "timeseries", "vector"))
PROFILE = {"opt_level": 3, "lto": "off", "debug": 0, "codegen_units": 128, "jobs": 2}
AA_BOUNDS = {"ops_per_second": [0.95, 1.05], "cpu_ns_per_op": [0.95, 1.05],
             "p99_ns": [0.85, 1.15]}
METRICS = (*AA_BOUNDS, "rss_kib", "pss_kib")
HARNESS_FILES = ("ci_study.py", "README-ci.md", "run.py", "build_drivers.py", "plans.py",
                 "refresh_plan.py", "native_driver.rs", "json_driver.rs", "service_driver.rs",
                 "cluster_oracle.py")
CLUSTER_HELPERS = ("wire.py", "topology.py", "persistence.py", "matrix.py", "replication_offsets.py",
                   "streams.py", "client_replies.py", "search_cluster_query.py", "compatibility_scope.json")


def require(condition, message):
    if not condition:
        raise RuntimeError(message)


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


def cargo_records(path):
    """Keep verbose build-script stdout separate from Cargo JSON messages."""
    records, script_output = [], []
    for number, line in enumerate(Path(path).read_text().splitlines(), 1):
        if not line.strip():
            continue
        try:
            record = json.loads(line)
        except json.JSONDecodeError:
            # -vv emits tagged build.rs stdout even with --message-format=json.
            # The complete original stream remains in commands/*/stdout and
            # cargo.jsonl. Reject unrecognized or damaged JSON, rather than
            # silently dropping every line that cannot be decoded.
            require(re.fullmatch(r"\[[A-Za-z0-9_-]+ [^\]\r\n]+\] .*", line) is not None,
                    f"Unrecognized Cargo stdout at line {number}: {line!r}")
            script_output.append({"line": number, "text": line})
            continue
        require(isinstance(record, dict) and isinstance(record.get("reason"), str),
                f"Invalid Cargo JSON message at line {number}")
        records.append(record)
    return records, script_output


def elf_receipt(path):
    with Path(path).open("rb") as stream:
        require(stream.read(4) == b"\x7fELF", f"Expected an ELF executable: {path}")
    return receipt(path)


def progress(stage, **fields):
    print(json.dumps({"at": now(), "stage": stage, **fields}), flush=True)


def host():
    def read(path):
        try:
            return Path(path).read_text().strip()
        except OSError:
            return None
    cpuinfo = read("/proc/cpuinfo") or ""
    model = next((line.partition(":")[2].strip() for line in cpuinfo.splitlines()
                  if line.startswith("model name")), None)
    return {"at": now(), "hostname": platform.node(), "uname": platform.uname()._asdict(),
            "python": sys.version, "cpu_model": model, "logical_cpus": os.cpu_count(),
            "affinity": sorted(os.sched_getaffinity(0)), "nice": os.getpriority(os.PRIO_PROCESS, 0),
            "clock_ticks": os.sysconf("SC_CLK_TCK"), "boot_id": read("/proc/sys/kernel/random/boot_id"),
            "meminfo": read("/proc/meminfo"), "loadavg": read("/proc/loadavg"),
            "cgroup_cpu_max": read("/sys/fs/cgroup/cpu.max"),
            "cgroup_cpuset": read("/sys/fs/cgroup/cpuset.cpus.effective"),
            "clocksource": read("/sys/devices/system/clocksource/clocksource0/current_clocksource"),
            "cpu0_governor": read("/sys/devices/system/cpu/cpu0/cpufreq/scaling_governor")}


class Commands:
    """All children get their own process group, timeout and durable logs."""
    def __init__(self, root, budget):
        self.root = root
        self.root.mkdir()
        self.deadline = time.monotonic() + budget
        self.index = 0

    def remaining(self):
        remaining = self.deadline - time.monotonic()
        require(remaining > 0, "Study wall budget exhausted; preserve this output and do not resume it")
        return remaining

    @staticmethod
    def stop_group(process):
        # start_new_session=True makes this exactly the group owned by this
        # command, including any cargo/rustc or run.py driver/server children.
        try:
            os.killpg(process.pid, signal.SIGTERM)
        except ProcessLookupError:
            return
        try:
            process.wait(timeout=3)
        except subprocess.TimeoutExpired:
            pass
        try:
            os.killpg(process.pid, signal.SIGKILL)
        except ProcessLookupError:
            pass
        process.wait(timeout=3)

    def run(self, label, argv, cwd, timeout, env=None, recorded_env=None, allow_failure=False):
        timeout = min(timeout, self.remaining())
        directory = self.root / f"{self.index:03d}-{label}"
        self.index += 1
        directory.mkdir()
        argv = [str(value) for value in argv]
        record = {"label": label, "argv": argv, "cwd": str(cwd), "timeout_seconds": timeout,
                  "environment_overrides": recorded_env or {}, "started": now(), "complete": False}
        save(directory / "command.json", record)
        progress("command-start", label=label, timeout_seconds=round(timeout, 1))
        process = None
        started = time.monotonic()
        try:
            with (directory / "stdout").open("wb") as out, (directory / "stderr").open("wb") as err:
                process = subprocess.Popen(argv, cwd=cwd, env=env, stdout=out, stderr=err,
                                           start_new_session=True)
                record["pid"] = process.pid
                heartbeat = started + 20
                while process.poll() is None:
                    elapsed = time.monotonic() - started
                    if elapsed >= timeout:
                        raise TimeoutError(f"Command exceeded {timeout:.1f}s: {label}")
                    if time.monotonic() >= heartbeat:
                        progress("command-running", label=label, elapsed_seconds=round(elapsed, 1))
                        heartbeat = time.monotonic() + 20
                    time.sleep(max(0, min(0.2, timeout - elapsed)))
                record["returncode"] = process.returncode
                if process.returncode:
                    self.stop_group(process)
                    if not allow_failure:
                        raise RuntimeError(f"Command failed ({process.returncode}): {label}; see {directory}")
                record["complete"] = True
        except BaseException as error:
            record["error"] = {"type": type(error).__name__, "message": str(error)}
            if process is not None:
                self.stop_group(process)
                record["returncode"] = process.returncode
            raise
        finally:
            record["finished"] = now()
            record["elapsed_seconds"] = time.monotonic() - started
            record["stdout"] = receipt(directory / "stdout")
            record["stderr"] = receipt(directory / "stderr")
            save(directory / "result.json", record)
            progress("command-finish", label=label, complete=record["complete"],
                     returncode=record.get("returncode"))
        return directory, record

    def text(self, label, argv, cwd, timeout=30, **kwargs):
        directory, record = self.run(label, argv, cwd, timeout, **kwargs)
        return (directory / "stdout").read_text().strip(), record


def blueprint():
    """Predeclare representative cases; do not construct a Cartesian matrix."""
    catalog, specifications = {}, {}

    def native(label, args, purpose="representative"):
        catalog[label] = {"label": label, "kind": "native", "args": args, "purpose": purpose}

    def json_case(label, mode, rows, purpose="representative"):
        catalog[label] = {"label": label, "kind": "json", "args": [mode, rows], "purpose": purpose}

    def service(label, surface, plan_key, generator, arguments, purpose="representative"):
        specifications.setdefault(plan_key, {"generator": generator, "arguments": arguments})
        require(specifications[plan_key] == {"generator": generator, "arguments": arguments},
                "A plan key must identify one exact generator input")
        catalog[label] = {"label": label, "kind": "service", "surface": surface,
                          "plan_key": plan_key, "purpose": purpose}

    native("knn-hash-low-native", ["knn", 4096, 16, 10, "hash"])
    native("knn-hash-high-native", ["knn", 2048, 128, 10, "hash"])
    native("knn-json-native", ["knn", 2048, 16, 10, "json"])
    native("knn-near-n-native", ["knn", 1024, 16, 1023, "hash"], "near-NK negative control")
    for surface in ("embedded", "tcp"):
        service(f"knn-hash-low-{surface}", surface, "knn-hash-low", "knn", [4096, 16, 10, "hash"])
    service("knn-json-tcp", "tcp", "knn-json", "knn", [2048, 16, 10, "json"])
    for mode in ("select", "read", "write"):
        json_case(f"json-{mode}-native", mode, 128,
                  "write negative control" if mode == "write" else "representative")
    for surface in ("embedded", "tcp"):
        service(f"json-read-{surface}", surface, "json-read", "json_read", [128])
    service("json-write-tcp", "tcp", "json-write", "json_write", [128], "write negative control")
    native("vector-dense-low-native", ["vector", 1024, 16, 10, "dense"])
    native("vector-dense-high-native", ["vector", 1024, 256, 10, "dense"])
    native("vector-sparse-native", ["vector", 1024, 16, 10, "sparse"])
    for surface in ("embedded", "tcp"):
        service(f"vector-truth-{surface}", surface, "vector-truth", "vector", [1024, 16, 10])
        service(f"refresh-{surface}", surface, "refresh", "refresh", [])
    native("plain-kv-native", ["kv", 4096, 32, 0, "hash"], "plain storage control")
    for surface in ("embedded", "tcp"):
        service(f"plain-kv-{surface}", surface, "plain-kv", "kv", [], "plain storage control")
    controls = ["plain-kv-native", "plain-kv-embedded", "plain-kv-tcp"]
    panels = {
        "knn": ["knn-hash-low-native", "knn-hash-high-native", "knn-json-native",
                "knn-near-n-native", "knn-hash-low-embedded", "knn-hash-low-tcp", "knn-json-tcp", *controls],
        "json": ["json-select-native", "json-read-native", "json-write-native",
                 "json-read-embedded", "json-read-tcp", "json-write-tcp", *controls],
        "vector": ["vector-dense-low-native", "vector-dense-high-native", "vector-sparse-native",
                   "vector-truth-embedded", "vector-truth-tcp", *controls],
        "refresh": ["refresh-embedded", "refresh-tcp", "knn-hash-low-tcp", *controls],
    }
    early_aa = ["knn-hash-low-native", "json-read-native", "vector-dense-low-native",
                "json-read-embedded", "plain-kv-native", "plain-kv-tcp"]
    preflight = []
    for source in ("hash", "json"):
        label = f"preflight-knn-{source}"
        native(label, ["knn", 17, 16, 31, source], "one-millisecond functional preflight")
        preflight.append(label)
    for source in ("dense", "sparse"):
        label = f"preflight-vector-{source}"
        native(label, ["vector", 17, 16, 5, source], "includes eleven untimed branch checks")
        preflight.append(label)
    native("preflight-plain-kv-native", ["kv", 17, 32, 0, "hash"], "changed bytes followed by exact GET verification")
    preflight.append("preflight-plain-kv-native")
    for mode in ("select", "read", "write"):
        label = f"preflight-json-{mode}"
        json_case(label, mode, 8, "one-millisecond functional preflight")
        preflight.append(label)
    for label, surface, generator, arguments in (
        ("preflight-json-embedded", "embedded", "json_read", [8]),
        ("preflight-knn-hash-tcp", "tcp", "knn", [17, 16, 5, "hash"]),
        ("preflight-knn-json-tcp", "tcp", "knn", [7, 4, 3, "json"]),
        ("preflight-vector-tcp", "tcp", "vector", [17, 16, 5]),
        ("preflight-kv-tcp", "tcp", "kv", []),
    ):
        service(label, surface, label, generator, arguments, "one-millisecond functional preflight")
        preflight.append(label)
    require(all(6 <= len(labels) <= 12 for labels in panels.values()), "Representative panel grew beyond its budget")
    return catalog, specifications, panels, early_aa, preflight


def freeze_harness(output, extra_files=()):
    destination = output / "harness"
    destination.mkdir()
    files = {}
    for name in dict.fromkeys((*HARNESS_FILES, *extra_files)):
        require(Path(name).name == name, "Additional harness sources must be local filenames")
        source, target = HERE / name, destination / name
        shutil.copy2(source, target)
        require(sha(source) == sha(target), f"Harness copy changed: {name}")
        target.chmod(0o444)
        files[name] = receipt(target)
    require("--lock-path" in (destination / "run.py").read_text(), "run.py lacks --lock-path")
    require("--drivers" in (destination / "build_drivers.py").read_text(), "build_drivers.py lacks explicit driver selection")
    save(output / "harness-manifest.json", files)
    # This existing oracle derives its helper root from __file__. Run the
    # original unchanged study checkout, not the review copy above. Include
    # the transitive imports and import-time JSON data in the integrity fence.
    cluster_sources = [HERE / "cluster_oracle.py", *[
        HERE.parents[1] / "tools" / "redis_compat" / name for name in CLUSTER_HELPERS]]
    save(output / "cluster-source-manifest.json", [receipt(path) for path in cluster_sources])
    return destination


def prepare_plans(output, harness, catalog, specifications):
    def module(name):
        spec = importlib.util.spec_from_file_location(name, harness / f"{name}.py")
        value = importlib.util.module_from_spec(spec)
        sys.modules[name] = value
        spec.loader.exec_module(value)
        return value
    planners = module("plans")
    refresh = module("refresh_plan")
    directory = output / "plans"
    directory.mkdir()
    receipts = {}
    for key, specification in specifications.items():
        generator = specification["generator"]
        plan = refresh.build_plan() if generator == "refresh" else getattr(planners, generator)(*specification["arguments"])
        require(len(plan["queries"]) == 8 and plan["oracle"], f"Unexpected plan contract: {key}")
        for field in ("seed", "queries", "post"):
            for request, expected in plan[field]:
                require(bytes.fromhex(request).startswith(b"*") and bytes.fromhex(expected),
                        f"Invalid exact RESP pair: {key}")
        path = directory / f"{key}.json"
        save(path, plan)
        path.chmod(0o444)
        receipts[key] = {**receipt(path), "generator": specification}
        progress("plan-prepared", plan=key)
    for case in catalog.values():
        if "plan_key" in case:
            case["plan"] = receipts[case["plan_key"]]["path"]
    save(output / "plans-manifest.json", receipts)


def expected_schedule(config, repetitions):
    roles = list(config["roles"])
    return [{"repetition": repetition, "case": case, "role": role}
            for repetition in range(repetitions)
            for offset, case in enumerate(config["cases"])
            for role in (roles if (repetition + offset) % 2 == 0 else roles[::-1])]


def completed_rows(directory, config, repetitions):
    identity = json.loads((directory / "identity.json").read_text())
    schedule = expected_schedule(config, repetitions)
    require(identity["config"] == config and identity["repetitions"] == repetitions,
            "run.py identity differs from the exact panel configuration")
    require(identity["schedule"] == schedule, "run.py schedule differs from the predeclared alternating schedule")
    rows = [json.loads(line) for line in (directory / "runs.jsonl").read_text().splitlines()]
    require(len(rows) == len(schedule), "Missing or extra paired runs")
    for ordinal, (row, expected) in enumerate(zip(rows, schedule)):
        require(row["ordinal"] == ordinal and all(row[key] == value for key, value in expected.items()),
                "Observed run differs from the predeclared schedule")
        require(row.get("verified") is True and row.get("returncode") == 0 and "error" not in row,
                "A failed or unverified run cannot enter the statistics")
    return rows


def paired_summary(rows, labels, roles, repetitions, aa=False):
    """Use median of paired second/first ratios; never subtract A/A drift."""
    result = {"ratio": f"{roles[1]}/{roles[0]}", "statistic": "median of paired ratios",
              "aa_bias_adjustment": None, "gate_only": aa, "performance_acceptance": None,
              "passed_means": "A/A validity gate" if aa else "complete verified paired data, not an improvement verdict",
              "cases": [], "passed": True}
    for label in labels:
        pairs = []
        for repetition in range(repetitions):
            pair = [row for row in rows if row["case"]["label"] == label and row["repetition"] == repetition]
            require(len(pair) == 2 and {row["role"] for row in pair} == set(roles), "Incomplete role pair")
            by_role = {row["role"]: row for row in pair}
            require(by_role[roles[0]]["cpu_scope"] == by_role[roles[1]]["cpu_scope"],
                    "CPU ratios cannot mix server and client/embedded process scopes")
            ratios = {}
            for metric in METRICS:
                values = [by_role[role][metric] for role in roles]
                require(all(isinstance(value, (int, float)) and math.isfinite(value) and value > 0 for value in values),
                        f"Invalid/zero {metric}: {label}, repetition {repetition}; do not impute or drop it")
                ratios[metric] = values[1] / values[0]
            pairs.append({"repetition": repetition, "order": [row["role"] for row in pair], "ratios": ratios,
                          "cpu_resolution": {role: {key: by_role[role][key] for key in
                           ("cpu_delta_ticks", "cpu_tick_ns", "cpu_two_sample_resolution_ns_per_op", "cpu_scope")}
                           for role in roles},
                          "separate_tcp_client_costs": {role: {key: by_role[role].get(key) for key in
                           ("client_cpu_ns_per_op", "client_rss_kib", "client_pss_kib")} for role in roles}})
        medians = {metric: statistics.median(pair["ratios"][metric] for pair in pairs) for metric in METRICS}
        gates = {metric: {"median_ratio": medians[metric], "inclusive_bounds": bounds,
                          "passed": bounds[0] <= medians[metric] <= bounds[1]}
                 for metric, bounds in AA_BOUNDS.items()} if aa else {}
        case_passed = all(gate["passed"] for gate in gates.values())
        result["cases"].append({"label": label, "pairs": pairs, "median_ratios": medians,
                                "gates": gates, "passed": case_passed})
        result["passed"] &= case_passed
    return result


class Study:
    def __init__(self, args, output, harness, catalog, panels, early_aa, preflight, *,
                 refs=None, driver_names=("native", "json", "service"), summary_fn=paired_summary):
        self.args, self.output, self.harness = args, output, harness
        self.catalog, self.panels, self.early_aa, self.preflight = catalog, panels, early_aa, preflight
        self.refs = json.loads(json.dumps(REFS if refs is None else refs))
        self.driver_names = tuple(driver_names)
        require(self.driver_names and len(set(self.driver_names)) == len(self.driver_names)
                and set(self.driver_names) <= {"native", "json", "service", "tcp_pipeline", "field"},
                "Invalid or duplicate frozen driver names")
        self.summary_fn = summary_fn
        self.commands = Commands(output / "commands", args.budget_seconds - (time.monotonic() - args.started_monotonic))
        self.target = output / "private-target"
        self.target.mkdir()
        save(self.target / "owner.json", {"owner": "ci_study.py", "output": str(output), "created": now(),
             "scope": "mutable scratch target; never an immutable artifact identity"})
        for name in ("worktrees", "builds", "dependency-cas", "configs", "runs", "correctness"):
            (output / name).mkdir()
        self.report = {"started": now(), "status": "running", "builds": {}, "stages": [], "independent_failures": [],
                       "declaration": receipt(output / "declaration.json"), "host_start": host()}
        self.cargo = self.rustc = None
        self.frozen_hashes = {}
        self.source_role = None

    def checkpoint(self):
        save(self.output / "result.json", self.report)

    def toolchain(self):
        def resolve(supplied, name):
            if supplied:
                executable = shutil.which(supplied) if os.sep not in supplied else supplied
                require(executable, f"Executable not found: {supplied}")
            else:
                executable, _ = self.commands.text(f"locate-{name}",
                    ["rustup", "which", "--toolchain", "1.100.0", name], self.args.repo)
            resolved = Path(executable).resolve()
            if resolved.name == "rustup":
                # Identify the compiler itself, rather than hashing only a
                # supplied rustup shim and calling that the compiler identity.
                executable, _ = self.commands.text(f"resolve-{name}-shim",
                    [resolved, "which", "--toolchain", "1.100.0", name], self.args.repo)
                resolved = Path(executable).resolve()
            return str(resolved)
        self.cargo, self.rustc = resolve(self.args.cargo, "cargo"), resolve(self.args.rustc, "rustc")
        version_env = {**os.environ, "RUSTUP_TOOLCHAIN": "1.100.0"}
        rustc, _ = self.commands.text("rustc-version", [self.rustc, "-Vv"], self.args.repo,
                                     env=version_env, recorded_env={"RUSTUP_TOOLCHAIN": "1.100.0"})
        cargo, _ = self.commands.text("cargo-version", [self.cargo, "-V"], self.args.repo,
                                     env=version_env, recorded_env={"RUSTUP_TOOLCHAIN": "1.100.0"})
        require("release: 1.100.0" in rustc.splitlines(), "This study requires exactly rustc 1.100.0")
        require(cargo.startswith("cargo 1.100.0 "), "This study requires exactly Cargo 1.100.0")
        require("host: x86_64-unknown-linux-gnu" in rustc.splitlines(), "The frozen protocol currently targets x86_64 Linux")
        self.report["toolchain"] = {"rustc": rustc, "cargo": cargo,
                                    "rustc_executable": receipt(self.rustc), "cargo_executable": receipt(self.cargo)}
        self.env = os.environ.copy()
        cleared = []
        for key in list(self.env):
            if (key.startswith("CARGO_PROFILE_") or key in ("RUSTFLAGS", "CARGO_ENCODED_RUSTFLAGS",
                "RUSTC_WRAPPER", "RUSTC_WORKSPACE_WRAPPER", "CARGO_BUILD_TARGET", "CARGO_BUILD_RUSTFLAGS")
                or key.startswith("CARGO_TARGET_") and key != "CARGO_TARGET_DIR"):
                cleared.append(key)
                self.env.pop(key)
        self.overrides = {"RUSTC": self.rustc, "RUSTUP_TOOLCHAIN": "1.100.0", "CARGO_ENCODED_RUSTFLAGS": "",
                          "CARGO_TARGET_DIR": str(self.target), "CARGO_BUILD_JOBS": "2",
                          "CARGO_INCREMENTAL": "0", "CARGO_PROFILE_RELEASE_OPT_LEVEL": "3",
                          "CARGO_PROFILE_RELEASE_LTO": "off", "CARGO_PROFILE_RELEASE_DEBUG": "0",
                          "CARGO_PROFILE_RELEASE_CODEGEN_UNITS": "128"}
        self.env.update(self.overrides)
        self.report["build_environment"] = {"overrides": self.overrides, "cleared_variable_names": sorted(cleared)}
        self.checkpoint()

    def worktree(self, name):
        ref = self.refs[name]
        _, record = self.commands.run(f"find-{name}", ["git", "cat-file", "-e", ref["commit"] + "^{commit}"],
                                      self.args.repo, 30, allow_failure=True)
        if record["returncode"]:
            self.commands.run(f"fetch-{name}", ["git", "fetch", "--no-tags", "--no-write-fetch-head",
                              self.args.remote, ref["commit"]], self.args.repo, 120)
        # Cargo path package identity must stay fixed across versions. Moving
        # each version to a different source directory would change metadata/
        # symbol layout and unnecessarily rebuild unrelated workspace crates.
        directory = self.output / "worktrees" / "source"
        if self.source_role is None:
            require(name == "baseline", "The fixed source worktree must start at the frozen baseline")
            self.commands.run(f"worktree-{name}", ["git", "worktree", "add", "--detach", directory, ref["commit"]],
                              self.args.repo, 120)
        else:
            previous = self.report["builds"].get(self.source_role)
            require(previous and sha(previous["path"]) == previous["sha256"],
                    "The preceding version has no intact complete frozen-build receipt")
            frozen = json.loads(Path(previous["path"]).read_text())
            require(frozen["complete"] and frozen["sources_unchanged"], "The preceding build was not completely frozen")
            for path in frozen["roles"].values():
                require(sha(path) == self.frozen_hashes[path], "A preceding frozen executable changed before source checkout")
            clean, _ = self.commands.text(f"before-checkout-{name}",
                ["git", "status", "--porcelain=v1", "--untracked-files=all"], directory)
            require(not clean, "The owned fixed source worktree is dirty; refusing checkout without force/reset")
            self.commands.run(f"checkout-{name}", ["git", "checkout", "--detach", ref["commit"]], directory, 120)
        head, _ = self.commands.text(f"head-{name}", ["git", "rev-parse", "HEAD"], directory)
        tree, _ = self.commands.text(f"tree-{name}", ["git", "rev-parse", "HEAD^{tree}"], directory)
        require(head == ref["commit"] and tree == ref["tree"], f"Unexpected source identity: {name}")
        parents, _ = self.commands.text(f"parents-{name}", ["git", "show", "-s", "--format=%P", "HEAD"], directory)
        if name != "baseline":
            expected_parent = ref.get("expected_parent", self.refs["baseline"]["commit"])
            require(parents.split() == [expected_parent],
                    f"Candidate parent differs from its declared exact parent: {name}")
        self.source_role = name
        return directory

    def source(self, name, directory, phase):
        status, _ = self.commands.text(f"status-{name}-{phase}",
            ["git", "status", "--porcelain=v1", "--untracked-files=all"], directory)
        require(not status, f"Source worktree is dirty: {name}/{phase}")
        output, _ = self.commands.run(f"source-list-{name}-{phase}", ["git", "ls-files", "-z"], directory, 30)
        files = {}
        for relative in (output / "stdout").read_bytes().split(b"\0"):
            if not relative:
                continue
            self.commands.remaining()
            name_in_tree = os.fsdecode(relative)
            path = directory / name_in_tree
            require(path.is_file() and not path.is_symlink(), f"Unexpected source entry: {name_in_tree}")
            files[name_in_tree] = {"sha256": sha(path), "bytes": path.stat().st_size}
        return {"head": self.refs[name]["commit"], "tree": self.refs[name]["tree"], "dirty_status": status,
                "tracked_files": files, "captured_at": now()}

    def freeze_dependency(self, source, destination):
        source = Path(source)
        digest = sha(source)
        blob = self.output / "dependency-cas" / digest / source.name
        blob.parent.mkdir(exist_ok=True)
        if not blob.exists():
            # The CAS is copied from the mutable target. Only subsequent links
            # between our own immutable copies are hard links.
            with source.open("rb") as incoming, blob.open("xb") as outgoing:
                shutil.copyfileobj(incoming, outgoing, 4 * 1024 * 1024)
            require(sha(blob) == digest == sha(source), "Dependency changed while it was frozen")
            blob.chmod(0o444)
        require(sha(blob) == digest, "Frozen dependency CAS was modified")
        if destination.exists():
            require(sha(destination) == digest, f"Conflicting dependency basenames: {source.name}")
        else:
            os.link(blob, destination)
        require((source.stat().st_dev, source.stat().st_ino) != (destination.stat().st_dev, destination.stat().st_ino),
                "A frozen dependency must not share the mutable target inode")
        return {"origin_mutable_path": str(source), "frozen": receipt(destination), "cas_path": str(blob)}

    def build(self, name):
        progress("build-version", version=name, commit=self.refs[name]["commit"])
        directory = self.output / "builds" / name
        directory.mkdir()
        worktree = self.worktree(name)
        before = self.source(name, worktree, "before")
        save(directory / "source-before.json", before)
        manifest = {"name": name, "ref": self.refs[name], "complete": False, "profile": PROFILE,
                    "worktree": str(worktree), "source_before": receipt(directory / "source-before.json"),
                    "host_before": host()}
        save(directory / "manifest.json", manifest)
        command = [self.cargo, "build", "--locked", "--release", "--jobs", "2", "-vv",
                   "--message-format=json-render-diagnostics", "-p", "nazo-state-server", "--bin", "nazo-state-server"]
        log, _ = self.commands.run(f"cargo-{name}", command, worktree, self.args.build_timeout,
                                   env=self.env, recorded_env=self.overrides)
        shutil.copyfile(log / "stdout", directory / "cargo.jsonl")
        shutil.copyfile(log / "stderr", directory / "cargo.stderr")
        records, script_output = cargo_records(directory / "cargo.jsonl")
        save(directory / "cargo-build-script-output.json", {
            "original_stream": receipt(directory / "cargo.jsonl"),
            "cargo_message_count": len(records), "tagged_build_script_lines": script_output,
        })
        require(any(row.get("reason") == "build-finished" and row.get("success") is True for row in records),
                "Cargo JSON lacks a successful build-finished record")
        artifacts = [row for row in records if row.get("reason") == "compiler-artifact"]

        def exact(name_of_target, executable=False):
            matches = [row for row in artifacts if row["target"]["name"] == name_of_target
                       and (bool(row.get("executable")) if executable else any(path.endswith(".rlib") for path in row["filenames"]))]
            require(len(matches) == 1, f"Expected one exact target artifact: {name_of_target}")
            row = matches[0]
            require(row["profile"]["opt_level"] == "3" and row["profile"]["debuginfo"] == 0
                    and row["profile"]["debug_assertions"] is False and row["profile"]["test"] is False,
                    f"Unexpected artifact profile: {name_of_target}")
            return row

        core, service, executable = exact("nazo_state"), exact("nazo_state_server"), exact("nazo-state-server", True)
        require(sorted(core["features"]) == CORE_FEATURES, "Core feature union differs from the declared eight features")
        require(sorted(service["features"]) == sorted(executable["features"]) == SERVER_FEATURES,
                "Server default features differ from the declared union")
        # Freeze the executable immediately; no subsequent Cargo invocation may
        # occur until this server, dependency closure and linked drivers exist.
        shutil.copy2(executable["executable"], directory / "server")
        require(sha(executable["executable"]) == sha(directory / "server"), "Server copy changed")
        (directory / "server").chmod(0o555)
        dependencies = directory / "deps"
        dependencies.mkdir()
        frozen = {}
        for path in sorted({path for row in artifacts for path in row["filenames"]
                            if Path(path).suffix in (".rlib", ".rmeta", ".so", ".dylib", ".a", ".dll")}):
            self.commands.remaining()
            frozen[path] = self.freeze_dependency(path, dependencies / Path(path).name)
        manifest.update(server=elf_receipt(directory / "server"), artifacts=artifacts,
                        cargo_json=receipt(directory / "cargo.jsonl"), dependencies=frozen,
                        core_features=core["features"], server_features=service["features"])
        save(directory / "manifest.json", manifest)
        self.commands.run(f"link-drivers-{name}", [sys.executable, self.harness / "build_drivers.py",
            "--artifacts", directory / "cargo.jsonl", "--rustc", self.rustc,
            "--output", directory / "drivers", "--lto", "off", "--cgu", "128", "--debug", "0",
            "--dependency-directory", dependencies, "--drivers", *self.driver_names],
            worktree, self.args.link_timeout, env=self.env, recorded_env=self.overrides)
        driver_manifest = json.loads((directory / "drivers" / "manifest.json").read_text())
        require(driver_manifest["profile"] == {key: PROFILE[key] for key in ("opt_level", "lto", "codegen_units", "debug")}
                and driver_manifest["metadata_only"] is False, "Driver profile or executable mode differs")
        require(driver_manifest["selected_drivers"] == list(self.driver_names), "Unexpected driver set")
        for item in driver_manifest["libraries"].values():
            require(Path(item["path"]).parent == dependencies and sha(item["path"]) == item["sha256"],
                    "A driver was not linked to the exact frozen dependency copy")
        role = {"server": str(directory / "server")}
        for driver, item in driver_manifest["drivers"].items():
            require(item["source_sha256"] == sha(self.harness / f"{driver}_driver.rs")
                    and item["artifact_sha256"] == sha(item["path"]) and item["executable"], "Driver identity mismatch")
            Path(item["path"]).chmod(0o555)
            elf_receipt(item["path"])
            role[driver] = item["path"]
        after = self.source(name, worktree, "after")
        save(directory / "source-after.json", after)
        require(before["tracked_files"] == after["tracked_files"], "Source content changed during the build")
        manifest.update(complete=True, source_after=receipt(directory / "source-after.json"), sources_unchanged=True,
                        driver_manifest=receipt(directory / "drivers" / "manifest.json"), host_after=host(),
                        roles=role, finished=now())
        save(directory / "manifest.json", manifest)
        self.report["builds"][name] = receipt(directory / "manifest.json")
        self.frozen_hashes.update({path: sha(path) for path in role.values()})
        self.checkpoint()
        return role

    def panel(self, name, labels, roles, repetitions, milliseconds, gate=False, functional=False):
        config = {"roles": roles, "cases": [self.catalog[label] for label in labels]}
        config_path = self.output / "configs" / f"{name}.json"
        save(config_path, config)
        output = self.output / "runs" / name
        stage = {"name": name, "config": receipt(config_path), "started": now(), "complete": False,
                 "functional_only": functional, "aa_gate": gate, "repetitions": repetitions,
                 "milliseconds": milliseconds, "output": str(output)}
        self.report["stages"].append(stage)
        self.checkpoint()
        for role in roles.values():
            for path in role.values():
                require(sha(path) == self.frozen_hashes[path], "A frozen executable changed before a panel")
        minimum = len(labels) * 2 * repetitions * milliseconds / 1000
        require(self.args.run_timeout > minimum + 30, "Panel timeout leaves insufficient setup and verification time")
        self.commands.run(f"run-{name}", [sys.executable, self.harness / "run.py", "--config", config_path,
            "--output", output, "--repetitions", repetitions, "--milliseconds", milliseconds,
            "--lock-path", self.output / "heavy.lock"], self.output, self.args.run_timeout)
        rows = completed_rows(output, config, repetitions)
        identity = json.loads((output / "identity.json").read_text())
        for artifacts in identity["binaries"].values():
            for item in artifacts.values():
                require(item["sha256"] == self.frozen_hashes[item["path"]],
                        "run.py binary identity differs from the frozen build")
        stage.update(complete=True, identity=receipt(output / "identity.json"), runs=receipt(output / "runs.jsonl"), finished=now())
        if not functional:
            summary = self.summary_fn(rows, labels, list(roles), repetitions, aa=gate)
            save(output / "paired-summary.json", summary)
            stage["paired_summary"] = receipt(output / "paired-summary.json")
            stage["passed"] = summary["passed"]
            self.checkpoint()
            require(not gate or summary["passed"], f"A/A validity gate failed: {name}; no subsequent AB or candidate builds are allowed")
        else:
            stage["passed"] = True
        self.checkpoint()
        progress("panel-complete", panel=name, verified_runs=len(rows), gate=gate)

    def cluster(self, name, baseline, candidate, alias=False):
        """Finite correctness only; failures block KNN AB but not other panels."""
        directory = self.output / "correctness" / name
        stage = {"name": name, "started": now(), "finite_correctness_only": True,
                 "output": str(directory), "complete": False, "passed": False}
        self.report["stages"].append(stage)
        self.checkpoint()
        sources = json.loads((self.output / "cluster-source-manifest.json").read_text())
        stage["source_receipts"] = receipt(self.output / "cluster-source-manifest.json")
        command = [sys.executable, HERE / "cluster_oracle.py", "--parent", baseline["server"],
                   "--candidate", candidate["server"], "--output", directory,
                   "--parent-label", self.refs["baseline"]["commit"], "--candidate-label",
                   self.refs["baseline" if alias else "knn"]["commit"]]
        if alias:
            command += ["--protocols", "2", "--sources", "hash", "json", "--algorithms", "FLAT",
                        "--parent-repetitions", "1", "--candidate-repetitions", "1"]
        else:
            # Spell out the default scope to freeze it against later CLI-default changes.
            command += ["--protocols", "2", "3", "--sources", "hash", "json", "--algorithms", "FLAT", "HNSW",
                        "--parent-repetitions", "2", "--candidate-repetitions", "1"]
        command += ["--mode", "memory"]
        try:
            for item in sources:
                require(sha(item["path"]) == item["sha256"], "Cluster oracle/helper source changed before execution")
            for path in (baseline["server"], candidate["server"]):
                require(sha(path) == self.frozen_hashes[path], "Frozen cluster executable changed")
            _, result = self.commands.run(name, command, self.output,
                min(90, self.args.cluster_timeout) if alias else self.args.cluster_timeout, allow_failure=True)
            stage["returncode"] = result["returncode"]
            manifest = directory / "manifest.json"
            if manifest.exists():
                report = json.loads(manifest.read_text())
                stage["manifest"] = receipt(manifest)
                stage["oracle_summary"] = report.get("summary")
                stage["complete"] = "finished_at" in report
                stage["passed"] = result["returncode"] == 0 and report.get("summary", {}).get("passed") is True
                if stage["passed"]:
                    for role, executable in (("parent", baseline["server"]), ("candidate", candidate["server"])):
                        require(report["binaries"][role]["sha256"] == self.frozen_hashes[executable],
                                "Cluster oracle used an unexpected ELF")
                    if alias:
                        require(report["same_input_elf"] is True, "The cluster self-check aliases must use one exact ELF")
        except Exception as error:
            if isinstance(error, InterruptedError) or self.commands.deadline <= time.monotonic():
                raise
            stage["passed"] = False
            stage["error"] = {"type": type(error).__name__, "message": str(error), "traceback": traceback.format_exc()}
        finally:
            unchanged = all(Path(item["path"]).is_file() and sha(item["path"]) == item["sha256"] for item in sources)
            stage["source_unchanged_after"] = unchanged
            if not unchanged:
                stage["passed"] = False
                stage["source_integrity_failure"] = "Cluster oracle/helper content changed during execution"
        stage["finished"] = now()
        if not stage["passed"]:
            stage["interpretation"] = "Cross-node correctness not proved; inspect fixture, typed replies and ANN stability before attribution"
            self.report["independent_failures"].append(name)
        self.checkpoint()
        progress("finite-correctness-complete", stage_name=name, passed=stage["passed"])
        return stage["passed"]

    def execute(self):
        self.toolchain()
        baseline = self.build("baseline")
        aliases = {"baseline_a": baseline, "baseline_b": baseline}
        self.panel("baseline-preflight", self.preflight, aliases, 1, 1, functional=True)
        self.panel("baseline-early-aa", self.early_aa, aliases, self.args.aa_pairs, 1000, gate=True)
        alias_proved = self.cluster("cluster-parent-alias", baseline, baseline, alias=True)
        for name, labels in self.panels.items():
            candidate = self.build(name)
            self.panel(f"{name}-preflight", self.preflight,
                       {"same_binary_a": candidate, "same_binary_b": candidate}, 1, 1, functional=True)
            if name == "knn":
                proved = alias_proved and self.cluster("cluster-knn", baseline, candidate)
                if not proved:
                    self.report["stages"].append({"name": "knn-aa-and-ab", "skipped": True,
                        "reason": "Cross-node fixture/candidate correctness remains unproved", "at": now()})
                    self.checkpoint()
                    continue
            self.panel(f"{name}-aa", labels, aliases, self.args.aa_pairs, 1000, gate=True)
            self.panel(f"{name}-ab", labels, {"baseline": baseline, "candidate": candidate},
                       self.args.ab_pairs, 1500)
        self.report["status"] = "completed" if not self.report["independent_failures"] else "incomplete_correctness"
        return not self.report["independent_failures"]


def declaration(args, catalog, specifications, panels, early_aa, preflight):
    measured_seconds = (2 * args.aa_pairs * (len(early_aa) + sum(map(len, panels.values())))
                        + 3 * args.ab_pairs * sum(map(len, panels.values())))
    return {"schema": "pr158-session-e-ci-study-v1", "declared_at": now(), "refs": REFS,
            "candidate_order": list(panels), "profile": PROFILE, "rust_version": "1.100.0",
            "core_features_exact": CORE_FEATURES, "server_features_exact": SERVER_FEATURES,
            "cases": catalog, "plan_generators": specifications, "panels": panels,
            "early_aa": early_aa, "preflight": preflight,
            "aa": {"pairs": args.aa_pairs, "milliseconds": 1000, "bounds": AA_BOUNDS,
                   "statistic": "per-case median of paired baseline_b/baseline_a ratios",
                   "failure_policy": "any case/metric failure stops the entire study; no AB after that failure",
                   "purpose": "validity gate only; never a bias correction or a performance result"},
            "ab": {"pairs": args.ab_pairs, "milliseconds": 1500, "ratio": "candidate/baseline",
                   "statistic": "per-case median of paired ratios; all pairs retained, no trimming or A/A subtraction"},
            "schedule": "roles reverse when (repetition + case_offset) is odd; AB/BA orders are balanced",
            "execution": "all builds, links, preflights and panels are serial; no automatic retries",
            "source_worktree": "one owned fixed absolute output/worktrees/source path; clean detached checkout only after prior complete artifact freeze",
            "tcp": "one synchronous request/reply stream, pipeline depth 1; run.py server arguments are retained in its source",
            "refresh_unit": "one verified command; mixed HSET/FT.SEARCH cycle; pair throughput is commands/s divided by two, P99 is not pair P99",
            "minimum_timed_intervals_seconds": measured_seconds,
            "budgets_seconds": {"study": args.budget_seconds, "one_build": args.build_timeout,
                                "one_link": args.link_timeout, "one_panel": args.run_timeout,
                                "cluster_alias": min(90, args.cluster_timeout), "cluster_candidate": args.cluster_timeout},
            "cross_node": {"parent_alias": "RESP2, FLAT, Hash/JSON, parent1/candidate1, identical baseline ELF",
                           "knn_candidate": "RESP2/3, FLAT/HNSW, Hash/JSON, parent2/candidate1",
                           "storage": "memory", "nodes_at_once": 3, "dimension": 2, "documents_per_source": 9,
                           "failure": "record not-proved, skip KNN AA/AB, continue unrelated panels; final exit remains nonzero",
                           "ann": "field validity and observed equivalence, not an exact recall claim"},
            "limits": "GitHub VM co-tenancy is not ruled out. Small paired samples are not universal performance guarantees.",
            "future": "tcp_pipeline driver is not selected; no wider pipeline inference from P1"}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", type=Path, required=True, help="New artifact root outside the source checkout")
    parser.add_argument("--repo", type=Path, required=True, help="Existing Git checkout containing/fetching the exact refs")
    parser.add_argument("--cargo", help="Cargo executable; default: rustup which --toolchain 1.100.0 cargo")
    parser.add_argument("--rustc", help="Rustc executable; default: rustup which --toolchain 1.100.0 rustc")
    parser.add_argument("--remote", default="origin", help="Fetch missing immutable commits from this configured remote")
    parser.add_argument("--aa-pairs", type=int, choices=(3, 4), default=3)
    parser.add_argument("--ab-pairs", type=int, default=4, help="Even count >=4, preserving equal AB/BA orders")
    parser.add_argument("--budget-seconds", type=int, default=3120, help="At most 52 min, leaving a 55-min job upload margin")
    parser.add_argument("--build-timeout", type=int, default=660)
    parser.add_argument("--link-timeout", type=int, default=180)
    parser.add_argument("--run-timeout", type=int, default=480)
    parser.add_argument("--cluster-timeout", type=int, default=180, help="Finite candidate cross-node correctness budget")
    parser.add_argument("--plan-only", action="store_true", help="Only freeze harness/plans/declaration; no subprocess/build/experiment")
    args = parser.parse_args()
    args.started_monotonic = time.monotonic()
    args.repo, args.output = args.repo.resolve(), args.output.resolve()
    require(args.ab_pairs >= 4 and args.ab_pairs % 2 == 0, "AB pairs must be even and >=4")
    require(0 < args.budget_seconds <= 3120 and min(args.build_timeout, args.link_timeout, args.run_timeout, args.cluster_timeout) > 0,
            "Invalid command or study budget")
    require(args.repo.is_dir() and not args.output.is_relative_to(args.repo), "Output must be outside the source checkout")
    require(sys.platform == "linux", "run.py process counters require Linux")
    args.output.mkdir(parents=True, exist_ok=False)
    study = None
    initial = {"status": "preparing", "started": now(), "plan_only": args.plan_only}
    save(args.output / "result.json", initial)
    try:
        catalog, specifications, panels, early_aa, preflight = blueprint()
        # The gates and full case list are declared before compilation or data.
        save(args.output / "declaration.json", declaration(args, catalog, specifications, panels, early_aa, preflight))
        harness = freeze_harness(args.output)
        prepare_plans(args.output, harness, catalog, specifications)
        save(args.output / "resolved-cases.json", catalog)
        if args.plan_only:
            save(args.output / "result.json", {**initial, "status": "planned_only", "finished": now(),
                 "declaration": receipt(args.output / "declaration.json")})
            progress("planned-only", output=str(args.output))
            return 0
        study = Study(args, args.output, harness, catalog, panels, early_aa, preflight)
        study.checkpoint()
        return 0 if study.execute() else 1
    except BaseException as error:
        report = study.report if study else initial
        report.update(status="failed", failure={"type": type(error).__name__, "message": str(error),
                      "traceback": traceback.format_exc()}, finished=now())
        save(args.output / "result.json", report)
        progress("failed-preserved", output=str(args.output), error=str(error))
        return 1
    finally:
        if study:
            study.report.update(finished=now(), host_finish=host())
            study.checkpoint()


if __name__ == "__main__":
    def interrupted(signum, _frame):
        raise InterruptedError(f"Received signal {signum}; stop only this script's active command group")
    signal.signal(signal.SIGTERM, interrupted)
    signal.signal(signal.SIGINT, interrupted)
    raise SystemExit(main())
