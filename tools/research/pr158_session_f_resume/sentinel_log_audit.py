#!/usr/bin/env python3
"""Read one frozen Sentinel regression; never compile, execute tests, or edit inputs."""
import argparse
import hashlib
import json
from pathlib import Path
import re
import subprocess


GROUPS = {
    "incarnation_tests": ("NAZO_SENTINEL_INCARNATION_ORACLE", (
        "remove_readd_between_snapshots_replaces_same_auth_peers_and_timers",
        "stale_node_quorum_and_subscription_results_cannot_enter_readded_monitor")),
    "peer_identity_tests": ("NAZO_SENTINEL_PEER_IDENTITY_ORACLE", (
        "same_address_monitors_each_receive_health_and_info",
        "same_address_monitors_keep_auth_rename_and_connection_reuse")),
    "timeout_tests": ("NAZO_SENTINEL_TIMEOUT_ORACLE", (
        "promoted_reconfiguration_completes_before_timeout",
        "promoted_timeout_keeps_committed_topology_and_reopen_agreement",
        "promoted_timeout_save_failure_preserves_durable_recovery_target",
        "unpromoted_timeout_aborts_without_publishing_candidate")),
}
WRAPPERS = {f"sentinel::monitor::{group}::{name}"
            for group, (_, names) in GROUPS.items() for name in names}
PAYLOAD_TEST = ("sentinel::scripts::lifecycle_tests::"
                "monitor_panic_payload_follows_script_reap_and_terminal_publication")
PAYLOAD_ORACLE_SHA256 = "99b425b8bec172247d9bcf11096d8f90e0c3b23b41c72035c97e8e526b204259"
LABELS = [
    "stale node health/INFO/discovery and persistence",
    "old peer cannot read a new owner's HELLO for publication",
    "old quorum result cannot populate a new monitor peer",
    "old group cannot reread the new monitor for a quorum RPC",
    "old subscription cannot update replacement owner",
    "subscription cannot update a replacement payload target",
]
WRAPPER_BODY = '''fn isolated(name: &str, run: impl FnOnce()) {
    const KEY: &str = "@KEY@";
    if std::env::var(KEY).as_deref() == Ok(name) { run(); return; }
    let status = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", &format!("sentinel::monitor::@GROUP@::{name}"), "--nocapture",])
        .env(KEY, name).env("RUST_TEST_THREADS", "1").status().unwrap();
    assert!(status.success(), "isolated Sentinel oracle {name}: {status}");
}'''
TEST = re.compile(r"test (\S+) \.\.\.(?: (.*))?")
SUMMARY = re.compile(r"test result: (ok|FAILED)\. (\d+) passed; (\d+) failed; "
                     r"(\d+) ignored; (\d+) measured; (\d+) filtered out; finished in ([0-9.]+)s")


def require(ok, message):
    if not ok:
        raise ValueError(message)


def identity(path):
    with path.open("rb") as stream:
        return {"bytes": path.stat().st_size,
                "sha256": hashlib.file_digest(stream, "sha256").hexdigest()}


def successful(receipt, label):
    require(receipt.get("returncode") == 0 and receipt.get("timed_out") is False
            and not receipt.get("cleanup_error") and not receipt.get("exception"), label + " failed")
    require(0 <= receipt["elapsed_seconds"] <= receipt["timeout_seconds"], label + " exceeded timeout")


