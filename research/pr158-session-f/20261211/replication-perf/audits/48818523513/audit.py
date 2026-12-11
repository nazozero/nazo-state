#!/usr/bin/env python3
"""Read original replication artifacts; never build or start a service.

Uses immutable, locally stored Git objects for source identity and for replaying
the original frozen receipt checks. It does not alter any original observation.
"""
from __future__ import annotations

import argparse
import csv
from datetime import datetime, timezone
import hashlib
import importlib.util
import json
from pathlib import Path
import subprocess
import sys
import tempfile

RUN = 48818523513
REMOTE_HEAD = "822e2cef8394bd3f3a8b9d2026a50944e1bc9f60"
LOCAL_HEAD = "950dfffeaef71343b62593a961610b8f837fda62"
TREE = "c6277a48d3cca8a42bbeaefb8cf8ff1151ae11e2"
ARCHIVE_SHA = "fa5adebd93dbdf07b963b7b9d30a282f17461437ef66cc9ea48aad966c9c433a"
EVIDENCE = "ebe64615f4a9e7548b76aa99475d03833c4f2ad2"
HARNESS = "tools/research/pr158_session_f_replication_perf/"


def require(value, message):
    if not value:
        raise RuntimeError(message)


def sha(path):
    with Path(path).open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def read(path):
    return json.loads(Path(path).read_text())


def elapsed(start, end):
    return (datetime.fromisoformat(end) - datetime.fromisoformat(start)).total_seconds()


def git(repo, *arguments):
    return subprocess.check_output(["git", *arguments], cwd=repo, stderr=subprocess.PIPE)


def git_hashes(repo, revision, names):
    """Hash native Git blobs without exporting an archive or changing a checkout."""
    process = subprocess.Popen(["git", "cat-file", "--batch"], cwd=repo,
                               stdin=subprocess.PIPE, stdout=subprocess.PIPE)
    result = {}
    try:
        for name in names:
            process.stdin.write((revision + ":" + name + "\n").encode())
            process.stdin.flush()
            header = process.stdout.readline().decode().strip().split()
            require(len(header) == 3 and header[1] == "blob", "native source blob missing: " + name)
            remaining, digest = int(header[2]), hashlib.sha256()
            while remaining:
                data = process.stdout.read(min(remaining, 1048576))
                require(data, "native source blob truncated")
                remaining -= len(data)
                digest.update(data)
            require(process.stdout.read(1) == b"\n", "native Git batch delimiter")
            result[name] = digest.hexdigest()
    finally:
        process.stdin.close()
        process.stdout.close()
    require(process.wait() == 0, "native Git blob reader failed")
    return result


def load_frozen_modules(repo, revision, directory):
    modules = {}
    for name in ("build", "checks"):
        path = directory / (name + ".py")
        path.write_bytes(git(repo, "show", revision + ":" + HARNESS + name + ".py"))
        spec = importlib.util.spec_from_file_location(name, path)
        module = importlib.util.module_from_spec(spec)
        sys.modules[name] = module
        spec.loader.exec_module(module)
        modules[name] = module
    return modules["build"], modules["checks"]


