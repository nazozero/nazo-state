#!/usr/bin/env python3
"""One frozen external seven-test gate; parent resolves, candidate reuses its lock."""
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
from contract import (LUA_PATHS, O0_PROFILE, ORACLE_NAMES, ORACLE_PATH, ROOT_PACKAGE,
                      ROOT_TARGET, configure_o0, helper_check, identity, lock_registry,
                      require_success, source_check, source_pins)
from evidence import Evidence
from owned import require, save


def wrapper_files(wrapper):
    return {name: identity(wrapper / name)
            for name in ("Cargo.toml", "Cargo.lock", "callback_contract.rs")}


def make_wrapper(wrapper, repo):
    wrapper.mkdir(exist_ok=False)
    paths = {name: Path(os.path.relpath(repo / relative, wrapper)).as_posix()
             for name, relative in LUA_PATHS.items()}
    # Path patches preserve the exact product libraries; no crate is copied or edited.
    lines = ["[package]", 'name = "' + ROOT_PACKAGE + '"', 'version = "0.0.0"',
             'edition = "2021"', "publish = false", "autotests = false", "autobins = false",
             "autobenches = false", "", "[lib]", 'name = "' + ROOT_TARGET + '"',
             'path = "callback_contract.rs"', "", "[dependencies]",
             'omnilua = { version = "=0.7.6", path = ' + json.dumps(paths["omnilua"])
             + ', default-features = false, features = ["coroutine", "debug"] }',
             'lua-vm = { version = "=0.7.6", path = ' + json.dumps(paths["lua-vm"]) + ' }',
             "", "[workspace]", 'resolver = "3"', "", "[patch.crates-io]"]
    lines.extend(name + " = { path = " + json.dumps(relative) + " }"
                 for name, relative in sorted(paths.items()))
    (wrapper / "Cargo.toml").write_text("\n".join(lines) + "\n")
    shutil.copyfile(repo / ORACLE_PATH, wrapper / "callback_contract.rs")
    require(identity(wrapper / "callback_contract.rs") == identity(repo / ORACLE_PATH),
            "external test source differs from frozen common oracle")
    return paths


def metadata_contract(directory, repo, wrapper):
    metadata = json.loads((directory / "runner.stdout.log").read_text())
    require(Path(metadata["workspace_root"]).resolve() == wrapper,
            "owned oracle workspace escaped its boundary")
    packages = {row["id"]: row for row in metadata["packages"]}
    root_id = metadata["resolve"]["root"]
    require(packages[root_id]["name"] == ROOT_PACKAGE
            and metadata["workspace_members"] == [root_id], "unexpected wrapper workspace members")
    local = {row["name"]: row for row in packages.values() if row["source"] is None}
    require(set(local) == {*LUA_PATHS, ROOT_PACKAGE}, "unexpected local dependency set")
    for name, row in local.items():
        expected = wrapper / "Cargo.toml" if name == ROOT_PACKAGE else repo / LUA_PATHS[name] / "Cargo.toml"
        require(Path(row["manifest_path"]).resolve() == expected,
                "local dependency path mismatch: " + name)
        require(row["version"] == ("0.0.0" if name == ROOT_PACKAGE else "0.7.6"),
                "local dependency version mismatch: " + name)
    normalize = lambda value: value.replace(str(wrapper), "${WRAPPER}").replace(str(repo), "${SOURCE}")
    nodes = []
    for row in metadata["resolve"]["nodes"]:
        package = packages[row["id"]]
        if package["name"] in local:
            features = ["coroutine", "debug"] if package["name"] in ("omnilua", "lua-stdlib") else []
            require(sorted(row["features"]) == features, "resolved Lua/oracle features changed")
        nodes.append({"id": normalize(row["id"]), "features": sorted(row["features"]),
                      "deps": sorted((normalize(value) for value in row["dependencies"]))})
    frozen_registry = lock_registry(repo / "Cargo.lock")
    resolved_registry = lock_registry(wrapper / "Cargo.lock")
    require(all(row in frozen_registry for row in resolved_registry),
            "wrapper resolution substituted a registry version/source/checksum")
    lock_packages = tomllib.loads((wrapper / "Cargo.lock").read_text())["package"]
    require(all(not row.get("source") or row["source"].startswith("registry+")
                for row in lock_packages), "unexpected non-registry dependency source")
    local_lock = sorted((row["name"], row["version"]) for row in lock_packages if not row.get("source"))
    require(local_lock == sorted([(name, "0.7.6") for name in LUA_PATHS] + [(ROOT_PACKAGE, "0.0.0")]),
            "wrapper lock contains unexpected local package identities")
    return metadata, {"normalized_nodes": sorted(nodes, key=lambda row: row["id"]),
                      "resolved_registry": resolved_registry, "root_registry": frozen_registry,
                      "local_manifest_paths": {name: normalize(row["manifest_path"])
                                               for name, row in sorted(local.items())},
                      "resolved_lock": identity(wrapper / "Cargo.lock")}


