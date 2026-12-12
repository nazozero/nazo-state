#!/usr/bin/env python3
"""Fresh full-default owner oracles and a real no-Lua server lib/bin build."""
import sys
sys.dont_write_bytecode = True

import argparse
import ast
import json
import os
from pathlib import Path
import re
import shlex

from cargo_messages import parse_cargo_output
from contract import (CORE_FEATURES, CORE_PACKAGES, LUA_PACKAGES, O0_PROFILE,
                      ORIGINAL_NAMES, WORK_PREFIX, LIFECYCLE_PREFIX, SERVER_FEATURES,
                      NO_LUA_SERVER_FEATURES, TARGET_NAME, HEALTHY_NAME, EMBEDDED_NAME,
                      TEST_NAMES, configure_o0, helper_check, identity, local_package,
                      lock_registry, source_check, source_pins)
from evidence import Evidence
from owned import require, save


def rustc_contract(path, repo, no_lua=False):
    expected = ({("nazo_state", "lib", False), ("nazo_state_server", "lib", False),
                 ("nazo_state_server", "bin", False)} if no_lua else
                {("nazo_state", "lib", False), ("nazo_state_server", "test", True)})
    commands = []
    for raw in path.read_text().splitlines():
        line = raw.strip()
        if not (line.startswith("Running `") and line.endswith("`")):
            continue
        # Only first-party command lines are parsed. Dependency build-script
        # environment values may contain embedded newlines and shell quotes.
        if not re.search(r"--crate-name (?:nazo_state|nazo_state_server) ", line):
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
        require(features == (CORE_FEATURES if name == "nazo_state" else
                             NO_LUA_SERVER_FEATURES if no_lua else SERVER_FEATURES),
                "actual rustc --cfg features differ from this frozen configuration")
        sources = [str((repo / word).resolve()) for word in argv if word.endswith(".rs")]
        expected_source = ("src/lib.rs" if name == "nazo_state" else
                           "crates/nazo-state-server/src/main.rs" if kind == "bin" else
                           "crates/nazo-state-server/src/lib.rs")
        require(sources == [str(repo / expected_source)], "actual rustc first-party source path differs")
        commands.append({"name": name, "kind": kind, "test": is_test, "argv": argv,
                         "source_arguments": sources, "codegen_options": options,
                         "actual_cfg": cfg, "actual_features": features})
    require(sorted((row["name"], row["kind"], row["test"]) for row in commands) == sorted(expected),
            "Cargo verbose log lacks the exact fresh first-party rustc commands")
    return commands


def cargo_contract(directory, repo, target, no_lua=False):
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
    expected_server = NO_LUA_SERVER_FEATURES if no_lua else SERVER_FEATURES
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
    wanted = {("nazo-state-server", False)} if no_lua else {("nazo_state_server", True)}
    require(sorted((row["target"]["name"], row["profile"]["test"]) for row in executable_rows) == sorted(wanted),
            "actual executable roster differs from the fixed build contract")
    for row in executable_rows:
        require(Path(row["executable"]).resolve(strict=True).is_relative_to(target), "foreign executable path")
    commands = rustc_contract(directory / "runner.stderr.log", repo, no_lua)
    for command in commands:
        matching = [row for row in selected if row["target"]["name"].replace("-", "_") == command["name"]
                    and row["target"]["kind"] == (["bin"] if command["kind"] == "bin" else ["lib"])
                    and row["profile"]["test"] == command["test"]]
        require(len(matching) == 1 and sorted(matching[0]["features"]) == command["actual_features"],
                "actual rustc --cfg features and the corresponding Cargo producer disagree")
    return {"actual_artifacts": artifacts, "local_producers": local, "local_manifests": manifests,
            "normalized_closure": sorted(closure, key=lambda row: json.dumps(row, sort_keys=True)),
            "rustc_commands": commands,
            "executable_rows": executable_rows, "fresh_all_local": True}


PANIC = re.compile(
    r"^thread '([^'\r\n]+)'(?: \(([0-9]+)\))? panicked at ([^\r\n]+):([0-9]+):([0-9]+):$",
    re.MULTILINE)
