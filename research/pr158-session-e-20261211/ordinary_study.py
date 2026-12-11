#!/usr/bin/env python3
"""One frozen product SHA, three capability closures, ordinary Memory KV only.

Reuse capability_study's Cargo/closure/CAS machinery and run.py's paired
measurement protocol. --plan-only creates plans and receipts without spawning
any subprocess. Execution is reserved for an isolated Linux GNU runner.
"""
import argparse
from collections import Counter
import json
import math
import os
from pathlib import Path
import re
import shutil
import signal
import statistics
import sys
import time
import traceback

sys.dont_write_bytecode = True
import capability_study as closure
import ci_study as paired
import plans as resp
import run as measurements

HERE = Path(__file__).resolve().parent
SCHEMA = "pr158-session-e-ordinary-capability-v1"
ROWS = 4096
VALUE_BYTES = 32
REPETITIONS = 4
MILLISECONDS = 5000
BUDGET_SECONDS = 45 * 60
PANEL_TIMEOUT = 420
AA_BOUNDS = {"ops_per_second": [0.95, 1.05], "cpu_ns_per_op": [0.95, 1.05],
             "p99_ns": [0.85, 1.15]}
PROFILE = {
    "name": "release", "opt_level": 3, "debug": 0, "lto": "off",
    "codegen_units": 128, "jobs": 2, "incremental": False,
    "debug_assertions": False, "overflow_checks": False,
}
FLAVORS = ("full", "reduced", "union")
INPUTS = ("ordinary_study.py", "ordinary_driver.rs", "README-ordinary.md",
          "capability_study.py", "ci_study.py", "run.py", "plans.py", "service_driver.rs")
DRIVERS = [
    {"id": "native", "filename": "ordinary_driver.rs", "test": False,
     "crates": ["nazo_state", "serde_json"]},
    {"id": "service", "filename": "service_driver.rs", "test": False,
     "crates": ["nazo_state", "nazo_state_server", "serde_json"]},
]
require, save, receipt, sha, now = closure.require, closure.save, closure.receipt, closure.sha, closure.now


class AAGateFailure(RuntimeError):
    pass


def key(row):
    return f"ordinary:{row:016x}".encode("ascii")


def value(row, version):
    return (row.to_bytes(8, "little") + bytes([version])
            + bytes((row * 17 + offset * 29 + version * 131) % 256 for offset in range(9, VALUE_BYTES)))


def decode_request(frame):
    """Independent, bounded decoder for the generated SET/GET RESP arrays."""
    cursor = 0

    def count(prefix):
        nonlocal cursor
        end = frame.index(b"\r\n", cursor)
        require(frame[cursor:cursor + 1] == prefix, "Plan has an incorrect RESP prefix")
        text = frame[cursor + 1:end]
        require(text and text.isdigit(), "Plan has an invalid unsigned RESP length")
        cursor = end + 2
        return int(text)

    length = count(b"*")
    require(length in (2, 3), "Ordinary plan permits only GET/SET arity")
    parts = []
    for _ in range(length):
        size = count(b"$")
        end = cursor + size
        require(frame[end:end + 2] == b"\r\n", "Plan bulk suffix is incomplete")
        parts.append(frame[cursor:end])
        cursor = end + 2
    require(cursor == len(frame), "Plan has trailing bytes")
    return parts


