#!/usr/bin/env python3
"""Two fixed O0 correctness configurations; no benchmarks or normal builds."""
import sys
sys.dont_write_bytecode = True

import argparse
import json
import os
from pathlib import Path
import re
import shlex
import shutil
import tomllib

from cargo_messages import parse_cargo_output
from contract import (BOOTSTRAP_NAMES, BOOTSTRAP_PREFIX, CONFIG_NAME, CORE_FEATURES,
                      CORE_PACKAGES, LUA_PACKAGES, O0_PROFILE, PREFIX, RESOURCE_NAMES,
                      SERVER_FEATURES, configure_o0, helper_check, identity, local_package,
                      lock_registry, source_check)
from evidence import Evidence
from owned import require, save


def rustc_contract(path, repo, no_lua):
    expected = {("nazo_state", "lib", False), ("nazo_state_server", "lib", False),
                ("nazo_state_server", "bin", False)}
    if not no_lua:
        expected |= {("nazo_state_server", "test", True), ("lua_runtime", "test", True),
                     ("tcp", "test", True)}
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
        sources = [str((repo / word).resolve()) for word in argv if word.endswith(".rs")]
        expected_source = ("src/lib.rs" if name == "nazo_state" else
                           "crates/nazo-state-server/tests/" + name + ".rs" if name in ("lua_runtime", "tcp") else
                           "crates/nazo-state-server/src/main.rs" if kind == "bin" else
                           "crates/nazo-state-server/src/lib.rs")
        require(sources == [str(repo / expected_source)], "actual rustc first-party source path differs")
        commands.append({"name": name, "kind": kind, "test": is_test, "argv": argv,
                         "source_arguments": sources, "codegen_options": options})
    require(sorted((row["name"], row["kind"], row["test"]) for row in commands) == sorted(expected),
            "Cargo verbose log lacks the exact fresh core/server/test rustc commands")
    return commands


def cargo_contract(directory, repo, target, no_lua):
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
    require(names == (CORE_PACKAGES if no_lua else CORE_PACKAGES | LUA_PACKAGES),
            "actual local producer closure differs from the fixed contract: " + repr(sorted(names)))
    expected_server = [] if no_lua else SERVER_FEATURES
    expected_core = ["fixed-clock", "key-watch", "persistence"] if no_lua else CORE_FEATURES
    selected = []
    for item in local:
        row = item["artifact"]
        if item["package"] not in ("nazo-state", "nazo-state-server") or row["target"]["kind"] == ["custom-build"]:
            continue
        expected = expected_server if item["package"] == "nazo-state-server" else expected_core
        require(sorted(row["features"]) == expected, "actual full/default or no-Lua feature closure changed")
        require(all(row["profile"][key] == value for key, value in O0_PROFILE.items()),
                "actual Cargo correctness profile differs")
        selected.append(row)
    executable_rows = [row for row in selected if row.get("executable")]
    wanted = {("nazo-state-server", False)} if no_lua else {
        ("nazo-state-server", False), ("nazo_state_server", True), ("lua_runtime", True), ("tcp", True)}
    require(sorted((row["target"]["name"], row["profile"]["test"]) for row in executable_rows) == sorted(wanted),
            "actual executable roster differs from the fixed lib/integration/bin contract")
    for row in executable_rows:
        require(Path(row["executable"]).resolve(strict=True).is_relative_to(target), "foreign executable path")
    require(any(row["target"]["name"] == "nazo_state_server" and row["target"]["kind"] == ["lib"]
                and row["profile"]["test"] is False for row in selected), "normal server lib producer absent")
    return {"actual_artifacts": artifacts, "local_producers": local, "local_manifests": manifests,
            "normalized_closure": sorted(closure, key=lambda row: json.dumps(row, sort_keys=True)),
            "rustc_commands": rustc_contract(directory / "runner.stderr.log", repo, no_lua),
            "executable_rows": executable_rows, "fresh_all_local": True}