MARKER_PREFIXES = {
    "bind": "LAZY_BIND_OBSERVATION ", "layout": "LAZY_OWNER_LAYOUT ",
    "cold": "LAZY_COLD_TERMINAL ", "stopped": "LAZY_STOP_OBSERVATION ",
    "spawn": "LAZY_SPAWN_REFUSAL ", "capture": "LAZY_CAPTURE_FALLBACK ",
    "same_mask": "LAZY_SAME_MASK ", "start": "LAZY_START_REFUSAL ",
    "affinity": "LAZY_AFFINITY_OBSERVATION ",
    "healthy_boundary": "HEALTHY_TASK_BOUNDARY ",
    "healthy_drop": "HEALTHY_TASK_AFTER_EXTERNAL_DROP ",
    "healthy_terminal": "HEALTHY_TASK_TERMINAL ",
}


def parse_panics(text, repo):
    headers = list(PANIC.finditer(text))
    observations = []
    for index, header in enumerate(headers):
        path = Path(header[3])
        path = (repo / path).resolve() if not path.is_absolute() else path.resolve()
        body = text[header.end():headers[index + 1].start() if index + 1 < len(headers) else len(text)]
        detail = re.match(
            r"\n(assertion `left == right` failed): ([^\n]+)\n  left: ([^\n]+)\n right: ([^\n]+)(?:\n|$)", body)
        observations.append({"thread": header[1], "source": str(path),
            "line": int(header[4]), "column": int(header[5]),
            "first_message": body.splitlines()[1] if len(body.splitlines()) > 1 else None,
            "assertion_type": detail[1] if detail else None,
            "message": detail[2] if detail else None,
            "left": detail[3] if detail else None, "right": detail[4] if detail else None})
    return observations


def expected_parent_assertion(repo):
    target = source_pins()["target"]
    return {"thread": TARGET_NAME, "source": str(repo / target["source"]),
            "line": target["assertion_line"], "column": target["assertion_column"],
            "first_message": "assertion `left == right` failed: " + target["message"],
            "assertion_type": "assertion `left == right` failed", "message": target["message"],
            "left": target["parent_left"], "right": target["right"]}


def observed_test(stdout, stderr, name, repo):
    combined = stdout + "\n" + stderr
    # libtest may emit its own "test NAME ... " prefix without a newline
    # before the first println. Normalize only that exact selected prefix.
    prefix = "test " + name + " ... "
    lines = [line.removeprefix(prefix) for line in stdout.splitlines()]
    return {
        "announced_tests": [int(value) for value in re.findall(r"^running ([0-9]+) tests?$", stdout, re.MULTILINE)],
        "actual_summary": re.findall(
            r"test result: (ok|FAILED)\. ([0-9]+) passed; ([0-9]+) failed; ([0-9]+) ignored; ([0-9]+) measured; ([0-9]+) filtered out", stdout),
        "target_announced": "test " + name + " ..." in stdout,
        "failed_names": re.findall(r"^    (\S+::\S+)$", stdout, re.MULTILINE),
        "infrastructure_watchdog_reported": "infrastructure watchdog:" in combined,
        "infrastructure_qualification_reported": "infrastructure qualification:" in combined,
        "panic_headers": re.findall(r"^thread [^\n]+ panicked at[^\n]*$", combined, re.MULTILINE),
        "panic_observations": parse_panics(combined, repo),
        "markers": {key: [line for line in lines if line.startswith(marker)]
                    for key, marker in MARKER_PREFIXES.items()},
    }