def verify_plan(plan):
    """Execute two complete cycles in a Python byte map, never product code."""
    state, coverage = {}, Counter()
    changed_writes = 0
    queries = plan["queries"]
    for phase, commands in (("seed", plan["seed"]), ("cycle-1", queries),
                            ("cycle-2", queries), ("post", plan["post"])):
        for encoded, expected_hex in commands:
            parts = decode_request(bytes.fromhex(encoded))
            expected = bytes.fromhex(expected_hex)
            if parts[0] == b"SET" and len(parts) == 3:
                require(expected == b"+OK\r\n", "Independent SET acknowledgment differs")
                if phase.startswith("cycle"):
                    require(state.get(parts[1]) != parts[2], "Measured SET would be a same-value write")
                    changed_writes += 1
                state[parts[1]] = parts[2]
            elif parts[0] == b"GET" and len(parts) == 2:
                actual = state[parts[1]]
                # Do not reuse plans.bulk() to verify its own serialization.
                require(expected == b"$" + str(len(actual)).encode() + b"\r\n" + actual + b"\r\n",
                        "Independent GET bytes differ")
            else:
                raise RuntimeError("Ordinary workload contains a command other than SET/GET")
            if phase == "cycle-1":
                coverage[(parts[0].decode(), parts[1])] += 1
    require(state == {key(row): value(row, 0) for row in range(ROWS)},
            "Complete cycle/post does not restore the declared state")
    workload = plan["ordinary_contract"]["workload"]
    expected_coverage = {(command, key(row)): count for row in range(ROWS)
                         for command, count in (("GET", 1),) if workload == "get"}
    if workload == "mixed":
        expected_coverage = {(command, key(row)): 2 for row in range(ROWS) for command in ("GET", "SET")}
    require(coverage == expected_coverage, "Measured cycle does not cover every key uniformly")
    require(changed_writes == (ROWS * 4 if workload == "mixed" else 0), "Incorrect changed-write count")
    return {"model": "independent Python byte-map + independent RESP reply serialization",
            "cycles_checked": 2, "keys_per_cycle": ROWS, "changed_writes_checked": changed_writes,
            "complete_state_after_cycle_equals_seed": True, "verified": True}


def make_plan(workload):
    seed = []
    for row in range(ROWS):
        seed += [resp.pair(["SET", key(row), value(row, 0)], b"+OK\r\n"),
                 resp.pair(["GET", key(row)], resp.bulk(value(row, 0)))]
    if workload == "get":
        queries = [resp.pair(["GET", key(row)], resp.bulk(value(row, 0))) for row in range(ROWS)]
    elif workload == "mixed":
        queries = []
        for version in (1, 0):
            for row in range(ROWS):
                queries += [resp.pair(["SET", key(row), value(row, version)], b"+OK\r\n"),
                            resp.pair(["GET", key(row)], resp.bulk(value(row, version)))]
    else:
        raise ValueError("Unknown ordinary workload")
    plan = {
        "label": f"ordinary-{workload}-n{ROWS}-v{VALUE_BYTES}",
        "seed": seed, "queries": queries,
        "post": [resp.pair(["GET", key(row)], resp.bulk(value(row, 0))) for row in range(ROWS)],
        "oracle": "key-specific binary bytes; complete 4096-key order; mixed versions 1 then 0",
        "verified_fields": "complete GET payloads and exact SET acknowledgments; every key checked after timing",
        "ordinary_contract": {
            "schema": "ordinary-kv-v1", "workload": workload, "rows": ROWS,
            "value_bytes": VALUE_BYTES, "key_bytes": len(key(0)),
            "key_order": "ascending row in each complete phase",
            "value_identity": "u64 little-endian row, one version byte, deterministic suffix",
            "versions_per_mixed_cycle": [1, 0], "seed_and_final_version": 0,
            "warmup_cycles": 8, "timer_check_interval_commands": len(queries),
            "queries_per_cycle": len(queries), "memory_mode_only": True,
            "capability_commands_or_objects": False,
        },
    }
    return plan, verify_plan(plan)


def prepare_inputs(output):
    harness = output / "harness"
    harness.mkdir()
    files = {name: closure.copy_frozen(HERE / name, harness / name) for name in INPUTS}
    save(output / "harness-manifest.json", files)
    plans_dir = output / "plans"
    plans_dir.mkdir()
    plan_records, cases = {}, []
    for workload in ("get", "mixed"):
        plan, oracle = make_plan(workload)
        path = plans_dir / f"{workload}.json"
        save(path, plan)
        path.chmod(0o444)
        plan_records[workload] = {**receipt(path), "independent_model": oracle,
                                  "contract": plan["ordinary_contract"]}
        for surface in ("native", "embedded", "tcp"):
            case = {"label": f"ordinary-{surface}-{workload}", "workload": workload,
                    "ordinary_plan": str(path), "surface": surface}
            if surface == "native":
                case.update(kind="native", args=[str(path)])
            else:
                case.update(kind="service", plan=str(path))
            cases.append(case)
    save(output / "plans-manifest.json", plan_records)
    save(output / "cases.json", cases)
    return harness, cases, plan_records