def rustc_contract(path, repo, wrapper):
    expected = {name.replace("-", "_"): (repo / relative / "src/lib.rs", False)
                for name, relative in LUA_PATHS.items()}
    expected[ROOT_TARGET] = (wrapper / "callback_contract.rs", True)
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
        if name not in expected:
            continue
        source, is_test = expected[name]
        require(("--test" in argv) == is_test, "unexpected local cfg(test) producer")
        if not is_test:
            require("--crate-type" in argv and argv[argv.index("--crate-type") + 1] == "lib",
                    "unexpected local crate type")
        options = {}
        for i, word in enumerate(argv):
            option = argv[i + 1] if word == "-C" else word[2:] if word.startswith("-C") else None
            if option:
                key, _, value = option.partition("=")
                options.setdefault(key, []).append(value or True)
        for key, value in (("codegen-units", "256"), ("lto", "off")):
            require(options.get(key) == [value], "O0 rustc contract differs: " + key)
        for key in ("opt-level", "debuginfo"):
            require(options.get(key, ["0"]) == ["0"], "different O0 optimization/debug profile")
        for key in ("debug-assertions", "overflow-checks"):
            require(key not in options or options[key] in (["on"], ["yes"], ["true"]), "O0 checks disabled")
        require(not {"target-cpu", "target-feature"}.intersection(options), "unexpected CPU specialization")
        require(options.get("panic", ["unwind"]) == ["unwind"], "unwind semantics changed")
        sources = [str((wrapper / word).resolve()) for word in argv if word.endswith(".rs")]
        require(sources == [str(source)], "actual first-party rustc source differs: " + name)
        commands.append({"name": name, "test": is_test, "argv": argv,
                         "source_arguments": sources, "codegen_options": options})
    require(sorted(row["name"] for row in commands) == sorted(expected),
            "missing/duplicate fresh first-party rustc invocation")
    return commands


def cargo_contract(directory, metadata, repo, wrapper, target):
    messages, annotations = parse_cargo_output((directory / "runner.stdout.log").read_text())
    save(directory / "parsed-cargo.json", {"messages": messages, "build_script_annotations": annotations})
    finished = [row for row in messages if row["reason"] == "build-finished"]
    require(len(finished) == 1 and finished[0].get("success") is True,
            "Cargo did not finish successfully exactly once")
    artifacts = [row for row in messages if row["reason"] == "compiler-artifact"]
    require(artifacts, "Cargo emitted no actual producers")
    packages = {row["id"]: row for row in metadata["packages"]}
    local, closure, executables = [], [], []
    normalize = lambda value: value.replace(str(wrapper), "${WRAPPER}").replace(str(repo), "${SOURCE}")
    for row in artifacts:
        package = packages[row["package_id"]]
        if package["source"] is None:
            name = package["name"]
            require(row["fresh"] is False, "stale first-party artifact: " + name)
            expected = wrapper / "callback_contract.rs" if name == ROOT_PACKAGE else repo / LUA_PATHS[name] / "src/lib.rs"
            require(Path(row["target"]["src_path"]).resolve() == expected, "foreign local producer source")
            require(row["target"]["kind"] == ["lib"], "unexpected first-party producer kind")
            require(all(row["profile"][key] == value for key, value in O0_PROFILE.items()),
                    "actual first-party Cargo profile differs")
            require(row["profile"]["test"] is (name == ROOT_PACKAGE),
                    "dependency cfg(test) compiled instead of production library")
            features = ["coroutine", "debug"] if name in ("omnilua", "lua-stdlib") else []
            require(sorted(row["features"]) == features, "actual Lua/oracle features differ")
            local.append({"package": name, "artifact": row})
        else:
            require(package["source"].startswith("registry+"), "unexpected external producer source")
        closure.append({"package_id": normalize(row["package_id"]),
                        "target": {key: row["target"][key] for key in ("name", "kind", "crate_types")},
                        "features": sorted(row["features"]), "profile": row["profile"]})
        if row.get("executable"):
            executables.append(row)
    require(sorted(row["package"] for row in local) == sorted([*LUA_PATHS, ROOT_PACKAGE]),
            "actual first-party producer closure differs")
    require(len(executables) == 1 and executables[0]["target"]["name"] == ROOT_TARGET
            and executables[0]["profile"]["test"] is True, "actual test ELF roster differs")
    require(Path(executables[0]["executable"]).resolve(strict=True).is_relative_to(target),
            "actual test ELF is outside the fresh owned target")
    return {"actual_artifacts": artifacts, "local_producers": local,
            "normalized_closure": sorted(closure, key=lambda row: json.dumps(row, sort_keys=True)),
            "rustc_commands": rustc_contract(directory / "runner.stderr.log", repo, wrapper),
            "executable": executables[0]["executable"], "fresh_all_local": True}