def audit(repository, raw, archive):
    require(sha(archive) == ARCHIVE_SHA, "original Actions ZIP SHA differs")
    base = raw / "pr158-f-replication-evidence"
    preflight = raw / "pr158-f-replication-preflight"
    state = read(base / "study.json")
    plan = state["plan"]
    require(state["source_sha"] == REMOTE_HEAD and state["complete"] is False, "original run status differs")
    require(state["aa_cells"] == 14 and state["ab_cells"] == 0, "original completion counters differ")
    require((preflight / "source-identity.txt").read_text().splitlines() == [REMOTE_HEAD, TREE], "preflight source identity differs")
    frozen_revision = None
    for revision in (REMOTE_HEAD, LOCAL_HEAD):
        try:
            actual_tree = git(repository, "rev-parse", revision + "^{tree}").decode().strip()
        except subprocess.CalledProcessError:
            continue
        require(actual_tree == TREE, "immutable harness tree differs")
        frozen_revision = revision
        break
    require(frozen_revision is not None, "native Git lacks the original harness commit or its identical local remap")
    require(read(preflight / "source-manifest.json")["passed"] is True, "frozen harness manifest failed")
    require((preflight / "source-status.txt").read_bytes() == b"", "frozen harness was dirty")
    frozen_plan = git(repository, "show", frozen_revision + ":" + HARNESS + "plan.json")
    require(hashlib.sha256(frozen_plan).hexdigest() == state["plan_sha256"] and json.loads(frozen_plan) == plan,
            "actual study plan differs from the frozen native Git object")
    inventory = read(base / "evidence-inventory.json")
    for name, record in inventory.items():
        path = base / name
        require(path.is_file() and path.stat().st_size == record["bytes"] and sha(path) == record["sha256"],
                "original evidence inventory mismatch: " + name)
    evidence_report = {"run": RUN, "remote_head": REMOTE_HEAD, "local_remapped_head": LOCAL_HEAD,
                       "identical_harness_tree": TREE, "native_harness_revision_used": frozen_revision,
                       "artifact_id": 16542867501, "archive_sha256": ARCHIVE_SHA,
                       "native_evidence_commit": EVIDENCE, "inventory_files_verified": len(inventory),
                       "original_failure": state["failure"], "original_complete": False,
                       "aa_cells": 14, "ab_cells": 0, "original_failed_utc": state["failed_utc"]}
    with tempfile.TemporaryDirectory(prefix="f-repl-frozen-audit-") as temporary:
        build, checks = load_frozen_modules(repository, frozen_revision, Path(temporary))
        products, original_sources = {}, {}
        for arm in ("parent", "candidate"):
            identity = read(base / "builds" / arm / "identity.json")
            require(identity["complete"] is True and identity["sha"] == plan[arm], "product arm incomplete")
            require(identity["source_manifest_check"]["passed"] is True and identity["sources_unchanged"] is True
                    and identity["final_git_status_clean"] is True, "product source receipt failed")
            require(git(repository, "rev-parse", plan[arm] + "^{tree}").decode().strip() == identity["tree"], "product Git tree differs")
            names = git(repository, "ls-tree", "-r", "--name-only", plan[arm], "--", *build.PRODUCTION_INPUTS).decode().splitlines()
            sources = git_hashes(repository, plan[arm], names)
            require(sources == identity["sources"], "full product source inventory differs from native Git")
            manifest = git_hashes(repository, plan[arm], [build.SOURCE_MANIFEST])[build.SOURCE_MANIFEST]
            require(manifest == identity["source_manifest_sha256"], "original product manifest hash differs")
            metadata = list((base / "steps").glob("*-" + arm + "-build.json"))
            require(len(metadata) == 1 and read(metadata[0])["returncode"] == 0, "product Cargo did not succeed")
            stdout, stderr = metadata[0].with_suffix(".stdout.log"), metadata[0].with_suffix(".stderr.log")
            require(sha(stdout) == identity["cargo_stdout_sha256"] and sha(stderr) == identity["cargo_stderr_sha256"], "Cargo log hash differs")
            verbose = []
            artifacts, relevant = build.parse_artifacts(stdout, Path(identity["source_path"]), verbose)
            rustc = build.parse_rustc(stderr, Path(identity["source_path"]))
            require(relevant == identity["relevant_artifacts"] and rustc == identity["rustc_invocations"]
                    and verbose == identity["cargo_verbose_build_script_lines"], "actual compilation receipt replay differs")
            elf = build.elf_identity(base / "builds" / arm / "server")
            require(elf["sha256"] == identity["server_sha256"] and elf["bytes"] == identity["frozen_elf"]["bytes"], "actual frozen ELF differs")
            original_sources[arm] = sources
            products[arm] = {"sha": plan[arm], "tree": identity["tree"], "source_files_verified": len(sources),
                             "source_manifest_sha256": manifest, "source_path": identity["source_path"],
                             "independent_target": identity["environment"]["target"],
                             "server_sha256": elf["sha256"], "server_bytes": elf["bytes"],
                             "artifact_records": len(artifacts), "verbose_script_lines": len(verbose),
                             "relevant_artifacts": {name: {"fresh": row["fresh"], "features": row["features"], "profile": row["profile"]}
                                                    for name, row in relevant.items()},
                             "rustc_codegen": {name: row["codegen"] for name, row in rustc.items()},
                             "original_sources_unchanged_and_clean_receipt": True}
        delta = sorted(name for name in original_sources["parent"] | original_sources["candidate"]
                       if original_sources["parent"].get(name) != original_sources["candidate"].get(name))
        pair = read(base / "builds/source-pair.json")
        require(delta == sorted(build.EXPECTED_DELTA) == sorted(pair["changed"]), "frozen product delta differs")
        require(products["parent"]["source_path"] == products["candidate"]["source_path"]
                and products["parent"]["independent_target"] != products["candidate"]["independent_target"], "source/target isolation differs")
        driver = read(base / "builds/driver-identity.json")
        source_bytes = git(repository, "show", frozen_revision + ":" + HARNESS + "driver.rs")
        require(hashlib.sha256(source_bytes).hexdigest() == driver["source_sha256"], "frozen driver source differs")
        require(sha(base / "builds/driver") == driver["binary_sha256"]
                and sha(base / "builds/driver-tests") == driver["unit_test_elf"]["sha256"], "driver ELF identity differs")
        require(driver["freshly_compiled"] is True and driver["unit_test_count"] == 6, "driver compilation/tests receipt differs")
        completed, failed = [], []
        for path in sorted((base / "cells").glob("*/cell.json")):
            cell, directory = read(path), path.parent
            case = cell["case"]
            require(cell["server_sha256"] == products["parent"]["server_sha256"]
                    and cell["driver_sha256"] == driver["binary_sha256"], "AA cell did not use the frozen parent/driver ELF")
            primary = read(directory / "primary/process.json")
            replica = read(directory / "replica/process.json") if case["replica"] else None
            before_identity = checks.check_snapshot(read(directory / "before-snapshot.json"), primary["port"], replica["port"] if replica else None)
            for process in (primary, replica) if replica else (primary,):
                require(process["executable_sha256"] == products["parent"]["server_sha256"], "primary/follower actual ELF differs")
            if cell["complete"]:
                measurement = checks.verify_driver(directory, case, plan)
                require(all(cell["measurement"].get(key) == value for key, value in measurement.items()), "saved measured result differs from frozen replay")
                after_identity = checks.check_snapshot(read(directory / "after-snapshot.json"), primary["port"], replica["port"] if replica else None)
                checks.check_continuity(before_identity, after_identity)
                before, after = read(directory / "before-accounting.json"), read(directory / "after-accounting.json")
                cpu = {name: after["cpu_ns"][name] - value for name, value in before["cpu_ns"].items()}
                require(all(value >= 0 for value in cpu.values()) and cpu == cell["measurement"]["cpu_ns"], "raw process CPU deltas differ")
                require(sum(cpu.values()) / measurement["data_commands"] == cell["measurement"]["total_cpu_per_command"], "total CPU charge differs")
                require((cpu["primary"] + cpu.get("replica", 0)) / measurement["data_commands"] == cell["measurement"]["service_cpu_per_command"]
                        and cpu["client"] / measurement["data_commands"] == cell["measurement"]["client_cpu_per_command"], "service/client CPU charge differs")
                interval = (after["monotonic_ns"] - before["monotonic_ns"]) / 1e9
                require(interval == cell["measurement"]["accounting_interval_seconds"] and interval >= measurement["seconds"], "CPU interval differs or omits driver time")
                for side, snapshot in (("before", before), ("after", after)):
                    for metric, field in (("rss", "Rss"), ("pss", "Pss")):
                        values = {name: row["smaps_rollup_kib"][field] for name, row in snapshot["memory"].items()}
                        require(values == cell["measurement"][side + "_" + metric + "_kib"]
                                and sum(values.values()) == cell["measurement"][side + "_total_" + metric + "_kib"], "raw memory receipt differs")
                if case["mode"] == "sync":
                    expected = ["primary", "replica"] if case["replica"] else ["primary"]
                    require(cell["sync_reopened"] == expected, "native independent reopen set differs")
                    for name in expected:
                        checks.verify_bytes(directory, "reopen-" + name, measurement["final_generation"])
                        reopen = read(directory / ("reopen-" + name) / "process.json")
                        original = primary if name == "primary" else replica
                        require("--replicaof" not in reopen["command"] and reopen["executable_sha256"] == products["parent"]["server_sha256"]
                                and reopen["native"] == original["native"] and reopen["mode"] == "sync"
                                and reopen["pid"] != original["pid"] and original["returncode"] == -9
                                and elapsed(original["stopped_utc"], reopen["started_utc"]) >= 0,
                                "reopen was not independent after SIGKILL with the original native store and ELF")
                row = {"name": directory.name, "case": case["id"], "arm": cell["arm"], "actual_build": "parent",
                       "driver_seconds": measurement["seconds"], "wall_seconds": elapsed(cell["started_utc"], cell["finished_utc"]),
                       "cycles": measurement["cycles"], "cycle_samples": measurement["cycle_samples"],
                       "local_samples": measurement["local_samples"], "data_commands": measurement["data_commands"],
                       "commands_per_second": measurement["commands_per_second"],
                       "local_p99_us": measurement["local_p99_us"], "cycle_p99_us": measurement["cycle_p99_us"],
                       "wait_p99_us": measurement["wait_p99_us"], "wait_samples": measurement["wait_samples"],
                       "max_request_bytes": measurement["max_window_request_bytes"], "max_replication_delta": measurement["max_offset_delta"],
                       "cpu_ns": cpu, "total_cpu_ns_per_command": cell["measurement"]["total_cpu_per_command"],
                       "rss_kib_before": cell["measurement"]["before_rss_kib"], "rss_kib_after": cell["measurement"]["after_rss_kib"],
                       "pss_kib_before": cell["measurement"]["before_pss_kib"], "pss_kib_after": cell["measurement"]["after_pss_kib"],
                       "final_state_and_continuity_replayed": True, "independent_sync_reopen": cell.get("sync_reopened"),
                       "started_utc": cell["started_utc"], "finished_utc": cell["finished_utc"]}
                completed.append(row)
            else:
                with (directory / "offsets.csv").open() as stream:
                    rows = [{key: int(value) for key, value in row.items()} for row in csv.DictReader(stream)]
                require(len(rows) == 696 and all(row["window"] == index for index, row in enumerate(rows)), "partial window coverage differs")
                require(all(row["applied"] >= row["target"] and 0 <= row["target"] - row["before"] <= plan["max_window_replication_bytes"]
                            and row["request_bytes"] <= plan["max_window_request_bytes"] for row in rows), "partial prefix/budget observation failed")
                require(all(rows[index]["before"] == rows[index - 1]["target"] for index in range(1, len(rows))), "partial global offset chain differs")
                failed.append({"name": directory.name, "failure": cell["failure"], "wall_seconds": elapsed(cell["started_utc"], cell["failed_utc"]),
                               "completed_windows": len(rows), "data_commands_in_completed_windows": len(rows) * 512,
                               "p16_batches_in_completed_windows": len(rows) * 32, "all_observed_prefixes_applied": True,
                               "max_request_bytes": max(row["request_bytes"] for row in rows),
                               "max_replication_delta": max(row["target"] - row["before"] for row in rows),
                               "polls_min": min(row["polls"] for row in rows), "polls_max": max(row["polls"] for row in rows),
                               "driver_stdout": (directory / "driver-stdout.log").read_text(),
                               "driver_stderr_bytes": (directory / "driver-stderr.log").stat().st_size,
                               "after_cpu_final_state_sync_reopen_verified": False,
                               "native_bytes_retained": {name: sum(p.stat().st_size for p in (directory / name / "native").rglob("*") if p.is_file())
                                                         for name in ("primary", "replica")}})
        require(len(completed) == 14 and len(failed) == 1, "completion coverage differs")
        fixed_seconds = elapsed(state["started_utc"], min(row["started_utc"] for row in completed))
        projected_sync_seconds = plan["max_cell_seconds"] * plan["min_windows"] / failed[0]["completed_windows"]
        sync_overhead = max(row["wall_seconds"] - row["driver_seconds"] for row in completed if row["case"] == "sync-standalone-set")
        future_sync_overhead = max(0, failed[0]["wall_seconds"] - plan["max_cell_seconds"]) + 2 * sync_overhead
        projected_pair_seconds = sum(row["wall_seconds"] for row in completed) + 2 * (projected_sync_seconds + future_sync_overhead)
        projected_panel_seconds = projected_pair_seconds * plan["pairs"] * 2
        budget = {"status": "capacity extrapolation only; no acceptance or completion claim",
                  "new_registration": {"max_cell_seconds": 600, "total_seconds": 18000, "step_minutes": 330, "job_minutes": 360,
                                       "cases": len(plan["cases"]), "aa_pairs": plan["pairs"], "ab_pairs": plan["pairs"],
                                       "min_windows": plan["min_windows"], "min_local_samples": 32000, "fresh_cells_required": 192},
                  "observed_fixed_build_setup_seconds": fixed_seconds,
                  "observed_14_cell_wall_seconds": sum(row["wall_seconds"] for row in completed),
                  "inferred_replicated_sync_measurement_seconds": projected_sync_seconds,
                  "additional_replicated_sync_setup_reopen_allowance_seconds": future_sync_overhead,
                  "inferred_full_pair_wall_seconds": projected_pair_seconds,
                  "inferred_12_pair_panel_plus_fixed_seconds": projected_panel_seconds + fixed_seconds,
                  "new_cell_budget_over_inferred_sync_duration": 600 / projected_sync_seconds,
                  "new_total_budget_over_inferred_complete_duration": 18000 / (projected_panel_seconds + fixed_seconds),
                  "stress_scenarios_seconds": {str(factor): factor * (projected_panel_seconds + fixed_seconds) for factor in (1.0, 1.25, 1.5, 1.75)},
                  "step_after_internal_deadline_margin_seconds": 330 * 60 - 18000,
                  "job_above_step_margin_seconds": (360 - 330) * 60,
                  "all_cells_at_individual_maximum_seconds": 192 * 600,
                  "assumptions": ["No observed cell is reused; every AA and AB cell starts independently.",
                                  "Both product arms are assumed to have baseline costs only for capacity planning; this is unmeasured for the candidate.",
                                  "The 696-window rate is extrapolated linearly; no full replicated Sync cell completed.",
                                  "Two times the largest completed standalone Sync setup/reopen overhead is reserved for a future paired Sync reopen.",
                                  "AA quality gates and the total deadline remain rejecting gates; the new budget cannot guarantee worst-case completion."]}
        return {"schema": "pr158-f-original-artifact-audit-v1", "actual_utc": datetime.now(timezone.utc).isoformat(),
                "audit_script_sha256": sha(__file__), "evidence": evidence_report, "products": products,
                "verified_product_delta": delta, "driver_identity": driver, "completed_aa_cells": completed,
                "partial_failed_cell": failed[0], "budget_assessment": budget,
                "unchanged_contract": plan, "local_product_builds_or_services_started": False,
                "original_failures_preserved": {"first_run": 48815681613, "first_native_evidence": "e1dd318381bdb57a1242662475e06a0bbda60183",
                                                "this_run": RUN, "this_native_evidence": EVIDENCE}}


