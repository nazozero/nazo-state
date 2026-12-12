#!/usr/bin/env python3
"""Fixed native-protocol arm; unchanged 204 peer probes and fresh normal closures."""
from __future__ import annotations

import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil
import signal
import subprocess
import sys
import time

from owned import require, run_owned, save
from cargo_messages import parse_cargo_output


HERE = Path(__file__).resolve().parent
SOURCES = {
    "parent": {"source": "a8d805bbbefb64f2ea505d516b793ec27530c972",
               "tree": "f11c468f04edb6e23e6e7f0fef5f3949a4bb9884"},
    "candidate": {"source": "27a7c8095e23afb18d01602b10d4157ffda91508",
                  "tree": "f9effa4e26807f619ad2f6448e315053c9d610b2"},
}
LUA_TARGETS = {"omnilua", "nazo_lua_libraries", "lua_parse", "lua_gc", "lua_types",
               "lua_vm", "lua_stdlib", "lua_lex", "lua_code"}
FEATURES = {
    "full": {
        "service": ["cluster", "default", "json", "lua", "probabilistic", "replication", "search", "sentinel", "timeseries", "vector"],
        "core": ["fixed-clock", "json", "key-watch", "persistence", "probabilistic", "replication", "search", "timeseries", "vector"],
        "arguments": [],
    },
    "timeseries": {
        "service": ["timeseries"],
        "core": ["fixed-clock", "key-watch", "persistence", "timeseries"],
        "arguments": ["--no-default-features", "--features", "timeseries"],
    },
}


def digest(path):
    h = hashlib.sha256()
    with Path(path).open("rb") as stream:
        for block in iter(lambda: stream.read(1024 * 1024), b""):
            h.update(block)
    return h.hexdigest()


def git(repo, *args):
    return subprocess.check_output(["git", "-C", str(repo), *args], text=True).strip()


def environment(target):
    # env execs Cargo in the owned leader PID; no shell or nested session.
    removed = sorted(name for name in os.environ if name.startswith(("CARGO_PROFILE_", "CARGO_TARGET_")) or name in {
        "RUSTFLAGS", "CARGO_ENCODED_RUSTFLAGS", "RUSTC_WRAPPER", "RUSTC_WORKSPACE_WRAPPER",
        "RUSTC", "RUSTDOC", "CARGO", "RUSTUP_TOOLCHAIN", "CARGO_BUILD_TARGET", "CARGO_BUILD_RUSTFLAGS",
    })
    values = {
        "CARGO_BUILD_JOBS": "2", "CARGO_INCREMENTAL": "0", "CARGO_TARGET_DIR": str(target),
        "CARGO_TERM_COLOR": "never", "RUST_BACKTRACE": "1",
        "CARGO_PROFILE_DEV_OPT_LEVEL": "0", "CARGO_PROFILE_DEV_DEBUG": "0",
        "CARGO_PROFILE_DEV_LTO": "off", "CARGO_PROFILE_DEV_CODEGEN_UNITS": "256",
        "CARGO_PROFILE_DEV_DEBUG_ASSERTIONS": "true", "CARGO_PROFILE_DEV_OVERFLOW_CHECKS": "true",
    }
    prefix = ["env"]
    for name in removed:
        prefix += ["-u", name]
    prefix += [f"{name}={value}" for name, value in sorted(values.items())]
    return prefix, dict(removed_names=removed, set=values)