def actual_tests(evidence, wrapper, executable):
    row = {"label": "callbacks", "expected_names": ORACLE_NAMES, "complete": False,
           "actual_summary": None, "announced_tests": None}
    evidence.record["test_runs"].append(row)
    evidence.checkpoint()
    listed = evidence.stage("callback-list", [str(executable), "--list", "--format=terse"], wrapper, 60)
    names = sorted(line.removesuffix(": test") for line in (listed / "runner.stdout.log").read_text().splitlines()
                   if line.endswith(": test"))
    row["listed_names"] = names
    require(names == ORACLE_NAMES, "actual ELF does not list exactly the seven shared tests")
    private = evidence.private / "callback-execute"
    try:
        evidence.stage("callback-execute", [str(executable), "--nocapture", "--test-threads=1"], wrapper, 600)
    finally:
        stage = next((item for item in evidence.record["stages"] if item["name"] == "callback-execute"), {})
        row["exit_code"] = stage.get("exit_code")
        if stage.get("quiescent") and (private / "runner.stdout.log").is_file():
            text = (private / "runner.stdout.log").read_text()
            row["announced_tests"] = [int(value) for value in re.findall(r"^running ([0-9]+) tests?$", text, re.MULTILINE)]
            row["actual_summary"] = [list(match) for match in re.findall(
                r"test result: (ok|FAILED)\. ([0-9]+) passed; ([0-9]+) failed; ([0-9]+) ignored; ([0-9]+) measured; ([0-9]+) filtered out", text)]
        evidence.checkpoint()
    require(row["announced_tests"] == [7]
            and row["actual_summary"] == [["ok", "7", "0", "0", "0", "0"]],
            "actual seven-test execution did not pass exactly with zero ignored/filtered tests")
    row["complete"] = True
    evidence.checkpoint()


