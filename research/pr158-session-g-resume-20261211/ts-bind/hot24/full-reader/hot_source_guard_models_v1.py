#!/usr/bin/env python3
"""Focused independent synthetic guards for the Hot source reader.

Only in-memory command/compiler receipts are used. No product, artifact, Git,
network, process, or measurement is executed. The target reader is hash-pinned
before import. This file does not run the author's larger model suite.
"""
import argparse
import copy
import datetime as dt
import hashlib
import importlib.util
import json
from pathlib import Path
import sys

sys.dont_write_bytecode = True

EVIDENCE_SHA = "cca917cfcce749f9fe94f625c680d0ed5b42f2f9440c560243920042a63a1c14"
ROOT = "/synthetic/output"
WORK = "/synthetic/work"
STUDY = "/synthetic/study"
ALLOWED = [2, 4, 6, 8]


def packed(value):
    return json.dumps(value, sort_keys=True, allow_nan=False).encode()


def digest(body):
    return dict(bytes=len(body), sha256=hashlib.sha256(body).hexdigest())


class MemoryEvidence:
    """Small synthetic JSONs with actual serialized byte identities."""
    def __init__(self, values):
        self.values = {name: packed(value) for name, value in values.items()}
        self.names = tuple(sorted(self.values))

    def json(self, name):
        return json.loads(self.values[name])

    def body(self, name):
        return digest(self.values[name])


class Cases:
    def __init__(self):
        self.rows = []
        self.failures = []

    def run(self, name, operation, expected_error=()):
        try:
            result = operation()
        except Exception as error:
            row = dict(name=name, error=repr(error), error_type=type(error).__name__)
            if isinstance(error, ValueError) and expected_error and any(
                text in str(error) for text in expected_error
            ):
                row.update(passed=True, rejected=True, matched_error_guard=list(expected_error))
                self.rows.append(row)
            else:
                row.update(passed=False, expected_error=list(expected_error))
                self.failures.append(row)
            return
        if expected_error:
            self.failures.append(dict(name=name, passed=False, error="invalid synthetic input accepted",
                                      expected_error=list(expected_error)))
        else:
            self.rows.append(dict(name=name, passed=True, rejected=False, result=result))


def compiler_case(source, change=None):
    source_root = WORK + "/source"
    target_root = WORK + "/target"
    receipt = "builds/baseline/rustc-argv/server.json"
    options = ["opt-level=3", "lto=thin", "codegen-units=1", "debuginfo=1", "extra-filename=-f00"]
    argv = ["/synthetic/toolchain/rustc", "--crate-name", "nazo_state_server",
            "crates/nazo-state-server/src/main.rs"]
    for value in options:
        argv += ["-C", value]
    argv += ["--cfg", 'feature="default"', "--out-dir", target_root + "/release/deps"]
    raw = dict(argv=argv, cwd=source_root, environment={"CARGO_TARGET_DIR": target_root})
    cargo = dict(target=dict(name="nazo-state-server", kind=["bin"],
                             src_path=source_root + "/crates/nazo-state-server/src/main.rs"),
                 manifest_path=source_root + "/crates/nazo-state-server/Cargo.toml",
                 profile=dict(opt_level="3", debuginfo=1, debug_assertions=False, test=False),
                 filenames=[target_root + "/release/nazo-state-server"],
                 executable=target_root + "/release/nazo-state-server")
    body = dict(bytes=16, sha256="a" * 64)
    binding = dict(role="server", actual_cwd=source_root, source_root=source_root,
                   actual_source=cargo["target"]["src_path"], original_manifest=cargo["manifest_path"],
                   target_root=target_root, actual_out_dir=target_root + "/release/deps",
                   output=dict(actual_rustc_output=target_root + "/release/deps/nazo_state_server-f00",
                               cargo_output=cargo["executable"], actual_body=body,
                               cargo_body=body, same_inode=False))
    summary = dict(receipt=ROOT + "/" + receipt, actual_codegen_options=options,
                   effective_codegen={"opt-level": "3", "lto": "thin", "codegen-units": "1",
                                      "debuginfo": "1", "extra-filename": "-f00"},
                   actual_cfg=['feature="default"'], exact_features=["default"],
                   resolved_source=cargo["target"]["src_path"], linked=True, source_binding=binding)
    state = dict(toolchain={"path": "/synthetic/toolchain/rustc"}, compiler_receipts={"server": summary})
    if change:
        change(raw, cargo, state)
    # Identity follows the mutated original bytes. Negative cases must fail on
    # the concrete semantic guard, never because a receipt hash was left stale.
    summary.update(digest(packed(raw)))
    audit = source.Sources(MemoryEvidence({receipt: raw}), None, {})
    audit.work, audit.output_root = WORK, ROOT
    audit.cfg = {"products": {"server_features_exact_default": ["default"]}}
    result = audit.actual_compiler("baseline", "server", state, cargo, {receipt: raw})
    if result != body:
        raise AssertionError("valid compiler model lost the original output identity")
    return dict(checks=audit.checks, actual_output_identity=result)


