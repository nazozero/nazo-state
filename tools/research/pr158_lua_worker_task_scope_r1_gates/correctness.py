#!/usr/bin/env python3
"""Full-default O0 server test ELF: exact healthy-task ownership regression and scope correction."""
import sys
sys.dont_write_bytecode = True

import argparse
import json
import os
from pathlib import Path
import re
import shlex

from cargo_messages import parse_cargo_output
from contract import (CORE_FEATURES, CORE_PACKAGES, LUA_PACKAGES, O0_PROFILE,
                      ORIGINAL_NAMES, PREFIX, SERVER_FEATURES, TARGET_NAME, TEST_NAMES,
                      configure_o0, helper_check, identity, local_package, lock_registry,
                      source_check)
from evidence import Evidence
from owned import require, save


def rustc_contract(path, repo):
    expected = {("nazo_state", "lib", False), ("nazo_state_server", "test", True)}
    commands = []
    for raw in path.read_text().splitlines():
        line = raw.strip()
        if not (line.startswith("Running `") and line.endswith("`")):
            continue
        words = shlex.split(line[len("Running `"):-1])
        starts = [i for i, word in enumerate(words) if "=" not in word and Path(word).name == "rustc"]
        if len(starts) != 1:
            continue
        argv = words[starts[0]:]
        if "--crate-name" not in argv:
            continue
        name = argv[argv.index("--crate-name") + 1]
        is_test = "--test" in argv
        kind = "test" if is_test else (argv[argv.index("--crate-type") + 1]
                                          if "--crate-type" in argv else None)
        if (name, kind, is_test) not in expected:
            continue
        options = {}
        for i, word in enumerate(argv):
            option = argv[i + 1] if word == "-C" else word[2:] if word.startswith("-C") else None
            if option:
                key, _, value = option.partition("=")
                options.setdefault(key, []).append(value or True)
        for key, value in (("codegen-units", "256"), ("lto", "off")):
            require(options.get(key) == [value], "O0 rustc contract differs: " + key)
        for key in ("opt-level", "debuginfo"):
            require(options.get(key, ["0"]) == ["0"], "O0 correctness used another optimization/debug profile")
        for key in ("debug-assertions", "overflow-checks"):
            require(key not in options or options[key] in (["on"], ["yes"], ["true"]), "O0 checks disabled")
        require(not {"target-cpu", "target-feature"}.intersection(options), "CPU specialization is not allowed")
        require(options.get("panic", ["unwind"]) == ["unwind"], "unwind semantics changed")
        cfg = []
        for i, word in enumerate(argv):
            if word == "--cfg":
                require(i + 1 < len(argv), "rustc --cfg lacks its argument")
                cfg.append(argv[i + 1])
            elif word.startswith("--cfg="):
                cfg.append(word[len("--cfg="):])
        features = []
        for value in cfg:
            if value.startswith("feature="):
                match = re.fullmatch(r'feature="([^"\\]+)"', value)
                require(match is not None, "unrecognized actual rustc feature cfg")
                features.append(match[1])
        features.sort()
        require(features == (CORE_FEATURES if name == "nazo_state" else SERVER_FEATURES),
                "actual rustc --cfg features differ from the frozen full-default contract")
        sources = [str((repo / word).resolve()) for word in argv if word.endswith(".rs")]
        expected_source = ("src/lib.rs" if name == "nazo_state" else
                           "crates/nazo-state-server/src/lib.rs")
        require(sources == [str(repo / expected_source)], "actual rustc first-party source path differs")
        commands.append({"name": name, "kind": kind, "test": is_test, "argv": argv,
                         "source_arguments": sources, "codegen_options": options,
                         "actual_cfg": cfg, "actual_features": features})
    require(sorted((row["name"], row["kind"], row["test"]) for row in commands) == sorted(expected),
            "Cargo verbose log lacks the exact fresh core-lib/server-test rustc commands")
    return commands


