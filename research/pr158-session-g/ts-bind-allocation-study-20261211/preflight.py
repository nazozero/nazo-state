#!/usr/bin/env python3
"""Read-only source checks and pure Python models. Never install, compile or run Rust."""
import argparse
import ast
import hashlib
import importlib.util
import json
from pathlib import Path
import subprocess
import sys
import tempfile

sys.dont_write_bytecode = True
HERE = Path(__file__).resolve().parent


def module(name, path):
    spec = importlib.util.spec_from_file_location(name, path)
    value = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(value)
    return value


def run(args):
    if args.output.exists() or args.output.resolve().is_relative_to(args.repo.resolve()):
        raise AssertionError("Use a new external preparation receipt")
    args.output.parent.mkdir(parents=True, exist_ok=True)
    checks = []
    report = {"schema": "session-g.ts-bind.private-allocation-preflight.v1", "checks": checks,
              "local_rust_compilation": False, "product_execution": False, "measurement_performed": False,
              "complete_original_manifest_gate": "deferred to original checker in CI full checkout; no sparse-tree full-check success claimed",
              "candidate_accepted": False}
    def check(value, name):
        checks.append({"name": name, "passed": bool(value)})
        if not value:
            raise AssertionError(name)
    try:
        check(args.repo.resolve() == HERE.parents[2], "repo matches controller source root")
        for name in ("study.py", "install_overlay.py", "verify_trace.py", "verify_trace_v2.py", "preflight.py"):
            ast.parse((HERE / name).read_text())
            check(True, "Python AST parses: " + name)
        study = module("session_g_private_allocation_preflight_study", HERE / "study.py")
        contract = study.frozen()
        report["contract"] = study.proof.digest(HERE / "contract.json")
        report["controller"] = study.proof.digest(HERE / "study.py")
        report["payloads"] = {name: study.proof.digest(HERE / name) for name in contract["payload_sha256"]}
        check(contract["release_profile"] == {
            "toolchain": "1.100.0", "target": "x86_64-unknown-linux-gnu", "opt_level": 3,
            "lto": "thin", "codegen_units": 1, "debuginfo": 1,
            "source": "unchanged repository Cargo default release profile; actual server rustc last effective flags and cfg features checked; all workspace rustc argv retained"}, "frozen default release profile")
        check(contract["per_profile_exact_processes"] == {"ledger": 12, "private_trace": 8, "total": 20}, "12 independent ledger and 8 fresh trace processes per profile")
        check(contract["test_timeout_seconds"] == 90 and contract["extra_test_environment_required"] == {}, "bounded exact test command with no private environment switch")
        for arm, sha in (("parent", study.BASE), ("candidate", study.CANDIDATE)):
            check(study.proof.git(args.repo, "rev-parse", sha + "^{tree}") == contract["expected_trees"][arm], "native exact commit/tree: " + arm)
        check(study.proof.git(args.repo, "rev-parse", study.CANDIDATE + "^") == study.BASE, "candidate direct parent is frozen baseline")
        common_path = "crates/nazo-state-server/src/timeseries_cluster/bind_tests.rs"
        original = subprocess.check_output(["git", "-C", str(args.repo), "show", study.CANDIDATE + ":" + common_path])
        check(hashlib.sha256(original).hexdigest() == "50c430ede1f4f770b63aa96819c99c77fe19a7bf59b967e29f5502f7084ff380", "original common test bytes fixed at final checked source")
        text = (HERE / "instrumented_bind_tests.rs").read_text()
        suffix = '\n#[cfg(target_os = "linux")]\ninclude!("full_first_use_fixture.rs");\n'
        check(text.endswith(suffix), "single Linux private fixture include")
        restored = text.removesuffix(suffix)
        for new, old in (
            ("alloc::{GlobalAlloc, Layout},", "alloc::{GlobalAlloc, Layout, System},"),
            ("super::first_use_meter::system_alloc(layout, false)", "System.alloc(layout)"),
            ("super::first_use_meter::system_alloc(layout, true)", "System.alloc_zeroed(layout)"),
            ("super::first_use_meter::system_dealloc(pointer, layout)", "System.dealloc(pointer, layout)"),
            ("super::first_use_meter::system_realloc(pointer, layout, size)", "System.realloc(pointer, layout, size)"),
        ):
            check(restored.count(new) == 1, "unique original allocator forwarding substitution: " + new)
            restored = restored.replace(new, old, 1)
        check(restored.encode() == original, "reversing only forwarding/include restores exact nine-test common file")
        check(text.count("#[global_allocator]") == 1, "one existing global allocator")
        meter = (HERE / "first_use_meter_v2.rs").read_text()
        fixture = (HERE / "full_first_use_fixture_v2.rs").read_text()
        import re
        names = re.findall(r"#\[test\]\s*fn ([a-z_0-9]+)\(", meter)
        check(tuple("timeseries_cluster::first_use_meter::tests::" + x for x in names) == study.LEDGER_TESTS, "six exact ledger tests match compiled plan")
        check(re.findall(r"#\[test\]\s*fn ([a-z_0-9]+)\(", fixture) == [study.MAIN_TEST.rsplit("::", 1)[1]], "one private lifecycle trace exact test")
        check("private_error_task_callbacks_completed" in fixture and "TS.MGET wrong-arity replies" in fixture, "genuine private arity-error oracle and narrow scope retained")
        values = {}
        for node in ast.parse((HERE / "install_overlay.py").read_text()).body:
            if isinstance(node, ast.Assign):
                for target in node.targets:
                    if isinstance(target, ast.Name) and target.id in ("BASE", "CANDIDATE", "FROZEN"):
                        values[target.id] = ast.literal_eval(node.value)
        check(values["BASE"] == study.BASE and values["CANDIDATE"] == study.CANDIDATE, "installer exact product identity agrees")
        for name, digest in values["FROZEN"].items():
            check(study.proof.digest(HERE / name)["sha256"] == digest, "installer frozen payload: " + name)
        workflow = (args.repo / ".github/workflows/session-g-ts-bind-allocation-study.yml").read_text()
        if contract["execution_enabled"]:
            check(isinstance(contract["activation_receipt"], dict), "enabled execution has explicit review receipt")
            check("if: ${{ true }}" in workflow, "workflow enabled consistently with contract")
        else:
            check(contract["execution_enabled"] is False and "if: ${{ false }}" in workflow, "two execution locks remain disabled")
        check("branches: [research/pr158-session-g-ts-bind-allocation-study-20261211]" in workflow, "only dedicated branch push trigger")
        check("profile: [timeseries-only, full-service]" in workflow, "both independent logical runner profiles")
        check("if: always()" in workflow and "uses: actions/upload-artifact@v4" in workflow, "artifacts retained on failures")
        # Exercise only the inherited parser, with no compiler or executable.
        with tempfile.TemporaryDirectory(prefix="ts-bind-compiler-model-", dir=args.output.parent) as directory:
            folder = Path(directory)
            expected = "/synthetic/pinned/rustc"
            argv = [expected, "--crate-name", "nazo_state_server", "--test", "-C", "opt-level=3", "-C", "lto=thin", "-C", "codegen-units=1", "-C", "debuginfo=1", "--cfg", 'feature="timeseries"']
            receipt = folder / "invocation.json"
            receipt.write_text(json.dumps({"argv": argv}))
            study.proof.actual_compiler(folder, Path("/synthetic/test-elf"), expected, "timeseries")
            check(True, "actual compiler receipt parser positive model")
            for name, bad in (("tail-lto-override", argv + ["-C", "lto=off"]),
                              ("extra-service-feature", argv + ["--cfg", 'feature="cluster"']),
                              ("different-compiler-path", ["/synthetic/other/rustc", *argv[1:]])):
                receipt.write_text(json.dumps({"argv": bad}))
                try:
                    study.proof.actual_compiler(folder, Path("/synthetic/test-elf"), expected, "timeseries")
                except AssertionError:
                    check(True, "reject compiler model: " + name)
                else:
                    check(False, "reject compiler model: " + name)

        source, target = Path("/synthetic/source"), Path("/synthetic/target")
        outdir = target / "release/build/nazo-state-server/abcdef/out"
        executable = outdir / "nazo_state_server-abcdef"
        bound_receipt = {"cwd": str(source), "argv": ["/synthetic/pinned/rustc", "--crate-name", "nazo_state_server", "crates/nazo-state-server/src/lib.rs", "--test", "-C", "extra-filename=-abcdef", "--out-dir", str(outdir)], "environment": {"CARGO_TARGET_DIR": str(target)}}
        artifact = {"target": {"src_path": str(source / "crates/nazo-state-server/src/lib.rs")}, "manifest_path": str(source / "crates/nazo-state-server/Cargo.toml"), "executable": str(executable), "filenames": [str(executable)]}
        check(study.bind_compilation(bound_receipt, artifact, source, target, executable)["source_and_output_bound"], "actual source/output binding positive model with observed Cargo build/out layout")
        import copy
        for name in ("wrong-cwd", "wrong-rustc-source", "wrong-Cargo-source", "wrong-manifest", "wrong-target-env", "escaped-output-dir", "wrong-executable"):
            r, a = copy.deepcopy(bound_receipt), copy.deepcopy(artifact)
            if name == "wrong-cwd": r["cwd"] = "/synthetic/other-source"
            elif name == "wrong-rustc-source": r["argv"][3] = "crates/nazo-state-server/src/other.rs"
            elif name == "wrong-Cargo-source": a["target"]["src_path"] = "/synthetic/other-source/lib.rs"
            elif name == "wrong-manifest": a["manifest_path"] = "/synthetic/other-source/Cargo.toml"
            elif name == "wrong-target-env": r["environment"]["CARGO_TARGET_DIR"] = "/synthetic/other-target"
            elif name == "escaped-output-dir": r["argv"][-1] = "/synthetic/other-target/release/out"
            else: a["executable"] = str(outdir / "some-other-elf")
            try:
                study.bind_compilation(r, a, source, target, executable)
            except AssertionError:
                check(True, "reject source/output model: " + name)
            else:
                check(False, "reject source/output model: " + name)
        check(study.audit_process_succeeded({"exit_code": 0}, None), "successful audit process model")
        for name, completion, error in (("nonzero-after-JSON", {"exit_code": 1}, "failed"), ("timeout-after-JSON", {"exit_code": 0, "timed_out": True}, "timeout"), ("missing-completion", {}, None)):
            check(not study.audit_process_succeeded(completion, error), "reject audit process model: " + name)

        verifier = module("session_g_private_trace_preflight_verifier", HERE / "verify_trace_v2.py")
        report["synthetic_trace_model"] = verifier.full_self_check()
        check(report["synthetic_trace_model"]["raw_product_results_read"] is False, "trace model uses no product result")
        report.update(passed=True, execution_enabled=contract["execution_enabled"], assertions=len(checks))
    except Exception as error:
        report.update(passed=False, error=repr(error), assertions=len(checks))
    args.output.write_text(json.dumps(report, indent=2, sort_keys=True) + "\n")
    print(json.dumps({key: report.get(key) for key in ("passed", "assertions", "execution_enabled", "error", "product_execution", "measurement_performed")}))
    if not report["passed"]:
        raise SystemExit(1)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--repo", type=Path, default=HERE.parents[2])
    parser.add_argument("--output", type=Path, required=True)
    run(parser.parse_args())
