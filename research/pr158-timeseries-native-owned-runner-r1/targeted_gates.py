#!/usr/bin/env python3
"""Exact existing common/private Rust gates; captures actual stdout, not a CI badge."""
from __future__ import annotations

import argparse
import json
from pathlib import Path
import re
import signal
import shutil
import subprocess
import sys
import time

import run as normal
from owned import require, run_owned, save


HERE = Path(__file__).resolve().parent
COMMON = [
    "protocol::timeseries_native::native_fanout_matches_embedded_queries_in_both_protocols_and_logical_databases",
    "protocol::timeseries_native::native_fanout_preserves_acknowledged_open_context_after_write_and_sync_reopen",
    "protocol::timeseries_native::native_local_read_sees_staged_rows_without_enabling_distributed_exec",
]
ABSENT = "protocol::timeseries_capability::timeseries_disabled_private_peer_marker_is_terminal_directly_and_in_multi"
NATIVE = [
    "native_sample_blocks_preserve_all_timestamp_and_float_bits",
    "native_decoder_rejects_wrong_versions_shapes_and_truncated_blocks",
    "native_latest_keeps_retired_contributions_that_both_dumps_omit",
    "native_envelope_inherits_command_and_key_permissions_without_source_grants",
    "legacy_lua_rejects_the_native_shard_envelope_in_script_context",
    "native_unknown_protocol_version_replies_explicitly_directly_and_in_exec",
    "nested_deadlines_never_extend_an_arrival_budget",
    "local_queries_keep_the_logical_database_and_exact_filter_syntax",
]
TRANSPORT = [
    "native_transport_unknown_and_version_fallback_use_fresh_selected_connections",
    "native_transport_disabled_and_execution_errors_never_retry_legacy",
    "native_transport_select_error_cannot_fall_back_to_database_zero",
    "native_transport_fallback_spends_the_original_absolute_deadline",
]
QUERY = [
    "native_count_trimming_matches_the_original_alignment_oracle",
    "native_count_releases_discarded_storage_before_retained_hit_accounting",
]
TRANSACTION = "transaction::native_shard_tests::native_shard_queue_keeps_an_absolute_deadline_without_growing_the_key_plan"


def groups(arm, kind):
    result = []
    for name in ([ABSENT] if kind == "minimal" else COMMON):
        result.append(dict(name=name, selector=["--test", "tcp"], exact=True,
                           tests=[name], expected="FAILED" if arm == "parent" else "ok"))
    if arm == "candidate" and kind != "minimal":
        names = ["timeseries_cluster::native::tests::" + name for name in NATIVE
                 if kind == "full" or name != "legacy_lua_rejects_the_native_shard_envelope_in_script_context"]
        names += ["timeseries_cluster::native::tests::transport::" + name for name in TRANSPORT]
        result.append(dict(name="timeseries_cluster::native::tests::", selector=["--lib"],
                           exact=False, tests=names, expected="ok"))
        result.append(dict(name="commands::timeseries::query::native_tests::", selector=["--lib"],
                           exact=False, tests=["commands::timeseries::query::native_tests::" + name for name in QUERY],
                           expected="ok"))
        result.append(dict(name=TRANSACTION, selector=["--lib"], exact=True, tests=[TRANSACTION], expected="ok"))
    return result


