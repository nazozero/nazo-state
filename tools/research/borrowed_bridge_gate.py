#!/usr/bin/env python3
"""Paired, debug-only borrowed bridge correctness gate. Explicit tests; no benchmarks.

This driver must be identical for both frozen source arms. It never selects a
test by substring and never runs an unfiltered library test binary.
"""
from __future__ import annotations

import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import signal
import subprocess
import sys
import time
import traceback

CONFIGS = {
    "without-search-core": ["fixed-clock", "json", "key-watch", "persistence", "probabilistic", "replication", "timeseries", "vector"],
    "full-core": ["fixed-clock", "json", "key-watch", "persistence", "probabilistic", "replication", "search", "timeseries", "vector"],
}
ORACLE_PREFIX = "byte_memory::table::memory_tests::"
COMMON_ORACLES = [ORACLE_PREFIX + name for name in [
    "publication_accounting_matches_physical_tables_after_guard_exits",
    "publication_accounting_covers_exclusive_restore_and_rejection",
    "publication_accounting_records_and_bounds_owner_layout",
]]
COMMON_LIB = COMMON_ORACLES + [ORACLE_PREFIX + name for name in [
    "owned_capacity_and_payload_follow_layouts_growth_expiry_and_reclaim",
    "access_words_survive_rehash_layout_moves_and_respect_lrm_and_no_touch",
    "deferred_purge_runs_after_transaction_guards_and_sampling_keeps_metadata",
]] + [
    "byte_memory::transaction::publication_tests::snapshot_publication_is_atomic_even_for_empty_replacements",
    "durable::tests::publication_hook_follows_wal_success_and_is_not_called_after_write_failure",
    "durable::tests::rejected_wal_keeps_the_original_field_and_conditional_take_value",
    "durable::renewal_tests::renew_after_expiry_replays_real_fields_across_a_checkpoint_and_torn_tail",
    "durable::renewal_tests::renewal_reconstructs_resized_suffix_across_expired_images",
    "native::tests::byte_strings_are_disjoint_from_every_collection_tag",
    "native::tests::packed_types_and_string_escapes_survive_wal_and_checkpoint",
    "byte_memory::tests::owned_growth_slack_and_borrowed_update_preserve_exact_state",
    "byte_memory::tests::conditional_byte_changes_keep_expiry_and_publish_only_after_callback",
    "byte_memory::tests::borrowed_overwrites_reuse_capacity_at_both_ends_of_a_size_cycle",
]
ACTIVE_SEARCH = ["native::search::order::tests::" + name for name in [
    "raw_metadata_keep_and_rejected_callbacks_do_not_publish_a_new_generation",
    "permanent_puts_and_bulk_replacements_commit_document_metadata",
    "scope_source_edits_extend_the_same_atomic_write_set",
    "database_exchange_preserves_document_ids_without_reindexing",
    "protected_object_transfers_keep_both_postings_and_explicit_metadata",
    "typed_json_keeps_wide_index_values_and_short_container_rendering_after_reopen",
    "transaction_patch_updates_document_projections_and_type_transitions",
]]
INTEGRATIONS = {
    "byte_memory": [
        "arbitrary_bytes_and_ttl_survive_every_representation_transition",
        "duplicates_cross_layout_atomicity_and_callback_unwind",
        "size_classes_and_recycled_deadlines_keep_distinct_binary_keys_independent",
        "heap_replacement_exposes_only_initialized_value_and_preserves_the_new_deadline",
        "runtime_key_transaction_checks_shape_and_preserves_caller_order",
    ],
    "persistence": [
        "typed_transactions_and_consumption_survive_reopening",
        "expired_overwrite_never_revives_previous_value",
        "checkpoint_preserves_live_state_and_supports_subsequent_writes",
        "checkpoint_failure_poisoning_is_visible_to_every_api",
        "consumed_expired_and_duplicate_tokens_preserve_the_receipt",
        "concurrent_redemptions_build_one_receipt",
    ],
    "byte_reopen": [
        "write_checkpoint_sync_append_write_reopen",
        "malformed_complete_frames_fail_closed_and_torn_tail_is_atomic",
        "byte_window_edges_and_repeated_keys_preserve_order_and_deadlines",
        "owned_replacement_transfers_the_previous_value_and_survives_checkpoint",
        "owned_bytes_follow_the_recorded_extent_format_after_reopen",
        "checkpoint_counts_live_rows_across_a_varint_boundary_and_reopens_after_an_append",
        "small_returned_predecessors_release_large_keys_across_reopen",
        "foreign_nanosecond_wal_requires_exact_field_witness_and_survives_checkpoint",
        "wal_timestamp_range_rejects_unreadable_deadlines_before_publication",
    ],
}
BASE_DEPS = {"crc32fast", "postcard", "serde", "serde_json", "nazo_linux_io"}
SEARCH_DEPS = {"arc_swap", "rphonetic", "fst", "geo", "rstar", "geographiclib_rs"}
JSON_DEPS = {"serde_json_path", "half", "ciborium", "bson", "ryu", "regex"}
LAYOUT_FIELDS = {"table_lock", "previous_table_lock", "table_lock_align", "shard", "previous_shard", "shard_align", "store", "store_align", "one_shard_owned", "many_shards_owned"}
SUMMARY = re.compile(r"^test result: (ok|FAILED)\. (\d+) passed; (\d+) failed; (\d+) ignored; (\d+) measured; (\d+) filtered out;.*$", re.M)
SOURCE_DELTA = {"src/native/search/order.rs", "docs/convergence/source-manifest.json"}
COMMON_TEST_PATHS = {
    "src/byte_memory/table/memory_tests.rs",
    "src/byte_memory/tests.rs",
    "src/byte_memory/transaction.rs",
    "src/native/tests.rs",
    "src/native/search/order/tests.rs",
    "src/durable.rs",
    "src/durable/renewal_tests.rs",
    "tests/byte_memory.rs",
    "tests/persistence.rs",
    "tests/byte_reopen.rs",
    "examples/consume_once/redeem.rs",
}
TARGET = "x86_64-unknown-linux-gnu"