def cargo_contract(directory, repo, target):
    messages, annotations = parse_cargo_output((directory / "runner.stdout.log").read_text())
    save(directory / "parsed-cargo.json", {"messages": messages, "build_script_annotations": annotations})
    finished = [row for row in messages if row["reason"] == "build-finished"]
    require(len(finished) == 1 and finished[0].get("success") is True, "Cargo did not finish successfully exactly once")
    artifacts = [row for row in messages if row["reason"] == "compiler-artifact"]
    require(artifacts, "Cargo emitted no actual producer artifacts")
    local, closure, manifests = [], [], {}
    for row in artifacts:
        source = Path(row["target"]["src_path"]).resolve()
        if source.is_relative_to(repo):
            package, manifest = local_package(repo, source)
            manifests[str(manifest.relative_to(repo))] = identity(manifest)
            require(row["fresh"] is False, "stale repository producer: " + package)
            local.append({"package": package, "artifact": row})
        else:
            require(not row["package_id"].startswith("path+"), "unfrozen external path dependency")
        closure.append({"package_id": row["package_id"].replace(str(repo), "${SOURCE}"),
                        "target": {key: row["target"][key] for key in ("name", "kind", "crate_types")},
                        "features": sorted(row["features"]), "profile": row["profile"]})
    names = {row["package"] for row in local}
    require(names == (CORE_PACKAGES | LUA_PACKAGES),
            "actual local producer closure differs from the fixed contract: " + repr(sorted(names)))
    expected_server = SERVER_FEATURES
    expected_core = CORE_FEATURES
    selected = []
    for item in local:
        row = item["artifact"]
        if item["package"] not in ("nazo-state", "nazo-state-server") or row["target"]["kind"] == ["custom-build"]:
            continue
        expected = expected_server if item["package"] == "nazo-state-server" else expected_core
        require(sorted(row["features"]) == expected, "actual full-default feature closure changed")
        require(all(row["profile"][key] == value for key, value in O0_PROFILE.items()),
                "actual Cargo correctness profile differs")
        selected.append(row)
    executable_rows = [row for row in selected if row.get("executable")]
    wanted = {("nazo_state_server", True)}
    require(sorted((row["target"]["name"], row["profile"]["test"]) for row in executable_rows) == sorted(wanted),
            "actual executable roster differs from the fixed server-lib-test contract")
    for row in executable_rows:
        require(Path(row["executable"]).resolve(strict=True).is_relative_to(target), "foreign executable path")
    commands = rustc_contract(directory / "runner.stderr.log", repo)
    for command in commands:
        matching = [row for row in selected if row["target"]["name"] == command["name"]
                    and row["target"]["kind"] == ["lib"] and row["profile"]["test"] == command["test"]]
        require(len(matching) == 1 and sorted(matching[0]["features"]) == command["actual_features"],
                "actual rustc --cfg features and the corresponding Cargo producer disagree")
    return {"actual_artifacts": artifacts, "local_producers": local, "local_manifests": manifests,
            "normalized_closure": sorted(closure, key=lambda row: json.dumps(row, sort_keys=True)),
            "rustc_commands": commands,
            "executable_rows": executable_rows, "fresh_all_local": True}



BOUNDARY = re.compile(
    r"HEALTHY_TASK_BOUNDARY waiters=([0-9]+) completions=([0-9]+) wake=([0-9]+) "
    r"response=true permit_retired=true natural_shutdown=(true|false)"
)
EXTERNAL_DROP = re.compile(
    r"HEALTHY_TASK_AFTER_EXTERNAL_DROP waiters=([0-9]+) completions=([0-9]+) wake=([0-9]+)"
)
TERMINAL = re.compile(
    r"HEALTHY_TASK_TERMINAL source_owners=1 runtime_owners=0 completions_owners=0 wake_owners=0 "
    r"natural_shutdown=(true|false) forced_loop_exit=(true|false)"
)