def command_record(arm, *, outer=True):
    number = 101 if arm == "baseline" else 201
    if outer:
        return dict(argv=["taskset", "-c", "2,4,6,8", "/synthetic/python3", "build.py", arm],
                    cwd=STUDY, started_ns=100, ended_ns=1000, pid=number,
                    exit_code=0, timed_out=False, own_process_group=True,
                    inherited_process_group=None, affinity_cpus=list(ALLOWED))
    return dict(argv=["cargo", "+1.100.0", "build"], cwd=WORK + "/source",
                started_ns=200, ended_ns=800, pid=number + 1,
                exit_code=0, timed_out=False, own_process_group=False,
                inherited_process_group=number, affinity_cpus=None)


def command_evidence(records):
    values = {}
    for folder, completed in records.items():
        launch = {key: value for key, value in completed.items()
                  if key not in ("ended_ns", "exit_code", "timed_out")}
        values[folder + "/command.json"] = launch
        values[folder + "/completion.json"] = completed
    return MemoryEvidence(values)


def inner_case(source, change=None, arm="baseline"):
    outer_name = "commands/build-" + arm
    inner_name = "builds/" + arm + "/cargo-build"
    outer, inner = command_record(arm), command_record(arm, outer=False)
    if change:
        change(outer, inner)
    audit = source.Sources(command_evidence({outer_name: outer, inner_name: inner}), None, {})
    audit.work, audit.output_root, audit.study_root = WORK, ROOT, STUDY
    audit.command(outer_name, own_group=True, cwd=STUDY)
    audit.command(inner_name, own_group=False, cwd=WORK + "/source",
                  expected=["cargo", "+1.100.0", "build"])
    return dict(checks=audit.checks, arm=arm, inherited_process_group=inner["inherited_process_group"])