def internal(spec_path):
    """Cargo inherits this probe's PG; it never starts a nested session."""
    spec = json.loads(spec_path.read_text())
    output = spec_path.parent
    record = dict(command=spec["command"], started_unix=time.time(), pid=None, waited=False,
                  returncode=None, signals=[], exception=None, exact_roster_valid=False)
    child = None
    try:
        with (output / "cargo.stdout.log").open("xb") as stdout, (output / "cargo.stderr.log").open("xb") as stderr:
            try:
                child = subprocess.Popen(spec["command"], cwd=spec["cwd"], stdin=subprocess.DEVNULL,
                                         stdout=stdout, stderr=stderr, start_new_session=False)
                record["pid"] = child.pid
                save(output / "case-execution.json", record)
                child.wait()
            finally:
                if child is not None:
                    # Only signal an unreaped owned child PID. The unchanged
                    # outer supervisor owns and verifies the entire PG.
                    if child.poll() is None:
                        record["signals"].append("SIGTERM")
                        try:
                            child.terminate()
                        except ProcessLookupError:
                            pass
                        try:
                            child.wait(timeout=30)
                        except subprocess.TimeoutExpired:
                            if child.poll() is None:
                                record["signals"].append("SIGKILL")
                                try:
                                    child.kill()
                                except ProcessLookupError:
                                    pass
                            child.wait(timeout=5)
                    if child.poll() is not None:
                        child.wait()
                        record["waited"] = True
                    record["returncode"] = child.returncode
        text = (output / "cargo.stdout.log").read_text()
        actual = re.findall(r"^test (\S+) \.\.\. (ok|FAILED|ignored)$", text, flags=re.MULTILINE)
        wanted = [(name, spec["expected"]) for name in spec["tests"]]
        require(len(actual) == len(set(name for name, _ in actual)) and sorted(actual) == sorted(wanted),
                "actual libtest roster/status differs; compile failure cannot satisfy expected red")
        summaries = re.findall(
            r"^test result: (ok|FAILED)\. (\d+) passed; (\d+) failed; (\d+) ignored; (\d+) measured; (\d+) filtered out;",
            text, flags=re.MULTILINE)
        require(len(summaries) == 1, "missing or duplicate actual libtest summary")
        state, passed, failed, ignored, measured, filtered = summaries[0]
        count = len(wanted)
        require((state, int(passed), int(failed), int(ignored), int(measured)) ==
                (("ok", count, 0, 0, 0) if spec["expected"] == "ok" else ("FAILED", 0, count, 0, 0)),
                "actual libtest count mismatch")
        require(record["returncode"] == (0 if spec["expected"] == "ok" else 101)
                and not record["signals"] and record["waited"], "Cargo exit/cleanup mismatch")
        record.update(exact_roster_valid=True, tests=actual, summary=summaries[0],
                      expected_negative=spec["expected"] == "FAILED")
    except BaseException as error:
        record["exception"] = dict(type=type(error).__name__, message=str(error))
        raise
    finally:
        record["finished_unix"] = time.time()
        for name in ("cargo.stdout.log", "cargo.stderr.log"):
            if (output / name).exists() and record["waited"]:
                record[name] = dict(bytes=(output / name).stat().st_size, sha256=normal.digest(output / name))
        save(output / "case-execution.json", record)