def require(condition, message):
    if not condition:
        raise ValueError(message)


def digest(path):
    h = hashlib.sha256()
    with Path(path).open("rb") as stream:
        for chunk in iter(lambda: stream.read(1024 * 1024), b""):
            h.update(chunk)
    return h.hexdigest()


def write_json(path, value):
    Path(path).write_text(json.dumps(value, indent=2, sort_keys=True) + "\n")


def text_command(args, cwd=None):
    return subprocess.check_output(args, cwd=cwd, text=True, stderr=subprocess.STDOUT).strip()


def pair_file(path):
    pair = json.loads(Path(path).read_text())
    require(pair.get("schema") == 1, "unsupported pair schema")
    require(pair.get("repository") == "nazozero/nazo-state", "unexpected repository")
    require(pair.get("toolchain") == "1.100.0", "pin the reviewed Rust 1.100.0 toolchain")
    require(set(pair["arms"]) == {"parent", "candidate"}, "exactly parent/candidate arms required")
    for arm, sha in pair["arms"].items():
        require(isinstance(sha, str) and re.fullmatch(r"[0-9a-f]{40}", sha), f"fill the real remote {arm} SHA")
    require(pair["arms"]["parent"] != pair["arms"]["candidate"], "pair arms must differ")
    require(set(pair["source_trees"]) == set(pair["arms"]), "each source requires its published tree")
    for tree in pair["source_trees"].values():
        require(isinstance(tree, str) and re.fullmatch(r"[0-9a-f]{40}", tree), "invalid published source tree")
    require(set(pair["common_test_files"]) == COMMON_TEST_PATHS, "unexpected common oracle file set")
    for value in pair["common_test_files"].values():
        require(isinstance(value, str) and re.fullmatch(r"[0-9a-f]{64}", value), "fill the common oracle SHA-256")
    require(pair.get("test_roster_sha256") == hashlib.sha256(roster_text().encode()).hexdigest(), "test roster differs from frozen policy")
    require(Path(__file__).with_name("borrowed_bridge_roster.json").read_text() == roster_text(), "adjacent roster file differs from driver policy")
    return pair