TARGET_SOURCE = "crates/nazo-state-server/src/script/work_tests.rs"
TARGET_ASSERTION_LINE = 598
TARGET_ASSERTION_COLUMN = 5
TARGET_ASSERTION_MESSAGE = "healthy task owners must retire before the next receive"


def parse_target_assertions(stderr, repo):
    headers = list(re.finditer(
        r"^thread '([^'\r\n]+)'(?: \(([0-9]+)\))? panicked at ([^\r\n]+):([0-9]+):([0-9]+):$",
        stderr, re.MULTILINE))
    observations = []
    for i, header in enumerate(headers):
        if header[1] != TARGET_NAME:
            continue
        path = Path(header[3])
        path = (repo / path).resolve() if not path.is_absolute() else path.resolve()
        body = stderr[header.end():headers[i + 1].start() if i + 1 < len(headers) else len(stderr)]
        detail = re.match(
            r"\n(assertion `left == right` failed): ([^\n]+)\n  left: ([^\n]+)\n right: ([^\n]+)(?:\n|$)", body)
        observations.append({
            "thread": header[1], "source": str(path), "line": int(header[4]), "column": int(header[5]),
            "assertion_type": detail[1] if detail else None,
            "message": detail[2] if detail else None,
            "left": detail[3] if detail else None, "right": detail[4] if detail else None,
        })
    return observations


def expected_parent_assertion(repo):
    return {"thread": TARGET_NAME, "source": str(repo / TARGET_SOURCE),
            "line": TARGET_ASSERTION_LINE, "column": TARGET_ASSERTION_COLUMN,
            "assertion_type": "assertion `left == right` failed", "message": TARGET_ASSERTION_MESSAGE,
            "left": "(2, 2, 4)", "right": "(1, 1, 2)"}