def parse_stdout(text, selected, total):
    rows = [(i, line.rstrip()) for i, line in enumerate(text.splitlines(), 1) if line.strip()]
    cursor, outer, children = 0, [], []

    def take(expected=None):
        nonlocal cursor
        require(cursor < len(rows), "truncated stdout")
        row = rows[cursor]
        cursor += 1
        require(expected is None or row[1] == expected, f"unexpected stdout line {row[0]}")
        return row

    def entry():
        number, line = take()
        match = TEST.fullmatch(line)
        require(match is not None, f"missing test entry at line {number}")
        return number, match[1], match[2] or ""

    def summary(passed, filtered):
        number, line = take()
        match = SUMMARY.fullmatch(line)
        require(match is not None, f"missing summary at line {number}")
        values = [int(match[i]) for i in range(2, 7)]
        require(match[1] == "ok" and values == [passed, 0, 0, 0, filtered],
                f"nonpassing or mismatched summary at line {number}")
        require(float(match[7]) >= 0, "invalid duration")
        return {"line": number, "passed": passed, "failed": 0, "ignored": 0,
                "measured": 0, "filtered_out": filtered}

    take(f"running {len(selected)} tests")
    for _ in selected:
        outer_line, name, tail = entry()
        require(name in selected and name not in outer, "unknown/duplicate outer test: " + name)
        outer.append(name)
        if name not in WRAPPERS:
            require(tail == "ok", "outer test did not complete: " + name)
            continue
        require(tail == "", "wrapper has no nested start boundary: " + name)
        take("running 1 test")
        child_line, child_name, child_tail = entry()
        require(child_name == name, "nested child differs from its --exact wrapper")
        diagnostics = []
        if child_tail != "ok":
            if child_tail:
                diagnostics.append(child_tail)
            while cursor < len(rows) and rows[cursor][1] != "ok":
                diagnostics.append(take()[1])
            take("ok")
        if name.endswith("remove_readd_between_snapshots_replaces_same_auth_peers_and_timers"):
            require(len(diagnostics) == 1 and re.fullmatch(
                r"same-auth ABA: fresh_info=true closed=true old=Observations \{.*\} next=Observations \{.*\}",
                diagnostics[0]), "missing/unknown same-auth diagnostic")
        elif name.endswith("stale_node_quorum_and_subscription_results_cannot_enter_readded_monitor"):
            require(diagnostics == [f"incarnation oracle: {label}: true" for label in LABELS],
                    "missing/unknown incarnation diagnostic")
        else:
            require(not diagnostics, "unknown child stdout")
        inner_summary = summary(1, total - 1)
        outer_done, _ = take("ok")
        children.append({"name": name, "outer_line": outer_line, "child_line": child_line,
                         "outer_completed_line": outer_done, "summary": inner_summary})
    outer_summary = summary(len(selected), total - len(selected))
    require(cursor == len(rows), "extra stdout after outer summary")
    require(set(outer) == set(selected) and {c["name"] for c in children} == WRAPPERS,
            "missing outer test or known child wrapper")
    require(len(children) == 8, "wrong nested wrapper count")
    return {"outer_tests": outer, "outer_summary": outer_summary, "children": children}


def parse_stderr(text, payload_oracle=False):
    expected = {
        ("nazo-sentinel", "lifecycle_tests.rs", "controlled sentinel monitor failure"),
        ("sentinel::scripts::lifecycle_tests::poisoned_script_queue_drop_reaps_the_owned_process",
         "script_lifecycle_tests.rs", "controlled Sentinel queue poison"),
        ("sentinel::scripts::lifecycle_tests::poisoned_script_queue_stop_and_join_reaps_the_owned_process",
         "script_lifecycle_tests.rs", "controlled Sentinel queue poison"),
    }
    if payload_oracle:
        expected.add(("nazo-sentinel", "script_lifecycle_tests.rs", "Box<dyn Any>"))
    header = re.compile(r"thread '([^']+)' (?:\(\d+\) )?panicked at "
                        r"crates/nazo-state-server/src/sentinel/([^:]+):\d+:\d+:")
    lines = [line for line in text.splitlines() if line.strip()]
    seen, i = [], 0
    while i < len(lines):
        match = header.fullmatch(lines[i])
        require(match is not None and i + 1 < len(lines), "invalid stderr panic/output")
        observation = (match[1], match[2], lines[i + 1])
        require(observation in expected and observation not in seen,
                "unknown or duplicate stderr panic/site/message")
        seen.append(observation)
        i += 2
        while i < len(lines) and not lines[i].startswith("thread '"):
            require(re.fullmatch(r"stack backtrace:|\s+\d+: .+|\s+at .+|note: .+", lines[i]),
                    "unknown stderr after controlled panic")
            i += 1
    require(set(seen) == set(expected), "missing controlled panic observation")
    return seen