def logged(args, cwd, env, log, timeout):
    started = time.monotonic()
    timed_out = False
    with Path(log).open("w") as stream:
        process = subprocess.Popen(args, cwd=cwd, env=env, stdout=stream, stderr=subprocess.STDOUT, start_new_session=True)
        try:
            code = process.wait(timeout=timeout)
        except subprocess.TimeoutExpired:
            timed_out = True
            os.killpg(process.pid, signal.SIGTERM)
            try:
                code = process.wait(timeout=10)
            except subprocess.TimeoutExpired:
                os.killpg(process.pid, signal.SIGKILL)
                code = process.wait()
    return {"command": [str(arg) for arg in args], "exit_code": code, "timed_out": timed_out, "seconds": time.monotonic() - started, "log": Path(log).name, "log_sha256": digest(log)}


def test_policy(configuration):
    return {"nazo_state": COMMON_LIB + (ACTIVE_SEARCH if configuration == "full-core" else []), **INTEGRATIONS}


def roster_text():
    policy = {"configurations": CONFIGS, "selected_tests": {config: test_policy(config) for config in CONFIGS}}
    return json.dumps(policy, indent=2, sort_keys=True) + "\n"


def artifacts(log, features, target_dir):
    found, all_executables, core_features, compiled, serde_json_features = {}, [], [], set(), []
    core_profiles, host_libraries = [], set()
    with Path(log).open() as stream:
        for line in stream:
            try:
                item = json.loads(line)
            except json.JSONDecodeError:
                continue
            if item.get("reason") != "compiler-artifact":
                continue
            target = item["target"]
            name = target["name"]
            is_target = any(Path(filename).resolve().is_relative_to(target_dir / TARGET) for filename in item.get("filenames", []))
            if "lib" in target["kind"] and not is_target:
                host_libraries.add(name)
            if "lib" in target["kind"] and is_target:
                compiled.add(name)
                if name == "nazo_state":
                    core_features.append(sorted(item["features"]))
                    core_profiles.append(item["profile"])
                    require(item["profile"]["debug_assertions"] and str(item["profile"]["opt_level"]) == "0", "core dependency is not a debug build")
                if name == "serde_json":
                    serde_json_features.append(sorted(item["features"]))
            if not item.get("executable"):
                continue
            record = {key: item[key] for key in ["package_id", "features", "profile", "executable", "fresh"]}
            record["target"] = target
            all_executables.append(record)
            is_core_test = name == "nazo_state" and "lib" in target["kind"]
            is_integration = name in INTEGRATIONS and "test" in target["kind"]
            require(is_core_test or is_integration, f"unexpected executable target: {name}")
            require(item["profile"]["test"] and item["profile"]["debug_assertions"] and str(item["profile"]["opt_level"]) == "0", f"non-debug test profile: {name}")
            require(sorted(item["features"]) == sorted(features), f"wrong executable features: {name}: {item['features']}")
            executable = Path(item["executable"]).resolve()
            require(executable.is_relative_to(target_dir / TARGET) and executable.is_file(), f"artifact outside this arm/config target: {executable}")
            require(name not in found, f"duplicate executable target: {name}")
            record["sha256"] = digest(executable)
            record["bytes"] = executable.stat().st_size
            found[name] = record
    require(core_features and all(value == sorted(features) for value in core_features), f"actual core feature mismatch: {core_features}")
    require(set(found) == {"nazo_state", *INTEGRATIONS}, f"missing executable targets: {sorted(found)}")
    required = BASE_DEPS | (SEARCH_DEPS if "search" in features else set()) | (JSON_DEPS if "json" in features else set())
    require(required <= compiled, f"missing actual dependency artifacts: {sorted(required - compiled)}")
    require("search" in features or not (SEARCH_DEPS & compiled), "no-Search core unexpectedly compiled Search dependencies")
    require(serde_json_features and all(("preserve_order" in value) == ("json" in features) for value in serde_json_features), "serde_json dependency feature closure mismatch")
    return found, {"all_executable_artifacts": all_executables, "core_features": core_features, "core_profiles": core_profiles, "compiled_library_targets": sorted(compiled), "compiled_host_library_targets": sorted(host_libraries), "serde_json_features": serde_json_features}