def actual_test(evidence, repo, executable, name):
    expected_refutation = evidence.record["role"] == "parent" and name == TARGET_NAME
    label = name.rsplit("::", 1)[-1]
    row = {"name": name, "expected_refutation": expected_refutation,
           "complete": False, "passed": False, "refutation_reproduced": False,
           "announced_tests": [], "actual_summary": []}
    evidence.record["test_runs"].append(row)
    evidence.checkpoint()
    private = evidence.private / label
    try:
        evidence.stage(label, [str(executable), name, "--exact", "--nocapture", "--test-threads=1"],
                       repo, 120)
    except BaseException as error:
        row["owned_stage_error"] = {"type": type(error).__name__, "message": str(error)}
        if not expected_refutation:
            raise
    finally:
        stage = next((item for item in evidence.record["stages"] if item["name"] == label), {})
        row["exit_code"] = stage.get("exit_code")
        if stage.get("quiescent") and (private / "runner.stdout.log").is_file():
            stdout = (private / "runner.stdout.log").read_text()
            stderr = (private / "runner.stderr.log").read_text()
            row["announced_tests"] = [int(value) for value in re.findall(r"^running ([0-9]+) tests?$", stdout, re.MULTILINE)]
            row["actual_summary"] = re.findall(
                r"test result: (ok|FAILED)\. ([0-9]+) passed; ([0-9]+) failed; ([0-9]+) ignored; ([0-9]+) measured; ([0-9]+) filtered out", stdout)
            row["boundary_observations"] = [
                {"waiters": int(waiters), "completions": int(completed), "wake": int(wake),
                 "response": True, "permit_retired": True, "natural_shutdown": natural == "true"}
                for waiters, completed, wake, natural in BOUNDARY.findall(stdout)]
            row["external_drop_observations"] = [
                {"waiters": int(waiters), "completions": int(completed), "wake": int(wake)}
                for waiters, completed, wake in EXTERNAL_DROP.findall(stdout)]
            row["terminal_observations"] = [
                {"source_owners": 1, "runtime_owners": 0, "completions_owners": 0, "wake_owners": 0,
                 "natural_shutdown": natural == "true", "forced_loop_exit": forced == "true"}
                for natural, forced in TERMINAL.findall(stdout)]
            row["infrastructure_watchdog_reported"] = "infrastructure watchdog:" in stdout + stderr
            row["panic_headers"] = re.findall(
                r"^thread [^\n]+ panicked at[^\n]*$", stdout + "\n" + stderr, re.MULTILINE)
            row["target_assertion_observations"] = parse_target_assertions(stderr, repo)
            row["target_assertion_reported"] = row["target_assertion_observations"] == [expected_parent_assertion(repo)]
        evidence.checkpoint()
    require(stage.get("waited") is True and stage.get("quiescent") is True
            and not stage.get("timed_out") and stage.get("interruption") is None
            and not stage.get("signals") and not evidence.interrupted,
            "test did not reach a cleanly reaped terminal process")
    require(row["announced_tests"] == [1] and len(row["actual_summary"]) == 1,
            "exact test did not actually run once")
    require(not row["infrastructure_watchdog_reported"],
            "an infrastructure watchdog failure is not an accepted ownership refutation")
    summary = row["actual_summary"][0]
    if name == TARGET_NAME:
        require(len(row["panic_headers"]) == (1 if expected_refutation else 0),
                "healthy target emitted an additional or unexpected thread panic")
        require(row["boundary_observations"] == [{
            "waiters": 2 if expected_refutation else 1, "completions": 2 if expected_refutation else 1,
            "wake": 4 if expected_refutation else 2, "response": True, "permit_retired": True,
            "natural_shutdown": not expected_refutation}], "different or missing healthy-task ownership boundary")
        require(row["external_drop_observations"] == [{
            "waiters": 1 if expected_refutation else 0, "completions": 1 if expected_refutation else 0,
            "wake": 2 if expected_refutation else 0}], "different owners after dropping external handles")
        require(row["terminal_observations"] == [{
            "source_owners": 1, "runtime_owners": 0, "completions_owners": 0, "wake_owners": 0,
            "natural_shutdown": not expected_refutation, "forced_loop_exit": expected_refutation}],
            "the fixed arm must retire naturally, with both arms fully cleaned up")
    else:
        require(not row["boundary_observations"] and not row["external_drop_observations"]
                and not row["terminal_observations"], "unrelated test emitted a healthy-task marker")
    if expected_refutation:
        require(row["exit_code"] == 101 and summary[:5] == ("FAILED", "0", "1", "0", "0")
                and row["target_assertion_reported"],
                "parent must fail its direct terminal assertion; other failures are not accepted")
        require(re.findall(r"^    (" + re.escape(PREFIX) + r"\S+)$", stdout, re.MULTILINE) == [name],
                "the actual failing target is not the frozen oracle")
        row["refutation_reproduced"] = True
    else:
        require(not row["target_assertion_observations"], "passing case emitted a target assertion panic")
        require(row["exit_code"] == 0 and summary[:5] == ("ok", "1", "0", "0", "0"),
                "exact test did not pass once")
        row["passed"] = True
    row["complete"] = True
    evidence.checkpoint()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("repo", "harness", "target", "output"):
        parser.add_argument("--" + name, type=Path, required=True)
    parser.add_argument("--role", choices=("parent", "fixed"), required=True)
    args = parser.parse_args()
    repo, harness, target, output = (getattr(args, name).resolve() for name in ("repo", "harness", "target", "output"))
    evidence = Evidence(output, args.role, "o0-healthy-task-scope-correctness", 60 * 60)
    try:
        for path in (harness, target, output):
            require(path != repo and not path.is_relative_to(repo), "source cannot contain helper/target/evidence")
        require(not target.exists() and target != output and not target.is_relative_to(output)
                and not output.is_relative_to(target), "target must be fresh and disjoint from evidence")
        target.mkdir()
        evidence.record["helper"] = helper_check(harness)
        evidence.record["source_before"] = source_check(repo, args.role)
        evidence.record["registry_lock_checksums"] = lock_registry(repo)
        evidence.record["environment"] = configure_o0(target)
        evidence.stage("manifest-before", [sys.executable, "tools/source_manifest.py", "check"], repo, 120)
        version = evidence.stage("rustc-version", ["rustc", "+1.100.0", "-Vv"], repo, 60)
        rustc = (version / "runner.stdout.log").read_text()
        require("release: 1.100.0\n" in rustc and "0ef1bc386" in rustc, "unexpected actual compiler")
        evidence.record["rustc"] = rustc
        version = evidence.stage("cargo-version", ["cargo", "+1.100.0", "-V"], repo, 60)
        evidence.record["cargo"] = (version / "runner.stdout.log").read_text()
        evidence.stage("format", ["rustfmt", "+1.100.0", "--edition", "2024", "--check", "--config", "skip_children=true",
                                   "crates/nazo-state-server/src/script/work.rs",
                                   "crates/nazo-state-server/src/script/work_tests.rs"], repo, 60)
        directory = evidence.stage("default-build", ["cargo", "+1.100.0", "test", "--locked", "-p",
            "nazo-state-server", "--lib", "--no-run", "--message-format=json-render-diagnostics", "-vv"], repo, 45 * 60)
        build = cargo_contract(directory, repo, target)
        evidence.record["build"] = build
        executable = evidence.keep_elf("full-default-server-lib-test", build["executable_rows"][0]["executable"], target)
        listed = evidence.stage("oracle-roster", [str(executable), PREFIX, "--list", "--format=terse"], repo, 60)
        names = sorted(line.removesuffix(": test") for line in (listed / "runner.stdout.log").read_text().splitlines()
                       if line.endswith(": test"))
        evidence.record["actual_oracle_roster"] = names
        require(names == sorted(TEST_NAMES), "actual ELF must contain exactly the five frozen work tests")
        # In the parent, the deterministic old-failure oracle executes before
        # the four original regressions. The fixed job cannot start until this
        # parent gate finishes and its precise refutation has been validated.
        for name in TEST_NAMES:
            try:
                actual_test(evidence, repo, executable, name)
            except BaseException as error:
                evidence.failure(name, error)
            if evidence.interrupted or not evidence.quiescent():
                break
        require(evidence.quiescent(), "cannot inspect artifacts while any owned writer is uncertain")
        for label, body in evidence.record["elf_bodies"].items():
            require(identity(body["actual_path"]) == body["body"], "actual ELF changed after tests: " + label)
        evidence.record["source_after"] = source_check(repo, args.role)
        require(evidence.record["source_before"] == evidence.record["source_after"], "source changed during gate")
        evidence.stage("manifest-after", [sys.executable, "tools/source_manifest.py", "check"], repo, 120)
        require(len(evidence.record["test_runs"]) == 5 and all(row["complete"] for row in evidence.record["test_runs"]),
                "incomplete five-test actual execution roster")
        evidence.record["actual_passed_tests"] = sum(row["passed"] for row in evidence.record["test_runs"])
        evidence.record["actual_target_refutations"] = sum(row["refutation_reproduced"] for row in evidence.record["test_runs"])
        require((evidence.record["actual_passed_tests"], evidence.record["actual_target_refutations"])
                == ((4, 1) if args.role == "parent" else (5, 0)), "actual outcomes differ from fixed gate contract")
        evidence.record["contracts_validated"] = True
    except BaseException as error:
        evidence.failure("gate", error)
        if evidence.quiescent():
            try:
                evidence.record["source_after_failure"] = source_check(repo, args.role)
            except BaseException as source_error:
                evidence.failure("source-after-failure", source_error)
    return evidence.finish()


if __name__ == "__main__":
    raise SystemExit(main())