def markdown(result):
    budget = result["budget_assessment"]
    lines = ["# Session F original replication evidence audit", "", "The original run remains failed: 14 completed AA cells, one partial AA cell, and zero AB cells. No AA quality gate or candidate performance acceptance was reached.", "",
             "## Actual completed observations", "", "All rows used the same parent ELF. Local P16 latency and whole-window replication completion latency are distinct measurements.", "",
             "| Cell | Windows | P16 samples | Seconds | Local P99 us | Whole-window P99 us | WAIT P99 us |", "|---|---:|---:|---:|---:|---:|---:|"]
    for row in result["completed_aa_cells"]:
        lines.append(f"| {row['name']} | {row['cycles']} | {row['local_samples']} | {row['driver_seconds']:.3f} | {row['local_p99_us']} | {row['cycle_p99_us']} | {row['wait_p99_us']} |")
    lines += ["", "The failed replicated Sync cell completed 696 windows / 356352 data commands / 22272 P16 batches before the 180-second rejection. Its partial prefix observations meet the request and offset bounds, but its final CPU, final-state, histogram and independent Sync-reopen checks did not complete. They are not inferred from the partial CSV.", "",
              "## Source and actual executable identity", "", "The audit hashes every recorded production source against immutable native Git blobs, replays the frozen Cargo/artifact/rustc checks, and verifies all four actual executable hashes. Both original manifests passed; the recorded source path was identical and target directories were independent.", ""]
    for arm, product in result["products"].items():
        lines.append(f"- {arm}: `{product['sha']}`; {product['source_files_verified']} native source files matched; actual server ELF `{product['server_sha256']}` ({product['server_bytes']} bytes).")
    lines += ["", "The complete JSON retains actual full default features, source trees/manifests, fresh:false targets, rustc codegen, CPU deltas and per-process RSS/PSS, with separate local/window/WAIT metrics. The optimized profile is O3, LTO off, debug info zero, CGU128, Rust 1.100.0. This is not the default ThinLTO profile.", "",
              "## Independent new budget assessment", "", "Proposed new registration: 600 seconds per cell, 18000 seconds total, 330-minute measurement step, 360-minute job. Keep all eight cases, 1000 windows / 32000 P16 minimum samples, six AA plus six AB pairs, semantics and quality thresholds unchanged. Start all 192 cells from zero; the 14 observations above are capacity evidence only.", "",
              f"Observed fixed construction/setup: {budget['observed_fixed_build_setup_seconds']:.3f} seconds. Observed 14-cell wall time: {budget['observed_14_cell_wall_seconds']:.3f} seconds. Linear extrapolation of the failed Sync cell gives {budget['inferred_replicated_sync_measurement_seconds']:.3f} seconds per 1000 windows. This is not a measured completed cell.", "",
              f"Including a conservative explicit reopen allowance, estimated complete execution is {budget['inferred_12_pair_panel_plus_fixed_seconds']:.3f} seconds ({budget['inferred_12_pair_panel_plus_fixed_seconds']/3600:.3f} hours). The new per-cell and total budgets provide approximately {budget['new_cell_budget_over_inferred_sync_duration']:.3f}x and {budget['new_total_budget_over_inferred_complete_duration']:.3f}x this estimate, respectively.", "",
              "| Capacity multiplier, including fixed work | Projected seconds | Within 18000 seconds |", "|---|---:|---|"]
    for factor, seconds in budget["stress_scenarios_seconds"].items():
        lines.append(f"| {factor}x | {seconds:.3f} | {'yes' if seconds <= 18000 else 'no'} |")
    lines += ["", "The 330-minute step leaves 1800 seconds beyond the controller deadline; the 360-minute job leaves a further 1800 seconds for setup and evidence upload. The separate native evidence job remains 30 minutes. These are operational margins, not permission to accept late results. At 600 seconds for all 192 cells, execution would require 115200 seconds; the total deadline still intentionally rejects that case.", "",
              "Required synchronized changes: plan max_cell_seconds/total_seconds; driver MAX_SECONDS and its derived output/loop/reportable logic; positive control fixture max_seconds; controller's two literal deadline messages; measurement step/job timeouts; explicit new execution registration and current-budget documentation. checks.py already validates against the plan. Do not change Git/manifest command timeouts, WAIT 5000ms, global-prefix polling 5s, histogram minima, phases, bounds, dispersion gates, or persistence/reopen behavior.", "",
              "## Preserved failures and provenance", "", f"[Original run {RUN}](https://github.com/nazozero/nazo-state/actions/runs/{RUN}); [artifact 16542867501](https://github.com/nazozero/nazo-state/actions/runs/{RUN}/artifacts/16542867501); original ZIP SHA-256: `{ARCHIVE_SHA}`. [Native evidence commit](https://github.com/nazozero/nazo-state/commit/{EVIDENCE}) is `{EVIDENCE}` (504 non-ELF files; the original Actions artifact retains all four ELFs). The initial parser failure remains at `e1dd318381bdb57a1242662475e06a0bbda60183`. This audit uses the original frozen tree `{TREE}`, with remote `{REMOTE_HEAD}` and its identical local remap `{LOCAL_HEAD}`.", "",
              "No product compilation, database process, new measurement, retry, or threshold change was executed by this audit.", "",
              "## Reproduce this read-only audit", "", "Supply a native Git checkout containing the frozen remote harness and product commits, or the recorded same-tree local remap, plus the original directly downloaded artifact. The script never fetches, builds or starts services.", "",
              "```sh", "python3 -B audit.py --repository /path/to/native-checkout --raw /path/to/unpacked-artifact --archive /path/to/original-artifact.zip --output /path/to/new-audit-output", "```", ""]
    return "\n".join(lines)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--repository", type=Path, required=True)
    parser.add_argument("--raw", type=Path, required=True)
    parser.add_argument("--archive", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    arguments = parser.parse_args()
    result = audit(arguments.repository.resolve(), arguments.raw.resolve(), arguments.archive.resolve())
    arguments.output.mkdir(parents=True, exist_ok=True)
    (arguments.output / "audit.json").write_text(json.dumps(result, ensure_ascii=False, indent=2, sort_keys=True) + "\n")
    (arguments.output / "README.md").write_text(markdown(result))
    budget = result["budget_assessment"]
    print(json.dumps({"audit": "passed; original study remains failed", "completed_aa_cells": 14,
                      "partial_windows": 696, "ab_cells": 0, "source_files_per_arm": {k: v["source_files_verified"] for k, v in result["products"].items()},
                      "projected_total_seconds": budget["inferred_12_pair_panel_plus_fixed_seconds"],
                      "total_budget_margin_ratio": budget["new_total_budget_over_inferred_complete_duration"],
                      "output": str(arguments.output)}))


if __name__ == "__main__":
    main()