def load_parent(directory, evidence):
    summary_path, lock_path = directory / "summary.json", directory / "frozen.Cargo.lock"
    proof = json.loads((directory / "parent-proof.json").read_text())
    require(proof["summary"] == identity(summary_path) and proof["lock"] == identity(lock_path),
            "downloaded parent proof/body changed")
    summary = require_success(json.loads(summary_path.read_text()), "parent")
    for key in ("helper_pins", "product_pins", "harness_commit", "harness_tree"):
        require(summary["helper"][key] == evidence.record["helper"][key], "parent used another helper identity")
    require(summary["metadata"]["resolved_lock"] == identity(lock_path), "parent frozen lock does not match resolution")
    evidence.record["parent_proof"] = {"proof": proof, "summary": identity(summary_path),
                                        "lock": identity(lock_path), "source": summary["source_after"]}
    return summary, lock_path


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("repo", "harness", "target", "output"):
        parser.add_argument("--" + name, type=Path, required=True)
    parser.add_argument("--role", choices=("parent", "candidate"), required=True)
    parser.add_argument("--parent-input", type=Path)
    args = parser.parse_args()
    repo, harness, target, output = (getattr(args, name).resolve() for name in ("repo", "harness", "target", "output"))
    evidence = Evidence(output, args.role, "external-o0-semantics", 60 * 60)
    wrapper, parent = evidence.private / "wrapper", None
    try:
        for path in (harness, target, output):
            require(path != repo and not path.is_relative_to(repo), "product source cannot contain gate outputs")
        require(not target.exists() and target != output and not target.is_relative_to(output)
                and not output.is_relative_to(target), "target must be fresh and disjoint from evidence")
        require((args.parent_input is not None) == (args.role == "candidate"), "candidate requires exactly one parent input")
        target.mkdir()
        evidence.record["helper"] = helper_check(harness)
        evidence.record["source_before"] = source_check(repo, args.role)
        evidence.record["environment"] = configure_o0(target)
        require(os.environ.get("LUA_RS_GC_QUARANTINE") != "1", "ordinary non-quarantine GC contract required")
        evidence.stage("manifest-before", [sys.executable, "tools/source_manifest.py", "check"], repo, 120)
        version = evidence.stage("rustc-version", ["rustc", "+1.100.0", "-Vv"], repo, 60)
        rustc = (version / "runner.stdout.log").read_text()
        require("release: 1.100.0\n" in rustc
                and "commit-hash: 0ef1bc386059596dada8fb65b50425aab2ea637a\n" in rustc,
                "unexpected actual compiler")
        evidence.record["rustc"] = rustc
        version = evidence.stage("cargo-version", ["cargo", "+1.100.0", "-V"], repo, 60)
        evidence.record["cargo"] = (version / "runner.stdout.log").read_text()
        evidence.record["wrapper_paths"] = make_wrapper(wrapper, repo)
        if args.role == "parent":
            shutil.copyfile(repo / "Cargo.lock", wrapper / "Cargo.lock")
            evidence.record["seed_lock"] = {"kind": "frozen-product-root", **identity(wrapper / "Cargo.lock")}
        else:
            parent, lock = load_parent(args.parent_input.resolve(), evidence)
            shutil.copyfile(lock, wrapper / "Cargo.lock")
            evidence.record["seed_lock"] = {"kind": "successful-parent-frozen-wrapper", **identity(wrapper / "Cargo.lock")}
        metadata_command = ["cargo", "+1.100.0", "metadata", "--manifest-path", str(wrapper / "Cargo.toml"), "--format-version=1"]
        if args.role == "candidate":
            metadata_command.append("--locked")
        metadata_dir = evidence.stage("metadata", metadata_command, wrapper, 15 * 60)
        metadata, evidence.record["metadata"] = metadata_contract(metadata_dir, repo, wrapper)
        if parent is not None:
            require(evidence.record["metadata"] == parent["metadata"], "candidate resolved a different dependency/feature/lock contract")
            require(identity(wrapper / "Cargo.lock") == {key: evidence.record["seed_lock"][key] for key in ("bytes", "sha256")},
                    "candidate metadata changed parent frozen lock")
        shutil.copyfile(wrapper / "Cargo.lock", output / "frozen.Cargo.lock")
        evidence.record["wrapper_before"] = wrapper_files(wrapper)
        evidence.checkpoint()
        build_dir = evidence.stage("compile", ["cargo", "+1.100.0", "test", "--manifest-path", str(wrapper / "Cargo.toml"),
            "--lib", "--no-run", "--locked", "--message-format=json-render-diagnostics", "-vv"], wrapper, 35 * 60)
        evidence.record["build"] = cargo_contract(build_dir, metadata, repo, wrapper, target)
        if parent is not None:
            require(evidence.record["build"]["normalized_closure"] == parent["build"]["normalized_closure"],
                    "candidate actual compiler producer/feature/profile closure differs")
            require(evidence.record["rustc"] == parent["rustc"] and evidence.record["cargo"] == parent["cargo"],
                    "compiler identity differs from parent")
        executable = evidence.keep_elf("callback-contract", evidence.record["build"]["executable"], target)
        actual_tests(evidence, wrapper, executable)
        require(identity(executable) == evidence.record["elf_bodies"]["callback-contract"]["body"],
                "actual test ELF changed across execution")
    except BaseException as error:
        evidence.failure("setup-compile-or-seven-test-contract", error)
    finally:
        if not evidence.interrupted and evidence.quiescent():
            try:
                evidence.stage("manifest-after", [sys.executable, "tools/source_manifest.py", "check"], repo, 120)
                evidence.record["source_after"] = source_check(repo, args.role)
                if "wrapper_before" in evidence.record:
                    evidence.record["wrapper_after"] = wrapper_files(wrapper)
                    require(evidence.record["wrapper_after"] == evidence.record["wrapper_before"], "wrapper inputs changed")
                require(evidence.record["source_after"] == evidence.record.get("source_before"), "source changed")
                evidence.record["helper_after"] = helper_check(harness)
                require(evidence.record["helper_after"] == evidence.record.get("helper"), "helper changed")
            except BaseException as error:
                evidence.failure("final-source-and-helper-contract", error)
        evidence.record["contracts_validated"] = False
        if not evidence.record["failures"]:
            try:
                require_success({**evidence.record, "complete": True, "contracts_validated": True,
                                 "all_owned_groups_quiescent": evidence.quiescent()}, args.role)
                evidence.record["contracts_validated"] = True
            except BaseException as error:
                evidence.failure("complete-actual-evidence-contract", error)
        result = evidence.finish()
    if result == 0:
        if args.role == "parent":
            save(output / "parent-proof.json", {"schema": "pr158-lua-callback-cell-r1/parent-lock-export",
                "summary": identity(output / "summary.json"), "lock": identity(output / "frozen.Cargo.lock"),
                "actual_tests_passed": 7, "source": source_pins()["arms"]["parent"]["commit"]})
    return result


if __name__ == "__main__":
    raise SystemExit(main())