def validate_test_record(row, repo, role, cpus):
    name = row["name"]
    require(name in TEST_NAMES, "unknown actual target")
    negative = role == "parent" and name == TARGET_NAME
    require(row["expected_refutation"] is negative, "role-specific outcome contract changed")
    require(row["announced_tests"] == [1] and len(row["actual_summary"]) == 1
            and row["target_announced"] is True, "exact test did not actually run once")
    require(not row["infrastructure_watchdog_reported"] and not row["infrastructure_qualification_reported"],
            "infrastructure failure is not accepted as an ownership observation")
    summary = tuple(row["actual_summary"][0][:5])
    require(row["exit_code"] == (101 if negative else 0)
            and summary == (("FAILED", "0", "1", "0", "0") if negative else ("ok", "1", "0", "0", "0")),
            "actual exact test exit/count differs")
    require(row["failed_names"] == ([name] if negative else []), "unexpected failing target list")
    expected_panics = []
    if negative:
        expected_panics = [expected_parent_assertion(repo)]
    elif name in source_pins()["arms"][role]["expected_worker_panics"]:
        origin = source_pins()["arms"][role]["expected_worker_panics"][name]
        expected_panics = [{"thread": origin["thread"], "source": str(repo / origin["source"]),
                           "line": origin["line"], "column": origin["column"],
                           "first_message": origin["message"], "assertion_type": None,
                           "message": None, "left": None, "right": None}]
    require(row["panic_observations"] == expected_panics
            and len(row["panic_headers"]) == len(expected_panics),
            "missing, additional or unrelated panic origin")
    markers = row["markers"]
    require(set(markers) == set(MARKER_PREFIXES), "incomplete marker observations")
    expected = {key: [] for key in MARKER_PREFIXES}
    is_new = name.startswith(LIFECYCLE_PREFIX)
    spawn = name.endswith("real_spawn_refusal_exposes_its_activation_boundary_and_releases_every_owner")
    capture = name.endswith("linux_capture_refusal_keeps_original_bind_time_inheritance_available")
    if is_new and not (spawn and role == "parent"):
        eager = role == "parent" or capture
        expected["bind"] = [f"LAZY_BIND_OBSERVATION sender={str(eager).lower()} worker_threads={int(eager)} source_owners={1 + int(eager)}"]
        require(len(markers["layout"]) == 1, "missing actual owner layout")
        layout = re.fullmatch(r"LAZY_OWNER_LAYOUT executor=([0-9]+) waiters=([0-9]+) runtime=([0-9]+)", markers["layout"][0])
        require(layout is not None and all(int(x) > 0 for x in layout.groups()), "invalid actual owner sizes")
        expected["layout"] = markers["layout"]
    if name == TARGET_NAME:
        value = "(1, 1, 2, true)" if role == "parent" else "(0, 0, 1, false)"
        expected["cold"] = [f"LAZY_COLD_TERMINAL observed={value} views=0 source_drops=1 all_owners_retired=true"]
    if name.endswith("terminal_shutdown_keeps_the_unused_network_owner_absent"):
        expected["stopped"] = [f"LAZY_STOP_OBSERVATION eager={str(role == 'parent').lower()} views=0 source_retired=true"]
    if spawn:
        expected["spawn"] = ["LAZY_SPAWN_REFUSAL " + (
            "bind_error=true activation_error=false retry=false source_retired=true" if role == "parent" else
            "bind_error=false activation_error=true retry=true source_retired=true")]
    if capture:
        expected["capture"] = [f"LAZY_CAPTURE_FALLBACK capture_attempts={int(role == 'candidate')} eager=true set_attempts=0 source_retired=true"]
    if name.endswith("linux_equal_inherited_mask_never_attempts_an_affinity_set"):
        expected["same_mask"] = ["LAZY_SAME_MASK set_attempts=0 source_retired=true"]
    if name.endswith("linux_startup_refusal_reaps_the_thread_outside_shutdown_lock_before_retry"):
        expected["start"] = [f"LAZY_START_REFUSAL eager={str(role == 'parent').lower()} worker_entries={1 if role == 'parent' else 2} source_retired=true"]
    if name.endswith("linux_first_worker_keeps_bind_affinity_when_its_real_reactor_is_narrowed"):
        require(len(markers["affinity"]) == 1, "missing actual affinity observation")
        match = re.fullmatch(r"LAZY_AFFINITY_OBSERVATION bind=(\[[0-9, ]+\]) reactor=(\[[0-9, ]+\]) worker=(\[\[[0-9, ]+\]\]) multiple_cpus=true", markers["affinity"][0])
        require(match is not None, "affinity qualification or layout differs")
        bind, reactor, worker = [ast.literal_eval(value) for value in match.groups()]
        require(bind == cpus and reactor == [cpus[0]] and worker == [cpus] and len(cpus) >= 2,
                "worker did not retain the bind-time CPU set in the qualified fixed environment")
        expected["affinity"] = markers["affinity"]
    if name == HEALTHY_NAME:
        expected["healthy_boundary"] = ["HEALTHY_TASK_BOUNDARY waiters=1 completions=1 wake=2 response=true permit_retired=true natural_shutdown=true"]
        expected["healthy_drop"] = ["HEALTHY_TASK_AFTER_EXTERNAL_DROP waiters=0 completions=0 wake=0"]
        expected["healthy_terminal"] = ["HEALTHY_TASK_TERMINAL source_owners=1 runtime_owners=0 completions_owners=0 wake_owners=0 natural_shutdown=true forced_loop_exit=false"]
    require(markers == expected, "role-specific resource/lifecycle markers differ")
    return {"passed": not negative, "refutation_reproduced": negative}