def actual_test(evidence, repo, label, executable, selection, expected, exact=False):
    row = {"label": label, "selection": selection, "expected_names": sorted(expected),
           "complete": False, "actual_summary": None, "announced_tests": None}
    evidence.record["test_runs"].append(row)
    evidence.checkpoint()
    flags = [selection, *( ["--exact"] if exact else [])]
    listed = evidence.stage(label + "-list", [str(executable), *flags, "--list", "--format=terse"], repo, 60)
    names = sorted(line.removesuffix(": test") for line in (listed / "runner.stdout.log").read_text().splitlines()
                   if line.endswith(": test"))
    row["listed_names"] = names
    require(names == sorted(expected), "actual ELF test list differs: " + label)
    private = evidence.private / (label + "-execute")
    try:
        evidence.stage(label + "-execute", [str(executable), *flags, "--nocapture", "--test-threads=1"],
                       repo, 900 if label == "bootstrap" else 300)
    finally:
        stage = next((stage for stage in evidence.record["stages"] if stage["name"] == label + "-execute"), {})
        row["exit_code"] = stage.get("exit_code")
        if stage.get("quiescent") and (private / "runner.stdout.log").is_file():
            text = (private / "runner.stdout.log").read_text()
            counts = re.findall(r"^running ([0-9]+) tests?$", text, re.MULTILINE)
            row["announced_tests"] = [int(value) for value in counts]
            summaries = re.findall(r"test result: (ok|FAILED)\. ([0-9]+) passed; ([0-9]+) failed; ([0-9]+) ignored; ([0-9]+) measured; ([0-9]+) filtered out", text)
            row["actual_summary"] = summaries
            if label == "resources":
                row["initial_owner_observations"] = re.findall(r"lua_resource_initial_owners=([0-9]+)", text)
                row["layout_observations"] = [line for line in text.splitlines() if "lua_resource_layout " in line]
        evidence.checkpoint()
    require(row["announced_tests"] == [len(expected)] and len(row["actual_summary"]) == 1,
            "actual test start/summary count missing or different")
    summary = row["actual_summary"][0]
    require(summary[:5] == ("ok", str(len(expected)), "0", "0", "0"), "actual test summary did not pass exactly")
    if label == "resources":
        require(row["initial_owner_observations"] == ["3" if evidence.record["role"] == "parent" else "0"],
                "actual initial service-resource observation differs")
        require(len(row["layout_observations"]) == 1, "missing or duplicated actual layout observation")
    row["complete"] = True
    evidence.checkpoint()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("repo", "harness", "target", "output"):
        parser.add_argument("--" + name, type=Path, required=True)
    parser.add_argument("--role", choices=("parent", "native"), required=True)
    args = parser.parse_args()
    repo, harness, target, output = (getattr(args, name).resolve() for name in ("repo", "harness", "target", "output"))
    evidence = Evidence(output, args.role, "o0-correctness", 90 * 60)
    try:
        for path in (harness, target, output):
            require(path != repo and not path.is_relative_to(repo), "source cannot contain helper/target/evidence")
        require(not target.exists() and target != output and not target.is_relative_to(output)
                and not output.is_relative_to(target), "target must be new and disjoint from evidence")
        target.mkdir()
        evidence.record["helper"] = helper_check(harness)
        evidence.record["source_before"] = source_check(repo, args.role)
        evidence.record["registry_lock_checksums"] = lock_registry(repo)
        evidence.record["environment"] = configure_o0(target / "default")
        evidence.stage("manifest-before", [sys.executable, "tools/source_manifest.py", "check"], repo, 120)
        version = evidence.stage("rustc-version", ["rustc", "+1.100.0", "-Vv"], repo, 60)
        rustc = (version / "runner.stdout.log").read_text()
        require("release: 1.100.0\n" in rustc and "0ef1bc386" in rustc, "unexpected actual compiler")
        evidence.record["rustc"] = rustc
        cargo_version = evidence.stage("cargo-version", ["cargo", "+1.100.0", "-V"], repo, 60)
        evidence.record["cargo"] = (cargo_version / "runner.stdout.log").read_text()
        evidence.record["builds"] = {}
        default = None
        try:
            directory = evidence.stage("default-build", ["cargo", "+1.100.0", "test", "--locked", "-p",
                "nazo-state-server", "--lib", "--test", "lua_runtime", "--test", "tcp", "--no-run",
                "--message-format=json-render-diagnostics", "-vv"], repo, 45 * 60)
            default = cargo_contract(directory, repo, target / "default", False)
            evidence.record["builds"]["default"] = default
            for row in default["executable_rows"]:
                label = "default-" + row["target"]["name"] + ("-test" if row["profile"]["test"] else "-service")
                evidence.keep_elf(label, row["executable"], target / "default")
        except BaseException as error:
            evidence.failure("default-build-or-producer-contract", error)
            default = None
        if default is not None:
            by_name = {row["target"]["name"]: Path(row["executable"]) for row in default["executable_rows"]}
            for label, name, selection, expected, exact in (
                ("resources", "nazo_state_server", PREFIX, RESOURCE_NAMES, False),
                ("config", "lua_runtime", CONFIG_NAME, [CONFIG_NAME], True),
                ("bootstrap", "tcp", BOOTSTRAP_PREFIX, BOOTSTRAP_NAMES, False),
            ):
                try:
                    actual_test(evidence, repo, label, by_name[name], selection, expected, exact)
                except BaseException as error:
                    evidence.failure(label, error)
        # The no-Lua boundary still runs after a cleanly reaped default failure.
        if not evidence.interrupted and evidence.quiescent():
            try:
                os.environ["CARGO_TARGET_DIR"] = str(target / "no-lua")
                evidence.record["no_lua_target"] = os.environ["CARGO_TARGET_DIR"]
                directory = evidence.stage("no-lua-build", ["cargo", "+1.100.0", "build", "--locked", "-p",
                    "nazo-state-server", "--no-default-features", "--lib", "--bin", "nazo-state-server",
                    "--message-format=json-render-diagnostics", "-vv"], repo, 30 * 60)
                no_lua = cargo_contract(directory, repo, target / "no-lua", True)
                evidence.record["builds"]["no-lua"] = no_lua
                evidence.keep_elf("no-lua-service", no_lua["executable_rows"][0]["executable"], target / "no-lua")
                evidence.record["no_lua_actual_lib_bin_build"] = True
            except BaseException as error:
                evidence.failure("no-lua-build-or-producer-contract", error)
        require(evidence.quiescent(), "cannot inspect final artifacts while any owned writer is uncertain")
        for label, body in evidence.record["elf_bodies"].items():
            require(identity(body["actual_path"]) == body["body"], "actual ELF changed after execution: " + label)
        evidence.record["source_after"] = source_check(repo, args.role)
        require(evidence.record["source_before"] == evidence.record["source_after"], "source changed during correctness")
        evidence.stage("manifest-after", [sys.executable, "tools/source_manifest.py", "check"], repo, 120)
        require(len(evidence.record["test_runs"]) == 3 and all(row["complete"] for row in evidence.record["test_runs"])
                and evidence.record.get("no_lua_actual_lib_bin_build") is True, "incomplete fixed correctness roster")
        evidence.record["passed_tests"] = sum(int(row["actual_summary"][0][1]) for row in evidence.record["test_runs"])
        require(evidence.record["passed_tests"] == 11, "actual correctness total differs")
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