def run_gate(args):
    pair = pair_file(args.pair)
    repo, out = Path(args.repo).resolve(), Path(args.output).resolve()
    target_dir = out.parent / (out.name + "-target")
    runtime_dir = out.parent / (out.name + "-runtime")
    require(not out.is_relative_to(repo) and not target_dir.is_relative_to(repo), "place evidence and builds outside the source checkout")
    require(not out.exists() or not any(out.iterdir()), "use a fresh evidence directory")
    require(not target_dir.exists(), "use a fresh isolated target directory")
    out.mkdir(parents=True, exist_ok=True)
    runtime_dir.mkdir(parents=True, exist_ok=False)
    features = CONFIGS[args.configuration]
    policy = test_policy(args.configuration)
    receipt = {"schema": 1, "arm": args.arm, "configuration": args.configuration, "source_sha": pair["arms"][args.arm], "pair_sha256": digest(args.pair), "test_roster_sha256": pair["test_roster_sha256"], "driver_sha256": digest(__file__), "requested_core_features": features, "selected_tests": policy, "expected_test_count": sum(map(len, policy.values())), "test_results": [], "binary_listings": {}, "layout": None, "pass": False}
    try:
        require(sys.platform == "linux", "this gate records Linux x86_64 semantics")
        actual = text_command(["git", "rev-parse", "HEAD"], repo)
        require(actual == receipt["source_sha"], f"wrong source checkout: {actual}")
        require(not text_command(["git", "status", "--porcelain", "--untracked-files=no"], repo), "tracked source changes before build")
        receipt["source_tree"] = text_command(["git", "rev-parse", "HEAD^{tree}"], repo)
        require(receipt["source_tree"] == pair["source_trees"][args.arm], "source tree differs from the published product")
        receipt["common_test_files"] = {name: digest(repo / name) for name in pair["common_test_files"]}
        require(receipt["common_test_files"] == pair["common_test_files"], "common oracle bytes differ from frozen pair")
        if args.arm == "candidate":
            require(text_command(["git", "rev-parse", "HEAD^"], repo) == pair["arms"]["parent"], "candidate must be the immediate child of the common oracle parent")
            changed = text_command(["git", "diff", "--name-only", "--no-renames", "HEAD^", "HEAD"], repo).splitlines()
            require("src/native/search/order.rs" in changed and set(changed) <= SOURCE_DELTA, f"unisolated candidate delta: {changed}")
            receipt["candidate_changed_files"] = changed
        env = dict(os.environ)
        for key in ["RUSTFLAGS", "CARGO_ENCODED_RUSTFLAGS", "RUSTC_BOOTSTRAP"]:
            require(not env.get(key), f"unexpected compiler override: {key}")
        env.update(CARGO_TARGET_DIR=str(target_dir), CARGO_INCREMENTAL="0", CARGO_TERM_COLOR="never", TMPDIR=str(runtime_dir), NAZO_TEST_DIRECTORY=str(runtime_dir))
        toolchain = "+" + pair["toolchain"]
        receipt["rustc"] = text_command(["rustc", toolchain, "-vV"], repo)
        receipt["cargo"] = text_command(["cargo", toolchain, "--version"], repo)
        require("release: 1.100.0\n" in receipt["rustc"] + "\n", "unexpected compiler release")
        require(f"host: {TARGET}\n" in receipt["rustc"] + "\n", "unexpected compiler host")
        command = ["cargo", toolchain, "test", "-p", "nazo-state", "--no-default-features", "--features", ",".join(features), "--locked", "--target", TARGET, "--lib"]
        for name in INTEGRATIONS:
            command += ["--test", name]
        command += ["--no-run", "--message-format=json", "--jobs", str(args.jobs), "--config", "profile.dev.debug=0", "--config", "profile.dev.opt-level=0", "--config", "profile.dev.debug-assertions=true", "--config", "profile.test.debug=0", "--config", "profile.test.opt-level=0", "--config", "profile.test.debug-assertions=true"]
        print(f"Compiling {args.arm}/{args.configuration} at {actual}", flush=True)
        receipt["build"] = logged(command, repo, env, out / "build.jsonl", args.build_timeout)
        require(receipt["build"]["exit_code"] == 0 and not receipt["build"]["timed_out"], "build failed; see build.jsonl")
        binaries, receipt["artifact_audit"] = artifacts(out / "build.jsonl", features, target_dir)
        write_json(out / "artifacts.json", binaries)
        ordinal = 0
        for target, names in policy.items():
            executable = binaries[target]["executable"]
            listed = logged([executable, "--list", "--format", "terse"], repo, env, out / f"list-{target}.log", 30)
            require(listed["exit_code"] == 0 and not listed["timed_out"], f"test listing failed: {target}")
            text = (out / listed["log"]).read_text()
            available = re.findall(r"^(.+): test$", text, re.M)
            require(len(available) == len(set(available)) and set(names) <= set(available), f"missing/duplicate exact test names in {target}")
            if target in INTEGRATIONS:
                require(set(available) == set(names), f"integration inventory changed: {target}")
            receipt["binary_listings"][target] = {"all_names": available, "all_count": len(available), "selected_names": names, "selected_count": len(names), "listing": listed, "binary_sha256": binaries[target]["sha256"]}
            for name in names:
                ordinal += 1
                log = out / f"test-{ordinal:03d}.log"
                observed = logged([executable, "--exact", name, "--format", "pretty", "--show-output", "--test-threads=1", "--color", "never"], repo, env, log, args.test_timeout)
                text = log.read_text()
                summaries = SUMMARY.findall(text)
                ok_line = re.findall(r"^test " + re.escape(name) + r" \.\.\. ok$", text, re.M)
                observed.update(target=target, name=name, summary=summaries)
                observed["pass"] = observed["exit_code"] == 0 and not observed["timed_out"] and len(ok_line) == 1 and len(summaries) == 1 and summaries[0][:5] == ("ok", "1", "0", "0", "0") and int(summaries[0][5]) == len(available) - 1
                receipt["test_results"].append(observed)
                if name == COMMON_ORACLES[2]:
                    layouts = re.findall(r"^ACCOUNTING_LAYOUT (\{[^\n]*\})$", text, re.M)
                    if len(layouts) == 1:
                        receipt["layout"] = json.loads(layouts[0])
                print(f"{args.arm}/{args.configuration} {ordinal}/{receipt['expected_test_count']} {name}: {'PASS' if observed['pass'] else 'FAIL'}", flush=True)
                write_json(out / "receipt.json", receipt)
        require(len(receipt["test_results"]) == receipt["expected_test_count"] and all(row["pass"] for row in receipt["test_results"]), "an exact test failed, timed out, was ignored, or ran zero/unexpected tests")
        require(receipt["layout"] and set(receipt["layout"]) == LAYOUT_FIELDS and all(isinstance(value, int) and not isinstance(value, bool) and value >= 0 for value in receipt["layout"].values()), "missing or invalid exact layout output")
        require(all(sum(row["name"] == name and row["pass"] for row in receipt["test_results"]) == 1 for name in COMMON_ORACLES), "common oracle exact count differs from one")
        require(not text_command(["git", "status", "--porcelain", "--untracked-files=no"], repo), "tracked source changed during gate")
        receipt["pass"] = True
    except Exception as error:
        receipt["error"] = str(error)
        receipt["traceback"] = traceback.format_exc()
    finally:
        write_json(out / "receipt.json", receipt)
    return 0 if receipt["pass"] else 1