def normal_closure(repo, target, stage, kind):
    log = stage / "runner.stdout.log"
    messages, annotations = parse_cargo_output(log.read_text())
    save(stage / "cargo-stdout-classification.json", dict(verbose_build_script_lines=annotations,
         message_count=len(messages), raw_stdout_sha256=digest(log)))
    require([row.get("success") for row in messages if row.get("reason") == "build-finished"] == [True],
            "normal Cargo build-finished missing or unsuccessful")
    artifacts = [row for row in messages if row.get("reason") == "compiler-artifact"]
    require(artifacts, "normal compiler artifacts missing")
    require(all(not row["profile"]["test"] for row in artifacts), "test artifact contaminated a normal closure")
    names = {row["target"]["name"] for row in artifacts}
    if kind == "timeseries":
        require(names.isdisjoint(LUA_TARGETS), "normal TimeSeries-only build contains a Lua target")
    else:
        require({"omnilua", "nazo_lua_libraries"} <= names, "full control lacks actual Lua dependencies")
    selected = {}
    declarations = (
        ("core", "nazo_state", "lib", repo / "Cargo.toml", repo / "src/lib.rs", FEATURES[kind]["core"]),
        ("service_lib", "nazo_state_server", "lib", repo / "crates/nazo-state-server/Cargo.toml",
         repo / "crates/nazo-state-server/src/lib.rs", FEATURES[kind]["service"]),
        ("service_bin", "nazo-state-server", "bin", repo / "crates/nazo-state-server/Cargo.toml",
         repo / "crates/nazo-state-server/src/main.rs", FEATURES[kind]["service"]),
    )
    for label, name, crate_kind, manifest, source, features in declarations:
        rows = [row for row in artifacts if row["target"]["name"] == name
                and row["target"]["kind"] == [crate_kind]]
        require(len(rows) == 1, f"expected exactly one normal {label} artifact")
        row = rows[0]
        require(Path(row["manifest_path"]).resolve() == manifest and Path(row["target"]["src_path"]).resolve() == source,
                f"normal {label} package/source path mismatch")
        require(row["features"] == features and row["fresh"] is False,
                f"normal {label} actual features or freshness mismatch")
        profile = row["profile"]
        require(str(profile["opt_level"]) == "0" and profile["debuginfo"] == 0
                and profile["debug_assertions"] is True and profile["overflow_checks"] is True
                and profile["test"] is False, f"normal {label} profile mismatch")
        files = []
        for raw in row["filenames"]:
            path = Path(raw).resolve()
            require(path.is_relative_to(target) and path.is_file(), f"artifact outside fresh target: {raw}")
            files.append(dict(path=str(path), bytes=path.stat().st_size, sha256=digest(path)))
        require(files, "normal artifact has no retained identity")
        if crate_kind == "lib":
            require(any(Path(entry["path"]).suffix == ".rlib" for entry in files), "normal rlib missing")
            require(row.get("executable") is None, "library artifact unexpectedly executable")
        else:
            require(row.get("executable") is not None and any(entry["path"] == str(Path(row["executable"]).resolve())
                                                           for entry in files), "normal executable identity missing")
        selected[label] = dict(raw=row, files=files)
    receipt = dict(schema="timeseries-diagnostic-normal-closure/v1", kind=kind,
                   actual_features=FEATURES[kind], normal_targets=sorted(names), artifacts=selected,
                   raw_cargo_stdout_sha256=digest(log), raw_cargo_stderr_sha256=digest(stage / "runner.stderr.log"),
                   raw_compiler_artifact_count=len(artifacts), selected_targets_fresh=True,
                   target_initially_empty=True, dev_test_build_used=False,
                   profile_scope="O0 correctness; CGU256/LTO-off declared in environment and preserved in verbose rustc output; not a timing artifact")
    save(stage / "normal-closure.json", receipt)
    return receipt


def classify(results):
    records = {}
    for kind, directory in results.items():
        summary = json.loads((directory / "results.json").read_text())
        checks = [json.loads(line) for line in (directory / "checks.jsonl").read_text().splitlines()]
        require(summary["execution_complete"] and summary["checks"] == len(checks), "probe incomplete")
        remote = [row for row in checks if row["category"] == "remote-contract"]
        require(len(remote) == 14, "actual two-peer remote query roster must be 7 x 2")
        required = [row for row in checks if row["category"] != "select-characterization"]
        records[kind] = dict(summary=summary, remote=remote,
                             db0_contract_passed=all(row["passed"] for row in required),
                             select_characterization=[row for row in checks if row["category"] == "select-characterization"],
                             failed_checks=[row for row in checks if not row["passed"]])
    full, reduced = records["full"], records["timeseries"]
    controls = full["db0_contract_passed"]
    raw = reduced["remote"]
    exact_negative = all(not row["passed"] and row["lua_dependency_rejection"] for row in raw)
    reduced_nonremote = [row for row in reduced["failed_checks"] if row["category"] not in
                        {"remote-contract", "acl-contract", "select-characterization"}]
    expected_acl = [row for row in reduced["failed_checks"] if row["category"] == "acl-contract"]
    exact_negative = exact_negative and not reduced_nonremote and len(expected_acl) == 1 and expected_acl[0]["lua_dependency_rejection"]
    if controls and exact_negative:
        state, code = "counterexample-observed", 1
    elif controls and reduced["db0_contract_passed"]:
        all_contracts = full["summary"]["product_contract_passed"] and reduced["summary"]["product_contract_passed"]
        state, code = ("lua-dependency-hypothesis-refuted", 0) if all_contracts else (
            "lua-dependency-hypothesis-refuted-with-independent-contract-failure", 1)
    else:
        state, code = "unexpected-result-requires-review", 2
    return dict(state=state, exit_code=code, full_db0_control_passed=controls,
                exact_lua_dependency_counterexample=controls and exact_negative,
                product_contract_passed=all(record["summary"]["product_contract_passed"] for record in records.values()),
                records=records, no_partial_result_accepted=True,
                select_failures_do_not_establish_or_disprove_lua_dependency=True)