def wrapper_sources(source, cwd):
    require(re.fullmatch(r"[0-9a-f]{40}", source["commit"]), "invalid frozen source SHA")
    records = {}
    for group, (key, names) in GROUPS.items():
        path = f"crates/nazo-state-server/src/sentinel/{group}.rs"
        body = subprocess.check_output(["git", "-C", cwd, "show", source["commit"] + ":" + path],
                                       timeout=30)
        digest = {"bytes": len(body), "sha256": hashlib.sha256(body).hexdigest()}
        require(digest == source["inputs"][path], "wrapper differs from compiled source receipt")
        text = body.decode()
        match = re.search(r"fn isolated\(name: &str, run: impl FnOnce\(\)\) \{.*?\n\}", text, re.S)
        wanted = WRAPPER_BODY.replace("@KEY@", key).replace("@GROUP@", group)
        require(match and re.sub(r"\s+", "", match[0]) == re.sub(r"\s+", "", wanted),
                "unrecognized isolation/exit contract: " + path)
        for name in names:
            require(re.search(r"#\[test\]\s*fn " + name + r'\(\)\s*\{\s*isolated\(\s*"' + name + '"', text),
                    "test no longer invokes its named wrapper: " + name)
        records[path] = {**digest, "wrapper_sha256": hashlib.sha256(match[0].encode()).hexdigest(),
                         "environment_guard": key, "test_names": list(names)}
    return records