def compare_gate(args):
    pair = pair_file(args.pair)
    paths = list(Path(args.receipts).glob("**/receipt.json"))
    rows = [json.loads(path.read_text()) for path in paths]
    expected = {(arm, config) for arm in pair["arms"] for config in CONFIGS}
    require(len(rows) == 4 and {(row["arm"], row["configuration"]) for row in rows} == expected, "need exactly four unique completed arm/config receipts")
    require(len({row["driver_sha256"] for row in rows}) == 1, "driver differs between arms")
    require(all(row["pair_sha256"] == digest(args.pair) and row["source_sha"] == pair["arms"][row["arm"]] and row["pass"] for row in rows), "source/pair mismatch or incomplete/failed arm")
    report = {"schema": 1, "pair": pair, "pass": True, "debug_only": True, "performance_measured": False, "configurations": {}}
    for config in CONFIGS:
        arms = {row["arm"]: row for row in rows if row["configuration"] == config}
        parent, candidate = arms["parent"], arms["candidate"]
        require(parent["common_test_files"] == candidate["common_test_files"] == pair["common_test_files"], "common oracle differs")
        require(parent["selected_tests"] == candidate["selected_tests"] == test_policy(config), "selected test policy differs")
        require(parent["rustc"] == candidate["rustc"] and parent["cargo"] == candidate["cargo"], "compiler differs")
        require(parent["requested_core_features"] == candidate["requested_core_features"] == CONFIGS[config], "core features differ")
        require(all(parent["binary_listings"][target]["all_names"] == candidate["binary_listings"][target]["all_names"] for target in test_policy(config)), "compiled test inventory differs between arms")
        count = sum(map(len, test_policy(config).values()))
        require(all(row["expected_test_count"] == len(row["test_results"]) == count and all(test["pass"] for test in row["test_results"]) for row in arms.values()), "inexact pass count")
        report["configurations"][config] = {"passed_per_arm": count, "common_oracles_per_arm": len(COMMON_ORACLES), "features": CONFIGS[config], "parent_layout": parent["layout"], "candidate_layout": candidate["layout"], "layout_delta": {field: candidate["layout"][field] - parent["layout"][field] for field in sorted(LAYOUT_FIELDS)}}
    write_json(args.output, report)
    print(json.dumps({"passed": True, "cases": 4, "test_invocations": sum(row["expected_test_count"] for row in rows), "report": args.output}))
    return 0


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="command", required=True)
    resolve = sub.add_parser("resolve")
    resolve.add_argument("--pair", required=True)
    resolve.add_argument("--arm", choices=["parent", "candidate"], required=True)
    run = sub.add_parser("run")
    for name in ["pair", "repo", "output"]:
        run.add_argument("--" + name, required=True)
    run.add_argument("--arm", choices=["parent", "candidate"], required=True)
    run.add_argument("--configuration", choices=CONFIGS, required=True)
    run.add_argument("--jobs", type=int, default=2)
    run.add_argument("--build-timeout", type=int, default=1800)
    run.add_argument("--test-timeout", type=int, default=180)
    compare = sub.add_parser("compare")
    for name in ["pair", "receipts", "output"]:
        compare.add_argument("--" + name, required=True)
    args = parser.parse_args()
    if args.command == "resolve":
        print("sha=" + pair_file(args.pair)["arms"][args.arm])
        return 0
    if args.command == "run":
        require(args.jobs > 0 and args.build_timeout > 0 and args.test_timeout > 0, "positive resource limits required")
        return run_gate(args)
    try:
        return compare_gate(args)
    except Exception as error:
        write_json(args.output, {"schema": 1, "pass": False, "error": str(error), "traceback": traceback.format_exc(), "debug_only": True, "performance_measured": False})
        raise


if __name__ == "__main__":
    try:
        raise SystemExit(main())
    except (ValueError, KeyError, OSError, subprocess.SubprocessError) as error:
        print(f"borrowed bridge gate: {error}", file=sys.stderr)
        raise SystemExit(1)