def main():
    def interrupted(_signal, _frame):
        raise KeyboardInterrupt("targeted gate received termination")
    signal.signal(signal.SIGTERM, interrupted)
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--internal-case", type=Path)
    parser.add_argument("--arm", choices=tuple(normal.SOURCES))
    parser.add_argument("--kind", choices=("full", "timeseries", "minimal"))
    parser.add_argument("--repo", type=Path)
    parser.add_argument("--target", type=Path)
    parser.add_argument("--output", type=Path)
    parser.add_argument("--execute", action="store_true")
    args = parser.parse_args()
    if args.internal_case is not None:
        internal(args.internal_case.resolve())
        return 0
    require(args.execute and all((args.arm, args.kind, args.repo, args.target, args.output)),
            "arm/kind/repo/target/output and --execute are required")
    repo, target, output = (path.resolve() for path in (args.repo, args.target, args.output))
    require(not target.exists() and not output.exists()
            and not target.is_relative_to(repo) and not output.is_relative_to(repo)
            and not target.is_relative_to(output) and not output.is_relative_to(target),
            "gate target/output must be fresh, disjoint and outside source")
    source = normal.SOURCES[args.arm]
    require(normal.git(repo, "rev-parse", "HEAD") == source["source"]
            and normal.git(repo, "rev-parse", "HEAD^{tree}") == source["tree"]
            and not normal.git(repo, "status", "--porcelain", "--untracked-files=normal"),
            "fixed gate source mismatch")
    pins = json.loads((HERE / "native-source-pins.json").read_text())
    require(pins["sources"] == normal.SOURCES, "gate source manifest mismatch")
    for path, expected in pins["helper_files"].items():
        require(normal.digest(HERE / path) == expected, f"helper source changed: {path}")
    for path, expected in pins["product_files"][args.arm].items():
        require(normal.digest(repo / path) == expected, f"product source changed: {path}")
    target.mkdir(parents=True)
    output.mkdir(parents=True)
    selected = groups(args.arm, args.kind)
    receipt = dict(schema="timeseries-native-targeted-rust-gates/v1", arm=args.arm, kind=args.kind,
                   **source, complete=False, stages=[], planned=selected, product_pass=False,
                   no_normal_dependency_absence_inferred_from_tests=True)
    checkpoint = lambda: save(output / "execution.json", receipt)
    checkpoint()
    try:
        prefix, environment = normal.environment(target)
        features = (["--no-default-features"] if args.kind == "minimal"
                    else normal.FEATURES[args.kind]["arguments"])
        receipt["environment"] = environment
        for index, group in enumerate(selected):
            stage = output / str(index)
            stage.mkdir()
            command = prefix + ["cargo", "+1.100.0", "test", "--manifest-path", str(repo / "Cargo.toml"),
                                "-p", "nazo-state-server", *group["selector"], *features,
                                "--locked", group["name"], "--", "--show-output", "--test-threads=1"]
            if group["exact"]:
                command.append("--exact")
            spec = dict(command=command, cwd=str(repo), expected=group["expected"], tests=group["tests"])
            save(stage / "case-spec.json", spec)
            entry = dict(name=group["name"])
            receipt["stages"].append(entry)
            run_owned([sys.executable, "-B", str(HERE / "targeted_gates.py"),
                       "--internal-case", str(stage / "case-spec.json")],
                      repo, stage, checkpoint, entry, time.monotonic() + 1800)
            entry["result"] = json.loads((stage / "case-execution.json").read_text())
            require(entry["result"]["exact_roster_valid"], "internal gate did not verify actual tests")
            checkpoint()
        require(normal.git(repo, "rev-parse", "HEAD") == source["source"]
                and not normal.git(repo, "status", "--porcelain", "--untracked-files=normal"),
                "source changed during targeted gate")
        receipt["complete"] = True
        receipt["product_pass"] = args.arm == "candidate"
        receipt["expected_negative"] = args.arm == "parent"
    except BaseException as error:
        receipt["error"] = dict(type=type(error).__name__, message=str(error))
        raise
    finally:
        receipt["all_owned_stages_quiescent"] = all(stage.get("runner", {}).get("quiescent") is True
                                                   for stage in receipt["stages"])
        receipt["archive_policy"] = ("quiescent-raw-and-receipts" if receipt["all_owned_stages_quiescent"]
                                      else "receipt-only-cleanup-unproven")
        checkpoint()
        public = output.parent / (output.name + "-public")
        public.mkdir(exist_ok=False)
        if receipt["all_owned_stages_quiescent"]:
            inventory = {}
            for path in sorted(output.rglob("*")):
                require(not path.is_symlink(), "gate evidence contains a symlink")
                if path.is_file():
                    relative = path.relative_to(output)
                    destination = public / relative
                    destination.parent.mkdir(parents=True, exist_ok=True)
                    shutil.copyfile(path, destination)
                    inventory[str(relative)] = dict(bytes=destination.stat().st_size,
                                                    sha256=normal.digest(destination))
            save(public / "inventory.json", dict(files=inventory, all_owned_stages_quiescent=True))
        else:
            shutil.copyfile(output / "execution.json", public / "execution.json")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