def classify_arm(arm, results):
    original = classify(results)
    rows = {}
    for kind, directory in results.items():
        report = json.loads((directory / "results.json").read_text())
        checks = [json.loads(line) for line in (directory / "checks.jsonl").read_text().splitlines()]
        require(len(checks) == report["checks"] == 102 and report["execution_complete"] is True,
                "original 102-check roster incomplete")
        failed = [row for row in checks if not row["passed"]]
        require(report["failed_checks"] == [row["name"] for row in failed],
                "original summary differs from actual failed checks")
        require(report["product_contract_passed"] == (not failed), "baseline product result differs")
        counts = {}
        for row in checks:
            counts[row["category"]] = counts.get(row["category"], 0) + 1
        require(counts == {"fixture": 78, "remote-contract": 14, "context-contract": 1,
                           "acl-contract": 1, "select-characterization": 2, "state-contract": 6},
                "original category/roster changed")
        rows[kind] = failed
    if arm == "parent":
        require(original["state"] == "counterexample-observed"
                and original["exact_lua_dependency_counterexample"] is True,
                "parent differs from the fixed Lua-dependency counterexample")
        require(len(rows["full"]) == 2
                and all(row["category"] == "select-characterization" for row in rows["full"]),
                "parent full failures are not exactly both DB7 characterizations")
        reduced = rows["timeseries"]
        remote = [row for row in reduced if row["category"] == "remote-contract"]
        require(len(reduced) == 17 and len(remote) == 14, "parent reduced failure roster changed")
        require(sum("unknown command '" in row["actual"][1] and "eval_ro" in row["actual"][1].lower()
                    for row in remote) == 2
                and sum(row["actual"] == ["-", "Multi-keys command failed. ERR command not supported in MULTI"]
                        for row in remote) == 12,
                "do not conflate two unknown EVAL_RO and twelve queued-command failures")
        require(sum(row["category"] == "acl-contract" for row in reduced) == 1
                and sum(row["category"] == "select-characterization" for row in reduced) == 2,
                "parent ACL/DB7 failure roster changed")
        # Preserve original exit 1 and false product_contract_passed. This is
        # a successfully captured counterexample, not a passing product arm.
        original["expected_negative_observed"] = True
    else:
        original["expected_negative_observed"] = False
    original["unchanged_probe_source"] = "a22953e735b788a522636535973ab6ade12b0777"
    original["scripted_fallback_probe_added"] = False
    original["performance_claim"] = False
    original["legacy_large_latest_interoperability_resolved"] = False
    return original


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--arm", choices=tuple(SOURCES), required=True)
    parser.add_argument("--repo", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--target", type=Path, required=True)
    parser.add_argument("--execute", action="store_true")
    args = parser.parse_args()
    SOURCE, TREE = SOURCES[args.arm]["source"], SOURCES[args.arm]["tree"]
    def interrupted(_signal, _frame):
        raise KeyboardInterrupt("diagnostic runner received termination")
    signal.signal(signal.SIGTERM, interrupted)
    require(args.execute, "explicit --execute is required")
    args.repo, args.output, args.target = (path.resolve() for path in (args.repo, args.output, args.target))
    require(not args.output.exists() and not args.target.exists(), "output and target must both be new")
    require(not args.output.is_relative_to(args.repo) and not args.target.is_relative_to(args.repo), "outputs must be outside the product source")
    require(git(args.repo, "rev-parse", "HEAD") == SOURCE and git(args.repo, "rev-parse", "HEAD^{tree}") == TREE,
            "fixed normal source-arm identity mismatch")
    require(not git(args.repo, "status", "--porcelain", "--untracked-files=normal"), "product source must be clean")
    pins = json.loads((HERE / "native-source-pins.json").read_text())
    require(pins["sources"] == SOURCES, "fixed source-arm contract mismatch")
    for name, expected in pins["helper_files"].items():
        require(digest(HERE / name) == expected, f"helper source identity changed: {name}")
    for name, expected in pins["product_files"][args.arm].items():
        require(digest(args.repo / name) == expected, f"product source identity changed: {name}")
    args.output.mkdir(parents=True)
    args.target.mkdir(parents=True)
    receipt = dict(schema="timeseries-native-current-original-probes/v1", arm=args.arm, source=SOURCE, tree=TREE,
                   started_unix=time.time(), state="running", stages=[], builds={}, probes={},
                   diagnostic_execution_complete=False, product_contract_passed=False,
                   source_pins_sha256=digest(HERE / "native-source-pins.json"),
                   archive_policy="receipt-only-until-owned-stages-quiescent")
    checkpoint = lambda: save(args.output / "execution.json", receipt)
    checkpoint()
    code = 2
    try:
        for kind in ("full", "timeseries"):
            target = args.target / kind
            require(not target.exists(), "configuration target reused")
            target.mkdir()
            stage = args.output / (kind + "-build")
            stage.mkdir()
            prefix, env = environment(target)
            command = prefix + ["cargo", "+1.100.0", "build", "--manifest-path", str(args.repo / "Cargo.toml"),
                                "-p", "nazo-state-server", "--lib", "--bin", "nazo-state-server",
                                *FEATURES[kind]["arguments"], "--locked", "--message-format=json", "-vv"]
            entry = dict(name=kind + "-normal-build", environment=env)
            receipt["stages"].append(entry)
            run_owned(command, args.repo, stage, checkpoint, entry, time.monotonic() + 1800)
            closure = normal_closure(args.repo, target, stage, kind)
            receipt["builds"][kind] = closure
            binary = Path(closure["artifacts"]["service_bin"]["raw"]["executable"]).resolve()
            identity = next(item for item in closure["artifacts"]["service_bin"]["files"] if item["path"] == str(binary))
            probe_stage = args.output / (kind + "-probe-process")
            probe_stage.mkdir()
            probe_output = args.output / (kind + "-probe")
            entry = dict(name=kind + "-two-peer-probe")
            receipt["stages"].append(entry)
            run_owned([sys.executable, "-B", str(HERE / "probe.py"), "--binary", str(binary),
                       "--binary-sha256", identity["sha256"], "--kind", kind, "--output", str(probe_output)],
                      args.repo, probe_stage, checkpoint, entry, time.monotonic() + 240)
            require(digest(binary) == identity["sha256"], "executed ELF changed during diagnostic")
            receipt["probes"][kind] = str(probe_output)
            checkpoint()
        conclusion = classify_arm(args.arm, {kind: Path(path) for kind, path in receipt["probes"].items()})
        receipt.update(conclusion)
        receipt["diagnostic_execution_complete"] = True
        code = conclusion["exit_code"]
    except BaseException as error:
        receipt["state"] = "incomplete-or-invalid"
        receipt["error"] = dict(type=type(error).__name__, message=str(error))
        if isinstance(error, (KeyboardInterrupt, SystemExit)):
            raise
    finally:
        quiet = all(stage.get("runner", {}).get("quiescent") is True for stage in receipt["stages"])
        receipt["all_owned_stages_quiescent"] = quiet
        receipt["archive_policy"] = "quiescent-raw-and-receipts" if quiet else "receipt-only-cleanup-unproven"
        receipt["finished_unix"] = time.time()
        checkpoint()
        public = args.output.parent / (args.output.name + "-public")
        public.mkdir(exist_ok=False)
        if quiet:
            inventory = {}
            for path in sorted(args.output.rglob("*")):
                require(not path.is_symlink(), "evidence tree contains a symlink")
                if path.is_file():
                    relative = path.relative_to(args.output)
                    destination = public / relative
                    destination.parent.mkdir(parents=True, exist_ok=True)
                    shutil.copyfile(path, destination)
                    inventory[str(relative)] = dict(bytes=destination.stat().st_size, sha256=digest(destination))
            save(public / "inventory.json", dict(files=inventory, all_owned_stages_quiescent=True))
        else:
            shutil.copyfile(args.output / "execution.json", public / "execution.json")
    return code


if __name__ == "__main__":
    raise SystemExit(main())