def audit(run, report):
    case = run / "sentinel-regression"
    paths = [case / n for n in ("command.json", "result.json", "stdout.log", "stderr.log")]
    paths += [run / "list" / n for n in ("command.json", "tests.json", "stdout.log", "stderr.log")]
    paths += [run / "source.json", run / "build/artifact.json"]
    before = {str(p.relative_to(run)): identity(p) for p in paths}
    report["input_hashes"] = before
    read = lambda p: json.loads(p.read_text())
    command, original, source, artifact = (read(p) for p in (case / "command.json", case / "result.json",
                                                           run / "source.json", run / "build/artifact.json"))
    listing, names = read(run / "list/command.json"), read(run / "list/tests.json")
    successful(command, "outer regression")
    successful(listing, "actual test listing")
    elf = artifact["executable"]
    require(command["command"] == [elf, "sentinel::", "--nocapture", "--test-threads=1", "--color=never"],
            "unexpected regression command")
    require(listing["command"] == [elf, "--list", "--color=never"], "listing used another ELF/options")
    require(not (run / "list/stderr.log").read_text().strip(), "listing emitted unexpected stderr")
    require(isinstance(names, list) and len(names) == len(set(names)), "duplicate/invalid test list")
    listed = (run / "list/stdout.log").read_text().strip().splitlines()
    require(listed[-1] == f"{len(names)} tests, 0 benchmarks", "test list total differs")
    listed_names = [line[:-6] for line in listed[:-1] if line.endswith(": test")]
    require(all(not line or line.endswith(": test") for line in listed[:-1])
            and sorted(listed_names) == sorted(names), "raw listing differs from tests.json")
    selected = sorted(name for name in names if name.startswith("sentinel::"))
    payload_oracle = PAYLOAD_TEST in selected
    require(len(selected) == 23 + int(payload_oracle) and WRAPPERS <= set(selected),
            "unexpected Sentinel test selection")
    if payload_oracle:
        path = "crates/nazo-state-server/src/sentinel/script_lifecycle_tests.rs"
        body = subprocess.check_output(["git", "-C", command["cwd"], "show",
                                        source["commit"] + ":" + path], timeout=30)
        digest = {"bytes": len(body), "sha256": hashlib.sha256(body).hexdigest()}
        require(digest == source["inputs"][path]
                and digest["sha256"] == PAYLOAD_ORACLE_SHA256,
                "unrecognized additional payload oracle")
    require(original["command"] == command and original["selected_tests"] == selected,
            "original result no longer matches command/test selection")
    wrappers = wrapper_sources(source, command["cwd"])
    stdout, stderr = (case / "stdout.log").read_text(), (case / "stderr.log").read_text()
    parsed, panics = parse_stdout(stdout, selected, len(names)), parse_stderr(stderr, payload_oracle)
    controls = {
        "missing_outer": stdout.replace(f"test {selected[0]} ... ok", "", 1),
        "duplicate_outer": stdout.replace(f"test {selected[0]} ... ok", f"test {selected[0]} ... ok\ntest {selected[0]} ... ok", 1),
        "unknown_test": stdout.replace(selected[0], "sentinel::unknown::case", 1),
        "wrong_nested_count": stdout.replace("running 1 test", "running 2 tests", 1),
        "child_failure": stdout.replace("1 passed; 0 failed", "0 passed; 1 failed", 1),
        "child_filter": stdout.replace(f"{len(names)-1} filtered out", "0 filtered out", 1),
        "outer_filter": stdout.replace(f"{len(names)-len(selected)} filtered out", "0 filtered out", 1),
        "extra_output": stdout + "UNKNOWN_OUTPUT\n",
    }
    for name, changed in controls.items():
        require(changed != stdout, "negative parser control did not mutate input: " + name)
        try:
            parse_stdout(changed, selected, len(names))
        except ValueError:
            continue
        raise ValueError("parser accepted negative control: " + name)
    try:
        successful({**command, "timed_out": True}, "timeout negative control")
    except ValueError:
        pass
    else:
        raise ValueError("parser accepted timeout receipt")
    stderr_controls = {
        "duplicate_panic": stderr + stderr,
        "unknown_panic": stderr.replace("controlled sentinel monitor failure", "unknown panic", 1),
    }
    for name, changed in stderr_controls.items():
        require(changed != stderr, "stderr control did not mutate input: " + name)
        try:
            parse_stderr(changed, payload_oracle)
        except ValueError:
            continue
        raise ValueError("parser accepted stderr control: " + name)
    require(before == {str(p.relative_to(run)): identity(p) for p in paths}, "original inputs changed")
    return {"passed": True, "original_result_passed": original["passed"], "original_reader_error": original.get("error"),
            "original_inputs_unchanged": True, "input_hashes": before, "source_commit": source["commit"],
            "source_tree": source["tree"], "elf": {"path": elf, **artifact["elf"]},
            "profile": artifact["artifact"]["profile"], "features": artifact["artifact"]["features"],
            "codegen": artifact["rustc"]["codegen"], "command_receipt": command,
            "actual_test_count": len(names), "selected_count": len(selected), **parsed,
            "expected_controlled_panics": panics, "wrapper_sources": wrappers,
            "child_exit_check": "same-ELF --exact via source-bound current_exe/status.success(), matched child and outer ok; no separate child receipt",
            "child_timeout_seconds": None, "outer_timeout_seconds": command["timeout_seconds"],
            "timeout_scope": "existing outer command boundary; wrappers have no independent child deadline",
            "negative_parser_controls_rejected": [*controls, "timeout_receipt", *stderr_controls]}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--run-dir", type=Path, required=True)
    parser.add_argument("--output", type=Path)
    args = parser.parse_args()
    run = args.run_dir.resolve()
    output = args.output.resolve() if args.output else run / "sentinel-regression/nested-audit.json"
    require(not output.exists(), "audit output already exists; choose a new independent path")
    report = {"schema": "pr158-f-sentinel-nested-log-audit-v1", "passed": False,
              "run_directory": str(run), "auditor": identity(Path(__file__)),
              "product_reruns": 0, "original_results_rewritten": False,
              "scope": "one-level Sentinel stdout attribution only; no original gate rewrite or performance claim"}
    try:
        report.update(audit(run, report))
    except Exception as error:
        report["error"] = repr(error)
        if "input_hashes" in report:
            report["original_inputs_unchanged"] = all(
                identity(run / name) == digest for name, digest in report["input_hashes"].items())
    with output.open("x") as target:
        json.dump(report, target, indent=2, sort_keys=True)
        target.write("\n")
    print(json.dumps({"passed": report["passed"], "output": str(output), "selected": report.get("selected_count"),
                      "children": len(report.get("children", [])), "error": report.get("error")}))
    return 0 if report["passed"] else 1


if __name__ == "__main__":
    raise SystemExit(main())