def declaration(args):
    return {
        "schema": SCHEMA, "declared_at": now(), "plan_only": args.plan_only,
        "requested_ref": args.ref, "repo": str(args.repo), "profile": PROFILE,
        "source_selection": "one exact 40-hex commit; no moving head, branch or tag",
        "same_source_path": str(args.output / "worktrees" / "source"),
        "source_resolved_only_on_execution": True, "toolchain": closure.RUST_VERSION,
        "feature_closures": {
            "full": {"cargo": "service defaults", "core_exact": closure.CORE_FULL,
                     "service": "committed default closure including default/json/search"},
            "reduced": {"cargo": "--no-default-features --features " + closure.FEATURE_ARGUMENT,
                        "core_exact": closure.CORE_REDUCED, "service_exact": closure.SERVICE_REDUCED},
            "union": {"cargo": "--no-default-features --features nazo-state/search," + closure.FEATURE_ARGUMENT,
                      "core_exact": closure.CORE_FULL, "service_exact": closure.SERVICE_REDUCED},
        },
        "builder": "capability_study.Study explicit hooks; unchanged default remains O0 correctness",
        "workloads": {"rows": ROWS, "value_bytes": VALUE_BYTES, "modes": ["get", "mixed"],
                      "surfaces": ["native", "embedded", "tcp"], "resp": 2, "memory_only": True,
                      "native_and_service_same_RESP_plan": True, "native_decoding_untimed": True,
                      "shards": {"native": 16, "embedded": 16, "tcp": 32},
                      "clients": 1, "pipeline": 1, "saturation_claim": False},
        "schedule": [{"name": f"{candidate}-{stage}", "stage": stage,
                      "roles": ["full-first", "full-second"] if stage == "aa" else ["full", candidate],
                      "pairs_per_case": REPETITIONS, "milliseconds_per_run": MILLISECONDS,
                      "cases": 6, "role_order": "run.py alternates by repetition + case offset"}
                     for candidate in ("reduced", "union") for stage in ("aa", "ab")],
        "same_ELF_AA_before_each_contrast": True, "AA_bounds": AA_BOUNDS,
        "AA_failure": "strict stop; retain all samples; no retries, bias subtraction or relaxed bounds",
        "nominal_timed_seconds": 960, "wall_budget_seconds": BUDGET_SECONDS,
        "one_panel_timeout_seconds": PANEL_TIMEOUT, "one_build_timeout_seconds": closure.BUILD_TIMEOUT,
        "timers": {
            "latency": "one complete query and byte validation; owned Native GET drop included",
            "wall": "all measured requests, result validation, histogram updates and cycle checks",
            "duration": "actual elapsed_ns; check only at full-cycle boundary (4096 GET or 16384 mixed commands)",
            "CPU": "run.py ready-to-measured process ticks including bounded report and barrier cost",
            "memory": "RSS/PSS/VmHWM after measured report; fixture, histogram and runtime retained, no subtraction",
        },
        "TCP_cost_scope": "server primary; client and server+client CPU/PSS reported separately; no cost disappears",
        "ELF_scope": "frozen unstripped file bytes per server/native/service image, same profile; no rlib-size-as-RSS claim",
        "natural_control": "full and union core feature sets identical; retain core rlib/native ELF hash equality",
        "capability_scope": "no JSON/Search invocation or object; does not imply benefits when those features are used",
        "correctness_prerequisite": "caller supplies a separately validated exact product candidate; this job verifies ordinary operations only",
        "cleanup": "only owned child process groups; preserve worktree, every failed sample and build/ELF receipts",
    }