def actual_test(evidence, repo, executable, name):
    negative = evidence.record["role"] == "parent" and name == TARGET_NAME
    label = name.rsplit("::", 1)[-1]
    row = {"name": name, "expected_refutation": negative, "complete": False,
           "passed": False, "refutation_reproduced": False}
    evidence.record["test_runs"].append(row)
    evidence.checkpoint()
    private = evidence.private / label
    try:
        evidence.stage(label, [str(executable), name, "--exact", "--nocapture", "--test-threads=1"], repo, 120)
    except BaseException as error:
        row["owned_stage_error"] = {"type": type(error).__name__, "message": str(error)}
        if not negative:
            raise
    finally:
        stage = next((item for item in evidence.record["stages"] if item["name"] == label), {})
        row["exit_code"] = stage.get("exit_code")
        if stage.get("quiescent") and (private / "runner.stdout.log").is_file():
            row.update(observed_test((private / "runner.stdout.log").read_text(),
                                     (private / "runner.stderr.log").read_text(), name, repo))
        evidence.checkpoint()
    require(stage.get("waited") is True and stage.get("quiescent") is True
            and not stage.get("timed_out") and stage.get("interruption") is None
            and not stage.get("signals") and not evidence.interrupted,
            "test did not reach a cleanly reaped terminal process")
    row.update(validate_test_record(row, repo, evidence.record["role"], evidence.record["qualification_cpus"]))
    row["complete"] = True
    evidence.checkpoint()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("repo", "harness", "target", "output"):
        parser.add_argument("--" + name, type=Path, required=True)
    parser.add_argument("--role", choices=("parent", "candidate"), required=True)
    args = parser.parse_args()
    repo, harness, target, output = (getattr(args, name).resolve() for name in ("repo", "harness", "target", "output"))
    evidence = Evidence(output, args.role, "o0-lazy-worker-correctness", 90 * 60)
    try:
        for path in (harness, target, output):
            require(path != repo and not path.is_relative_to(repo), "source cannot contain helper/target/evidence")
        require(not target.exists() and target != output and not target.is_relative_to(output)
                and not output.is_relative_to(target), "target must be fresh and disjoint from evidence")
        target.mkdir()
        evidence.record["helper"] = helper_check(harness)
        evidence.record["source_before"] = source_check(repo, args.role)
        evidence.record["registry_lock_checksums"] = lock_registry(repo)
        require(sys.platform == "linux", "this actual gate contract requires Linux")
        cpus = sorted(os.sched_getaffinity(0))
        evidence.record["qualification_cpus"] = cpus
        require(len(cpus) >= 2, "fixed affinity contract requires at least two available CPUs")
        default_target = target / "full-default"
        evidence.record["environment"] = {"full-default": configure_o0(default_target)}
        evidence.stage("manifest-before", [sys.executable, "tools/source_manifest.py", "check"], repo, 120)
        version = evidence.stage("rustc-version", ["rustc", "+1.100.0", "-Vv"], repo, 60)
        rustc = (version / "runner.stdout.log").read_text()
        require("release: 1.100.0\n" in rustc and "0ef1bc386" in rustc, "unexpected actual compiler")
        evidence.record["rustc"] = rustc
        version = evidence.stage("cargo-version", ["cargo", "+1.100.0", "-V"], repo, 60)
        evidence.record["cargo"] = (version / "runner.stdout.log").read_text()
        format_files = sorted({path for leaf in source_pins()["arms"].values()
                               for path in leaf["files"] if path.endswith(".rs")})
        evidence.stage("format", ["rustfmt", "+1.100.0", "--edition", "2024", "--check", "--config", "skip_children=true", *format_files], repo, 60)
        directory = evidence.stage("default-build", ["cargo", "+1.100.0", "test", "--locked", "-p",
            "nazo-state-server", "--lib", "--no-run", "--message-format=json-render-diagnostics", "-vv"], repo, 45 * 60)
        build = cargo_contract(directory, repo, default_target)
        evidence.record["builds"] = {"full-default": build}
        executable = evidence.keep_elf("full-default-server-lib-test", build["executable_rows"][0]["executable"], default_target)
        listed = evidence.stage("oracle-roster", [str(executable), "--list", "--format=terse"], repo, 60)
        names = sorted(line.removesuffix(": test") for line in (listed / "runner.stdout.log").read_text().splitlines()
                       if line.endswith(": test"))
        require(len(names) == len(set(names)), "actual inventory has duplicate tests")
        evidence.record["actual_full_inventory"] = names
        selected = sorted(name for name in names if name.startswith((WORK_PREFIX, LIFECYCLE_PREFIX))
                          or name == EMBEDDED_NAME)
        evidence.record["actual_oracle_roster"] = selected
        require(selected == sorted(TEST_NAMES), "actual ELF lacks the exact sixteen frozen targets")
        for name in TEST_NAMES:
            try:
                actual_test(evidence, repo, executable, name)
            except BaseException as error:
                evidence.failure(name, error)
            if evidence.interrupted or not evidence.quiescent():
                break
        require(evidence.quiescent(), "cannot inspect artifacts while any owned writer is uncertain")
        no_lua_target = target / "without-lua"
        evidence.record["environment"]["without-lua"] = configure_o0(no_lua_target)
        directory = evidence.stage("no-lua-build", ["cargo", "+1.100.0", "build", "--locked", "-p",
            "nazo-state-server", "--lib", "--bin", "nazo-state-server", "--no-default-features",
            "--features", ",".join(NO_LUA_SERVER_FEATURES),
            "--message-format=json-render-diagnostics", "-vv"], repo, 30 * 60)
        no_lua = cargo_contract(directory, repo, no_lua_target, no_lua=True)
        evidence.record["builds"]["without-lua"] = no_lua
        evidence.keep_elf("without-lua-server-bin", no_lua["executable_rows"][0]["executable"], no_lua_target)
        evidence.record["actual_no_lua_builds"] = 1
        evidence.record["no_lua_product_executions"] = 0
        for label, body in evidence.record["elf_bodies"].items():
            require(identity(body["actual_path"]) == body["body"], "actual ELF changed after tests: " + label)
        evidence.record["source_after"] = source_check(repo, args.role)
        require(evidence.record["source_before"] == evidence.record["source_after"], "source changed during gate")
        evidence.stage("manifest-after", [sys.executable, "tools/source_manifest.py", "check"], repo, 120)
        require(len(evidence.record["test_runs"]) == 16 and all(row["complete"] for row in evidence.record["test_runs"]),
                "incomplete sixteen-target actual execution roster")
        evidence.record["actual_passed_tests"] = sum(row["passed"] for row in evidence.record["test_runs"])
        evidence.record["actual_target_refutations"] = sum(row["refutation_reproduced"] for row in evidence.record["test_runs"])
        require((evidence.record["actual_passed_tests"], evidence.record["actual_target_refutations"])
                == ((15, 1) if args.role == "parent" else (16, 0)), "actual outcomes differ from fixed gate contract")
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