def affinity_case(source, change=None):
    records = {"commands/build-" + arm: command_record(arm) for arm in ("baseline", "candidate")}
    cfg = dict(allowed_cpus=list(ALLOWED), affinity=dict(controller=[8], coordinator=[2], peer=[4], client=[6]))
    if change:
        change(records, cfg)
    audit = source.Sources(command_evidence(records), None, {})
    audit.work, audit.output_root, audit.study_root = WORK, ROOT, STUDY
    for name in records:
        audit.command(name, own_group=True, cwd=STUDY)
    audit.verify_build_affinity(cfg)
    return dict(checks=audit.checks, allowed_cpus=cfg["allowed_cpus"], controller=cfg["affinity"]["controller"])


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--reader", type=Path, required=True)
    parser.add_argument("--reader-sha256", required=True)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    if args.output.exists():
        raise ValueError("new original model output required")
    source_bytes = args.reader.read_bytes()
    evidence = args.reader.with_name("hot_evidence_v1.py")
    evidence_bytes = evidence.read_bytes()
    if digest(source_bytes)["sha256"] != args.reader_sha256 or digest(evidence_bytes)["sha256"] != EVIDENCE_SHA:
        raise ValueError("exact reviewed reader/dependency body required before import")
    sys.path.insert(0, str(args.reader.parent))
    spec = importlib.util.spec_from_file_location("focused_hot_source", args.reader)
    source = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(source)
    tests = Cases()
    tests.run("unchanged actual Cargo/rustc compiler receipt", lambda: compiler_case(source))
    def compact_declared(raw, cargo, state):
        index = raw["argv"].index("--cfg")
        raw["argv"][index:index + 2] = ['--cfg=feature="default"']
    tests.run("declared feature using compact cfg syntax", lambda: compiler_case(source, compact_declared))
    tests.run("extra feature using compact cfg syntax", lambda: compiler_case(source,
              lambda raw, cargo, state: raw["argv"].append('--cfg=feature="extra"')),
              ("exact complete default feature closure",))
    # Labels are restricted to the actual semantic guard family; unrelated
    # KeyError, fixture errors or stale body identities never count as rejects.
    for flag in ("debug-assertions", "lto"):
        for tokens in (["-C" + flag], ["-C", flag]):
            tests.run("later bare codegen flag " + " ".join(tokens),
                      lambda items=tokens: compiler_case(source, lambda raw, cargo, state: raw["argv"].extend(items)),
                      ("bare", "explicit actual -C", "actual release debug assertions disabled", "actual linked service thin LTO"))
    tests.run("baseline inner build group and interval", lambda: inner_case(source))
    tests.run("candidate inner build group and interval", lambda: inner_case(source, arm="candidate"))
    tests.run("inner exact enclosing interval boundary", lambda: inner_case(source,
              lambda outer, inner: inner.update(started_ns=outer["started_ns"], ended_ns=outer["ended_ns"])))
    tests.run("positive but foreign inner process group", lambda: inner_case(source,
              lambda outer, inner: inner.update(inherited_process_group=outer["pid"] + 40)),
              ("process group", "process-group", "PGID", "parent PID"))
    tests.run("inner begins before its outer build", lambda: inner_case(source,
              lambda outer, inner: inner.update(started_ns=outer["started_ns"] - 1)),
              ("interval", "lifetime", "enclosing", "outer build"))
    tests.run("inner ends after its outer build", lambda: inner_case(source,
              lambda outer, inner: inner.update(ended_ns=outer["ended_ns"] + 1)),
              ("interval", "lifetime", "enclosing", "outer build"))
    tests.run("build binds full allowed CPUs, not controller alone", lambda: affinity_case(source))
    def wrong_report(records, cfg):
        records["commands/build-baseline"]["affinity_cpus"] = [8]
    tests.run("baseline reported controller-only build CPU set", lambda: affinity_case(source, wrong_report),
              ("affinity", "allowed", "CPU", "cpus"))
    def wrong_argv(records, cfg):
        records["commands/build-candidate"]["argv"][2] = "2,4,6"
    tests.run("candidate taskset drops one allowed CPU", lambda: affinity_case(source, wrong_argv),
              ("taskset", "affinity", "allowed", "CPU", "cpus"))
    def different_actual_set(records, cfg):
        records["commands/build-candidate"]["argv"][2] = "2,4,6,9"
        records["commands/build-candidate"]["affinity_cpus"] = [2, 4, 6, 9]
    tests.run("mutually agreeing candidate records still outside frozen allowed set",
              lambda: affinity_case(source, different_actual_set), ("taskset", "affinity", "allowed", "CPU", "cpus"))
    def no_taskset(records, cfg):
        records["commands/build-baseline"]["argv"] = records["commands/build-baseline"]["argv"][3:]
    tests.run("affinity receipt without actual taskset invocation", lambda: affinity_case(source, no_taskset),
              ("taskset", "affinity", "allowed", "CPU", "cpus"))
    report = dict(schema="session-g.ts-hot.source-guard-focused-synthetic.v1", created_at_utc=dt.datetime.now(dt.timezone.utc).isoformat(),
                  author="session G / hll_topk_checkpoint", passed=not tests.failures,
                  cases=tests.rows, failures=tests.failures, total_cases=len(tests.rows) + len(tests.failures),
                  expected_rejections=sum(row.get("rejected", False) for row in tests.rows),
                  reader=dict(path=str(args.reader), **digest(source_bytes)),
                  dependency=dict(path=str(evidence), **digest(evidence_bytes)),
                  model=dict(path=str(Path(__file__)), **digest(Path(__file__).read_bytes())),
                  actual_hot_data_read=False, product_executed=False, measurements_rerun=False,
                  old_model_suite_rerun=False, synthetic_receipts_only=True,
                  prior_review_erratum="The v1 blocking review said controller affinity for builds; the frozen producer uses the full allowed CPU set for builds, and controller affinity only for measurement stages. These focused guards bind that actual frozen distinction.",
                  scope="Narrow reader guards only; not independent whole-study acceptance or compiler/product type checking.")
    args.output.parent.mkdir(parents=True, exist_ok=True)
    with args.output.open("x") as stream:
        stream.write(json.dumps(report, sort_keys=True, indent=2, allow_nan=False) + "\n")
    print(json.dumps({key: report[key] for key in ("passed", "total_cases", "expected_rejections", "failures")}))
    return 0 if report["passed"] else 1


if __name__ == "__main__":
    sys.exit(main())