class Study(closure.Study):
    def __init__(self, args, harness, cases, plan_records):
        super().__init__(args, harness, args.output / "declaration.json", build_profile=PROFILE,
                         capture_server=True, driver_specifications=DRIVERS,
                         budget_description="45-minute ordinary study")
        require(paired.AA_BOUNDS == AA_BOUNDS, "Shared paired summary's AA bounds changed")
        for name in ("configs", "runs"):
            (self.output / name).mkdir()
        self.cases, self.plan_records = cases, plan_records
        self.roles = {}
        self.frozen_hashes = {}
        self.harness_files = json.loads((self.output / "harness-manifest.json").read_text())
        self.report.update(schema=SCHEMA, performance_study=True, correctness_only=False,
                           performance_result=False, performance_acceptance=None, stages=[])
        self.report["host_start"]["purpose"] = "ordinary storage same-runner paired measurements and build provenance"
        self.checkpoint()

    def unchanged(self):
        for item in self.harness_files.values():
            require(sha(item["path"]) == item["sha256"], "Frozen harness changed")
        for item in self.plan_records.values():
            require(sha(item["path"]) == item["sha256"], "Frozen ordinary plan changed")
        for path, expected in self.frozen_hashes.items():
            require(sha(path) == expected, "Frozen ELF changed")

    def verify_rows(self, directory, config):
        rows = paired.completed_rows(directory, config, REPETITIONS)
        identity = json.loads((directory / "identity.json").read_text())
        require(identity["milliseconds"] == MILLISECONDS
                and identity["script_sha256"] == sha(self.harness / "run.py"), "Incorrect measurement program or duration")
        require(identity["boot_id"] == self.report["host_start"]["boot_id"], "Runner boot identity changed")
        for artifacts in identity["binaries"].values():
            for item in artifacts.values():
                require(self.frozen_hashes[item["path"]] == item["sha256"], "Measured ELF differs from build")
        for path, digest in identity["plans"].items():
            require(sha(path) == digest, "run.py plan bytes changed")
        extra = []
        for row in rows:
            plan = json.loads(Path(row["case"]["ordinary_plan"]).read_text())
            ready, measured = row["ready"], row["measured"]
            cycle = len(plan["queries"])
            require(ready["label"] == measured["label"] == plan["label"], "Driver label differs from its plan")
            require(ready["queries"] == cycle and ready["preflight_verified_ops"] == cycle * 8,
                    "Driver did not warm up every key in eight complete cycles")
            require(ready["oracle"] == plan["oracle"] and ready["verified_fields"] == plan["verified_fields"],
                    "Driver's verification contract differs from the frozen plan")
            operations, lower, upper = measurements.measurement_metrics(measured)
            require(operations % cycle == 0 and measured["elapsed_ns"] >= MILLISECONDS * 1_000_000,
                    "Incomplete query cycle or shorter-than-declared interval")
            require((lower, upper) == (row["p99_ns_lower"], row["p99_ns"]), "Retained P99 differs from raw histogram")
            done = [json.loads(line) for line in row["tail"].splitlines() if line.strip()]
            require(len(done) == 1 and done[0].get("event") == "done" and done[0].get("verified") is True,
                    "Missing exact verified post-run completion (including Native)")
            if row["case"]["kind"] == "native":
                require(ready.get("program_verified") is True and ready["ordinary_contract"] == plan["ordinary_contract"],
                        "Native did not independently verify the common program")
                require(done[0].get("operations") == operations and done[0].get("whole_dataset_verified") is True
                        and done[0].get("post_verified_commands") == ROWS, "Native post-check omits measured state")
            cpu = row["cpu_ns_per_op"]
            pss, rss = row["pss_kib"], row["rss_kib"]
            if row["case"]["surface"] == "tcp":
                require(all(isinstance(row[name], (int, float)) and math.isfinite(row[name]) and row[name] > 0
                            for name in ("client_cpu_ns_per_op", "client_pss_kib", "client_rss_kib")),
                        "TCP client cost is missing/zero; do not shift or discard it")
                cpu += row["client_cpu_ns_per_op"]
                pss += row["client_pss_kib"]
                rss += row["client_rss_kib"]
            extra.append({"ordinal": row["ordinal"], "repetition": row["repetition"], "role": row["role"],
                          "case": row["case"]["label"], "operations": operations,
                          "actual_elapsed_ns": measured["elapsed_ns"], "complete_cycles": operations // cycle,
                          "timer_check_interval_commands": cycle, "post_verified": True,
                          "total_cpu_ns_per_op": cpu, "process_pss_sum_kib": pss,
                          "process_rss_sum_kib": rss, "rss_sum_includes_shared_pages_more_than_once": row["case"]["surface"] == "tcp",
                          "observed_process_peak_rss_kib": row["after"]["VmHWM"]})
        save(directory / "ordinary-verification.json", extra)
        return rows, extra

    def panel(self, name, roles, aa):
        config = {"roles": roles, "cases": self.cases}
        config_path = self.output / "configs" / f"{name}.json"
        save(config_path, config)
        directory = self.output / "runs" / name
        stage = {"name": name, "config": receipt(config_path), "started": now(),
                 "AA_gate": aa, "complete": False, "output": str(directory)}
        self.report["stages"].append(stage)
        self.checkpoint()
        self.unchanged()
        self.processes.run(f"ordinary-{name}", [sys.executable, self.harness / "run.py", "--config", config_path,
            "--output", directory, "--repetitions", str(REPETITIONS), "--milliseconds", str(MILLISECONDS),
            "--lock-path", self.output / "heavy.lock"], self.output, PANEL_TIMEOUT,
            env=self.env, overrides=self.overrides)
        rows, extra = self.verify_rows(directory, config)
        self.unchanged()
        labels = [case["label"] for case in self.cases]
        summary = paired.paired_summary(rows, labels, list(roles), REPETITIONS, aa=aa)
        summary["ordinary_scope"] = "same exact product SHA; only feature closure differs; Memory, one client, no capability data"
        summary["total_costs"] = []
        role_names = list(roles)
        for label in labels:
            ratios = []
            for repetition in range(REPETITIONS):
                pair = {item["role"]: item for item in extra if item["case"] == label and item["repetition"] == repetition}
                ratios.append({metric: pair[role_names[1]][metric] / pair[role_names[0]][metric]
                               for metric in ("total_cpu_ns_per_op", "process_pss_sum_kib", "process_rss_sum_kib")})
            summary["total_costs"].append({"label": label, "paired_ratios": ratios,
                "median_ratios": {metric: statistics.median(item[metric] for item in ratios) for metric in ratios[0]},
                "gate": "original AA gate uses observed-process CPU; total costs are retained, never subtracted"})
        save(directory / "paired-summary.json", summary)
        stage.update(complete=True, passed=summary["passed"], finished=now(),
                     identity=receipt(directory / "identity.json"), runs=receipt(directory / "runs.jsonl"),
                     ordinary_verification=receipt(directory / "ordinary-verification.json"),
                     summary=receipt(directory / "paired-summary.json"))
        self.checkpoint()
        if aa and not summary["passed"]:
            raise AAGateFailure(f"{name}: fixed AA gate rejected; stop without retry or subsequent AB")

    def execute(self):
        self.toolchain()
        self.prepare_source()
        manifests = {}
        for flavor in FLAVORS:
            self.unchanged()
            manifest = self.build(flavor)
            manifests[flavor] = manifest
            role = {name: manifest["executables"][name]["path"] for name in ("native", "service")}
            role["server"] = manifest["server"]["path"]
            self.roles[flavor] = role
            for name, path in role.items():
                image = manifest["server"] if name == "server" else manifest["executables"][name]
                self.frozen_hashes[path] = image["sha256"]
        self.report["ELF_files"] = {flavor: {name: receipt(path) for name, path in role.items()}
                                    for flavor, role in self.roles.items()}
        self.report["full_union_natural_control"] = {
            "core_features_identical": manifests["full"]["core_features"] == manifests["union"]["core_features"],
            "core_rlib": {flavor: manifests[flavor]["libraries"]["nazo_state"] for flavor in ("full", "union")},
            "core_rlib_sha256_identical": manifests["full"]["libraries"]["nazo_state"]["sha256"] == manifests["union"]["libraries"]["nazo_state"]["sha256"],
            "native_ELF_sha256_identical": sha(self.roles["full"]["native"]) == sha(self.roles["union"]["native"]),
            "interpretation": "core features match; Native is a control, not an expected service-trimming gain",
        }
        self.checkpoint()
        for candidate in ("reduced", "union"):
            self.panel(f"{candidate}-aa", {"full-first": self.roles["full"], "full-second": self.roles["full"]}, aa=True)
            self.panel(f"{candidate}-ab", {"full": self.roles["full"], candidate: self.roles[candidate]}, aa=False)
        self.unchanged()
        save(self.output / "source-final.json", self.source("ordinary-final"))
        self.report.update(status="complete_verified_paired_data", passed=True, performance_result=True,
                           performance_acceptance=None, finished=now(),
                           source_final=receipt(self.output / "source-final.json"),
                           conclusion="All fixed measurements and AA gates completed; no automatic improvement or equivalence verdict")
        self.checkpoint()
        return 0


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--repo", type=Path, required=True)
    parser.add_argument("--ref", required=True, help="Exact validated product commit: 40 hex characters")
    parser.add_argument("--output", type=Path, required=True, help="New owned directory outside product/harness checkouts")
    parser.add_argument("--cargo", required=True)
    parser.add_argument("--rustc", required=True)
    parser.add_argument("--plan-only", action="store_true")
    args = parser.parse_args()
    args.started = time.monotonic()
    args.deadline = args.started + BUDGET_SECONDS
    args.oracles = []
    if re.fullmatch(r"[0-9a-fA-F]{40}", args.ref) is None:
        parser.error("--ref must be an exact 40-character hexadecimal commit SHA")
    args.ref = args.ref.lower()
    args.repo, args.output = args.repo.resolve(), args.output.resolve()
    if sys.platform != "linux":
        parser.error("Linux /proc and native Linux GNU Rust are required")
    if not args.repo.is_dir() or not (args.repo / ".git").exists():
        parser.error("--repo must be an existing Git checkout")
    if args.output.exists() or args.output.is_relative_to(args.repo) or args.output.is_relative_to(HERE.parents[1]):
        parser.error("--output must be new and outside both product and harness checkouts")
    for name in ("cargo", "rustc"):
        supplied = getattr(args, name)
        found = shutil.which(supplied) if os.sep not in supplied else supplied
        if not found or not Path(found).is_file() or not os.access(found, os.X_OK):
            parser.error(f"--{name} must be an existing executable")
        setattr(args, name, str(Path(found).absolute()))
    args.output.mkdir(parents=True)
    initial = {"schema": SCHEMA, "started": now(), "status": "preparing", "plan_only": args.plan_only,
               "requested_ref": args.ref, "performance_result": False, "source_resolved": False}
    save(args.output / "result.json", initial)
    study = None
    try:
        require(paired.AA_BOUNDS == AA_BOUNDS, "Shared AA thresholds differ from the frozen declaration")
        save(args.output / "declaration.json", declaration(args))
        harness, cases, plan_records = prepare_inputs(args.output)
        if args.plan_only:
            save(args.output / "result.json", {**initial, "status": "planned_only", "finished": now(),
                "declaration": receipt(args.output / "declaration.json"),
                "harness": receipt(args.output / "harness-manifest.json"),
                "plans": receipt(args.output / "plans-manifest.json"), "cases": receipt(args.output / "cases.json"),
                "not_executed": ["subprocess", "Git source resolution", "toolchain validation", "build", "link", "product operation", "performance"]})
            closure.progress("ordinary-planned-only", output=str(args.output), ref=args.ref)
            return 0
        study = Study(args, harness, cases, plan_records)
        return study.execute()
    except BaseException as error:
        report = study.report if study else initial
        report.update(status="stopped_AA_gate" if isinstance(error, AAGateFailure) else "failed",
                      passed=False, performance_result=False, finished=now(), failure={
                          "type": type(error).__name__, "message": str(error), "traceback": traceback.format_exc(),
                          "classification": "AA_validity_rejected" if isinstance(error, AAGateFailure)
                          else "build_or_harness_or_ordinary_correctness_failure_requires_attribution",
                          "automatic_retry": False})
        save(args.output / "result.json", report)
        closure.progress("ordinary-failed-preserved", error=str(error), output=str(args.output))
        return 1
    finally:
        if study:
            study.processes.close()


if __name__ == "__main__":
    def interrupted(signum, _frame):
        raise RuntimeError(f"Interrupted by signal {signum}; preserve all evidence")
    signal.signal(signal.SIGTERM, interrupted)
    signal.signal(signal.SIGINT, interrupted)
    raise SystemExit(main())
