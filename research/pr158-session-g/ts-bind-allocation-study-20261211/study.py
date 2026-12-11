#!/usr/bin/env python3
"""Frozen private error-task all-thread Rust allocation facet; no performance acceptance."""
import argparse
import datetime as dt
import importlib.util
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import traceback

sys.dont_write_bytecode = True
HERE = Path(__file__).resolve().parent
BASE = "7b434a55b2d6718453ed5857234efed7c9eda8cb"
CANDIDATE = "0a457b40439fd92f8b18e8275fc6d7bb06031ebc"
PROOFS = HERE.parent / "ts-bind-study-20261211/study.py"
PROOFS_SHA = "cc843554c65f096ac144303e3d83de8f9768753055cd3f9eb9d841af36a6342e"
WRAPPER = PROOFS.with_name("rustc_receipt.py")
WRAPPER_SHA = "4f5599753e0b63fd8d35a176170fe764392a387ca87867057e7369abc23fa610"
PROFILES = {
    "timeseries-only": "timeseries",
    "full-service": "lua,json,search,replication,cluster,sentinel,vector,timeseries,probabilistic",
}
ORDERS = (("parent", "candidate"), ("candidate", "parent"),
          ("parent", "candidate"), ("candidate", "parent"))
MAIN_TEST = "timeseries_cluster::bind_tests::full_first_use_all_thread_allocation_lifecycle"
LEDGER_TESTS = tuple("timeseries_cluster::first_use_meter::tests::" + name for name in (
    "raw_trace_includes_failed_requests_zeroing_and_snapshot_boundaries",
    "raw_trace_capacity_exhaustion_is_a_visible_failed_prefix",
    "a_preexisting_free_does_not_hide_a_new_live_object",
    "resize_preserves_origin_and_failed_resize_preserves_the_old_object",
    "freeing_on_another_observer_scope_keeps_birth_classification",
    "capacity_and_unknown_pointer_failures_are_visible_and_tombstones_reusable",
))
LAYOUT = ("coordinator_size", "coordinator_alignment", "waiters_size", "waiters_alignment",
          "receiver_payload_size", "receiver_payload_alignment", "parent_coordinator_model_size")


def load_module(name, path):
    spec = importlib.util.spec_from_file_location(name, path)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


proof = load_module("private_allocation_inherited_proof", PROOFS)


def source_state(root):
    """Include ignored untracked files as well as all ordinary source paths."""
    names = set()
    for args in (("ls-files", "-z"), ("ls-files", "--others", "-z")):
        raw = subprocess.check_output(["git", "-C", str(root), *args])
        names.update(os.fsdecode(x) for x in raw.split(b"\0") if x)
    files = []
    for name in sorted(names):
        file = root / name
        if file.is_symlink() or not file.is_file():
            raise AssertionError(f"Unexpected source path kind: {name}")
        files.append({"path": name, **proof.digest(file)})
    return {"sha": proof.git(root, "rev-parse", "HEAD"),
            "status": proof.git(root, "status", "--porcelain=v1", "--untracked-files=all"),
            "files": files, "includes_ignored_untracked_files": True}


def frozen():
    contract = json.loads((HERE / "contract.json").read_text())
    if contract["baseline"] != BASE or contract["candidate"] != CANDIDATE:
        raise AssertionError("Exact product identity changed")
    if contract["profiles"] != PROFILES or contract["pair_orders"] != list(map(list, ORDERS)):
        raise AssertionError("Frozen feature or pair plan changed")
    if contract["ledger_tests"] != list(LEDGER_TESTS) or contract["trace_test"] != MAIN_TEST:
        raise AssertionError("Frozen exact test roster changed")
    if proof.digest(PROOFS)["sha256"] != PROOFS_SHA or proof.digest(WRAPPER)["sha256"] != WRAPPER_SHA:
        raise AssertionError("Inherited proof helpers changed")
    for name, expected in contract["payload_sha256"].items():
        if proof.digest(HERE / name)["sha256"] != expected:
            raise AssertionError(f"Frozen research payload changed: {name}")
    return contract


def capture_test(executable, expected, name, cwd, env, folder):
    if proof.digest(executable) != expected:
        raise AssertionError("Executable changed before test invocation")
    error = None
    try:
        proof.command([str(executable), "--exact", name, "--nocapture", "--test-threads=1", "--color=never"],
                      cwd, env, folder, 90)
    except (AssertionError, subprocess.TimeoutExpired) as failure:
        error = repr(failure)
    text = (folder / "stdout.log").read_text(errors="replace")
    completion = json.loads((folder / "completion.json").read_text())
    unchanged = proof.digest(executable) == expected
    passed = (error is None and completion.get("exit_code") == 0 and not completion.get("timed_out", False)
              and "test result: ok. 1 passed; 0 failed; 0 ignored;" in text and unchanged)
    receipt = {"test": name, "exact_one_test_passed": passed, "error": error,
               "elf_before_and_after": expected, "elf_unchanged": unchanged,
               "stdout": "stdout.log", "stderr": "stderr.log"}
    proof.write(folder / "exact-test.json", receipt)
    return receipt


def bind_compilation(receipt, artifact, source, target, executable):
    """Bind actual Cargo/rustc source and output paths, without assuming Cargo's layout."""
    source, target, executable = source.resolve(), target.resolve(), executable.resolve()
    cwd = Path(receipt["cwd"])
    if not cwd.is_absolute() or cwd.resolve() != source:
        raise AssertionError("Actual service rustc cwd differs from frozen absolute source root")
    expected_source = source / "crates/nazo-state-server/src/lib.rs"
    argv = receipt["argv"]
    sources = [value for value in argv[1:] if value.endswith(".rs") and not value.startswith("-")]
    if len(sources) != 1 or (cwd / sources[0]).resolve() != expected_source:
        raise AssertionError("Actual rustc source argument does not bind the frozen service lib.rs")
    if Path(artifact["target"]["src_path"]).resolve() != expected_source:
        raise AssertionError("Cargo target.src_path differs from actual/frozen source")
    if Path(artifact["manifest_path"]).resolve() != source / "crates/nazo-state-server/Cargo.toml":
        raise AssertionError("Cargo manifest_path differs from frozen service manifest")
    actual_target = Path(receipt["environment"]["CARGO_TARGET_DIR"])
    if not actual_target.is_absolute() or actual_target.resolve() != target:
        raise AssertionError("Actual rustc target environment differs from declared build target")
    outdirs = [argv[index + 1] for index, value in enumerate(argv[:-1]) if value == "--out-dir"]
    outdirs += [value[len("--out-dir="):] for value in argv if value.startswith("--out-dir=")]
    if len(outdirs) != 1:
        raise AssertionError("Need exactly one actual rustc output directory")
    outdir = Path(outdirs[0])
    if not outdir.is_absolute() or not outdir.resolve().is_relative_to(target / "release"):
        raise AssertionError("Actual rustc output directory escaped frozen default-release target")
    if any(value == "-o" or value.startswith("-o=") for value in argv):
        raise AssertionError("Undeclared direct rustc output override")
    options = [argv[index + 1] for index, value in enumerate(argv[:-1]) if value == "-C"]
    effective = dict(value.split("=", 1) for value in options if "=" in value)
    extra = effective.get("extra-filename", "")
    if not re.fullmatch(r"-[0-9a-f]+", extra):
        raise AssertionError("Actual Cargo extra-filename identity is missing")
    expected_elf = outdir.resolve() / ("nazo_state_server" + extra)
    artifact_elf = Path(artifact["executable"])
    if not artifact_elf.is_absolute() or artifact_elf.resolve() != executable or executable != expected_elf:
        raise AssertionError("Cargo executable differs from rustc output directory/name and retained ELF path")
    if executable not in [Path(value).resolve() for value in artifact["filenames"]]:
        raise AssertionError("Cargo filenames do not include the actual test ELF")
    return {"rustc_cwd": str(cwd), "rustc_source_argument": sources[0],
            "cargo_source": artifact["target"]["src_path"], "cargo_manifest": artifact["manifest_path"],
            "target_root": str(target), "rustc_out_dir": str(outdir),
            "cargo_and_rustc_executable": str(executable), "source_and_output_bound": True}


def audit_process_succeeded(completion, error):
    return error is None and completion.get("exit_code") == 0 and completion.get("timed_out", False) is False


def metadata(record):
    storage = record["instrumentation_storage"]
    known = sum(storage[k] for k in ("ledger_static_bytes", "lock_static_bytes", "trace_heap_capacity_bytes", "initial_snapshot_heap_capacity_bytes"))
    return {"original": storage, "known_v2_non_tls_payload_bytes": known,
            "observer_tls_payload_bytes_per_initialized_thread": storage["observer_tls_payload_bytes_per_initialized_thread"],
            "initialized_tls_thread_count_measured": False,
            "inherited_caller_counter_tls_payloads": "Cell<bool> COUNTING and Cell<[usize;4]> COUNTS remain unchanged; extent/runtime padding not measured by this facet",
            "pre_epoch_observer_gates_and_buffers": "present in complete baseline inventory, not assigned to product",
            "physical_memory_or_complete_instrumentation_rss_claimed": False}


def compare_pair(parent, candidate, pair):
    if parent is None or candidate is None:
        return {"pair": pair, "complete": False, "reason": "one or both exact executions/audits failed", "resource_acceptance": False}
    phases = []
    for a, b in zip(parent["phases"], candidate["phases"], strict=True):
        if a["name"] != b["name"]:
            raise AssertionError("Arm phase names differ")
        delta = {key: b["raw"][key] - a["raw"][key] for key in a["raw"]}
        adverse = {key: delta[key] for key in ("alloc_calls", "requested_alloc_bytes", "requested_realloc_bytes", "new_live_bytes", "new_peak_bytes", "product_new_live_bytes", "product_new_peak_bytes") if delta[key] > 0}
        phases.append({"name": a["name"], "parent": a["raw"], "candidate": b["raw"],
                       "candidate_minus_parent": delta, "selected_positive_resource_deltas": adverse})
    return {"pair": pair, "complete": True, "phase_rows": phases,
            "layout": {key: {"parent": parent[key], "candidate": candidate[key], "delta": candidate[key] - parent[key]} for key in LAYOUT},
            "layout_checks": {
                "parent_model_matches_parent": parent["coordinator_size"] == parent["parent_coordinator_model_size"],
                "coordinator_size_does_not_grow": candidate["coordinator_size"] <= parent["coordinator_size"],
                "coordinator_alignment_unchanged": candidate["coordinator_alignment"] == parent["coordinator_alignment"],
                "waiters_size_unchanged": candidate["waiters_size"] == parent["waiters_size"],
                "waiters_alignment_unchanged": candidate["waiters_alignment"] == parent["waiters_alignment"],
            },
            "instrumentation_metadata": {"parent": metadata(parent), "candidate": metadata(candidate)},
            "worker_tids": {"parent": parent["worker_tids"], "candidate": candidate["worker_tids"]},
            "worker_exit_verified": parent["worker_tids_absent_after_stop"] and candidate["worker_tids_absent_after_stop"],
            "resource_acceptance": False,
            "counter_label_note": "product_new_* means non-observer epoch birth across the instrumented test process; it is not automatic TS-only attribution"}


def run(args):
    contract = frozen()
    if not args.execute or contract["execution_enabled"] is not True:
        raise AssertionError("This preparation is disabled; activation requires a reviewed committed contract/workflow change")
    repo, out = args.repo.resolve(), args.output.resolve()
    if repo != HERE.parents[2]:
        raise AssertionError("Controller must execute from the exact study checkout being attested")
    if out.exists() or out.is_relative_to(repo):
        raise AssertionError("Use a fresh external output directory")
    out.mkdir(parents=True)
    state = {"schema": "session-g.ts-bind.private-error-task-allocation-study.v1", "started_at": proof.utc(),
             "baseline": BASE, "candidate": CANDIDATE, "profile": args.profile, "features": PROFILES[args.profile],
             "scope": contract["scope"], "candidate_accepted": False, "endpoint_or_performance_acceptance": False,
             "state": "started", "ledger_tests": [], "trace_executions": [], "pair_orders": list(map(list, ORDERS))}
    proof.write(out / "state.json", state)
    try:
        proof.write(out / "study-source.json", proof.source_receipt(repo))
        study_before = source_state(repo)
        proof.write(out / "study-source-before.json", study_before)
        state["study_sha"] = proof.git(repo, "rev-parse", "HEAD")
        state["contract"] = proof.digest(HERE / "contract.json")
        env = os.environ.copy()
        invalid = [k for k in env if k.startswith("CARGO_PROFILE_") or k in (
            "RUSTFLAGS", "CARGO_ENCODED_RUSTFLAGS", "RUSTC_WRAPPER", "RUSTC_WORKSPACE_WRAPPER", "CARGO_BUILD_TARGET", "CARGO_BUILD_RUSTFLAGS", "CARGO_BUILD_RUSTC_WRAPPER", "CARGO_BUILD_RUSTC_WORKSPACE_WRAPPER")
            or (k.startswith("CARGO_TARGET_") and k.endswith(("_RUSTFLAGS", "_LINKER", "_RUNNER")))]
        if invalid:
            raise AssertionError(f"Undeclared compilation overrides: {sorted(invalid)}")
        state["toolchain"] = subprocess.check_output(["rustc", "+1.100.0", "-vV"], text=True)
        if not re.search(r"^release: 1\.100\.0$", state["toolchain"], re.M):
            raise AssertionError("Actual toolchain release differs")
        if not re.search(r"^host: x86_64-unknown-linux-gnu$", state["toolchain"], re.M):
            raise AssertionError("Actual compiler host target differs")
        expected_rustc = subprocess.check_output(["rustup", "which", "--toolchain", "1.100.0", "rustc"], text=True).strip()
        state["expected_rustc"] = {"path": expected_rustc, **proof.digest(Path(expected_rustc))}
        state["logical_runner"] = {k: env.get(k) for k in ("GITHUB_RUN_ID", "GITHUB_RUN_ATTEMPT", "RUNNER_NAME", "RUNNER_OS", "RUNNER_ARCH")}
        state["physical_host_exclusivity_claimed"] = False
        state["affinity"] = sorted(os.sched_getaffinity(0))
        state["kernel"] = list(os.uname())
        if os.uname().sysname != "Linux" or os.uname().machine != "x86_64":
            raise AssertionError("This contract requires Linux x86_64")
        (out / "cpuinfo.txt").write_bytes(Path("/proc/cpuinfo").read_bytes())
        (out / "meminfo.before.txt").write_bytes(Path("/proc/meminfo").read_bytes())
        for sha in (BASE, CANDIDATE):
            present = subprocess.run(["git", "-C", str(repo), "cat-file", "-e", sha + "^{commit}"], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL).returncode == 0
            if present:
                proof.write(out / ("object-existing-" + sha[:8] + ".json"), {"sha": sha, "tree": proof.git(repo, "rev-parse", sha + "^{tree}"), "exact_git_object_already_present": True})
            else:
                proof.command(["git", "fetch", "--no-tags", "origin", sha], repo, env, out / ("fetch-" + sha[:8]), 180)
        if proof.git(repo, "rev-parse", CANDIDATE + "^") != BASE:
            raise AssertionError("Candidate direct parent changed")
        work = out.parent / (out.name + "-work")
        if work.exists():
            raise AssertionError("Refusing existing work root")
        work.mkdir()
        active, fixtures, target, runtime = work / "source", work / "fixtures", work / "target", work / "runtime"
        runtime.mkdir()
        proof.command(["git", "worktree", "add", "--detach", str(fixtures), CANDIDATE], repo, env, out / "fixture-checkout", 180)
        proof.write(out / "fixture-source.json", proof.source_receipt(fixtures))
        fixture_before = source_state(fixtures)
        proof.write(out / "fixture-source-before.json", fixture_before)
        wrapper = work / "rustc-receipt"
        shutil.copyfile(WRAPPER, wrapper)
        wrapper.chmod(0o755)
        state["wrapper"] = proof.digest(wrapper)
        elfs, source_before, moved_sources = {}, {}, {}
        for arm, sha in (("parent", BASE), ("candidate", CANDIDATE)):
            folder = out / arm
            folder.mkdir()
            proof.command(["git", "worktree", "add", "--detach", str(active), sha], repo, env, folder / "checkout", 180)
            original = proof.source_receipt(active)
            proof.write(folder / "original-source.json", original)
            if original["sha"] != sha or original["tree"] != contract["expected_trees"][arm]:
                raise AssertionError("Exact original commit/tree differs")
            proof.command(["python3", "tools/source_manifest.py", "check"], active, env, folder / "original-manifest-check", 180)
            proof.command(["python3", str(HERE / "install_overlay.py"), "--source", str(active), "--candidate-fixtures", str(fixtures), "--arm", arm, "--receipt", str(folder / "test-overlay.json")], repo, env, folder / "install-overlay", 180)
            source_before[arm] = source_state(active)
            proof.write(folder / "source-before-build.json", source_before[arm])
            receipts = folder / "rustc-argv"
            build_env = env | {"CARGO_TARGET_DIR": str(target), "RUSTC_WORKSPACE_WRAPPER": str(wrapper), "G_RUSTC_RECEIPTS": str(receipts)}
            argv = ["cargo", "+1.100.0", "test", "--release", "--locked", "-p", "nazo-state-server", "--lib", "--no-default-features", "--features", PROFILES[args.profile], "--no-run", "--message-format=json-render-diagnostics", "-j", "2"]
            output = proof.command(argv, active, build_env, folder / "build", 3600)
            messages = [json.loads(line) for line in output.splitlines() if line.startswith("{")]
            artifacts = [v for v in messages if v.get("reason") == "compiler-artifact" and v.get("target", {}).get("name") == "nazo_state_server" and v.get("executable") and v.get("profile", {}).get("test")]
            if len(artifacts) != 1:
                raise AssertionError("Need exactly one actual Cargo service test ELF")
            executable = Path(artifacts[0]["executable"])
            with executable.open("rb") as inp:
                if inp.read(4) != b"\x7fELF":
                    raise AssertionError("Reported test body is not ELF")
            receipt = proof.digest(executable)
            saved = out / "elf" / receipt["sha256"]
            saved.parent.mkdir(exist_ok=True)
            if not saved.exists():
                shutil.copyfile(executable, saved)
            if proof.digest(saved) != receipt:
                raise AssertionError("Retained actual ELF bytes changed")
            compiler = proof.actual_compiler(receipts, executable, expected_rustc, PROFILES[args.profile])
            actual_receipt = receipts / compiler["receipt"]
            if proof.digest(actual_receipt)["sha256"] != compiler["receipt_sha256"]:
                raise AssertionError("Actual compiler receipt changed before path binding")
            source_binding = bind_compilation(json.loads(actual_receipt.read_text()), artifacts[0], active, target, executable)
            proof.write(folder / "elf.json", receipt | {"cargo_artifact": artifacts[0], "compiler": compiler, "source_binding": source_binding, "retained_body": str(saved.relative_to(out))})
            available = proof.command([str(executable), "--list", "--format", "terse"], active, env, folder / "list-tests", 90)
            for name in (*LEDGER_TESTS, MAIN_TEST):
                if name + ": test" not in available.splitlines():
                    raise AssertionError(f"Compiled exact fixture test missing: {name}")
            after_build = source_state(active)
            proof.write(folder / "source-after-build.json", after_build)
            if source_before[arm] != after_build:
                raise AssertionError("Source changed during build")
            moved = work / ("finished-source-" + arm)
            moved_target = work / ("finished-target-" + arm)
            proof.command(["git", "worktree", "move", str(active), str(moved)], repo, env, folder / "move-source", 180)
            target.rename(moved_target)
            proof.write(folder / "relocation.json", {"source_before": str(active), "source_after": str(moved), "target_before": str(target), "target_after": str(moved_target), "reason": "same absolute source/target for both exact builds; runtime ELF copied byte-identically to a common path"})
            moved_sources[arm], elfs[arm] = moved, (saved, receipt)
        running_elf = runtime / "test-elf"
        for arm in ("parent", "candidate"):
            saved, receipt = elfs[arm]
            shutil.copyfile(saved, running_elf)
            running_elf.chmod(0o755)
            for index, name in enumerate(LEDGER_TESTS):
                folder = out / arm / "ledger-tests" / f"{index:02d}"
                result = capture_test(running_elf, receipt, name, runtime, env, folder)
                state["ledger_tests"].append({"arm": arm, "folder": str(folder.relative_to(out)), **result})
                proof.write(out / "state.json", state)
        if not all(x["exact_one_test_passed"] for x in state["ledger_tests"]):
            raise AssertionError("Ledger self-test failure prevents trace collection; no sample is dropped or retried")
        pair_records = {}
        for pair, order in enumerate(ORDERS):
            for arm in order:
                saved, receipt = elfs[arm]
                shutil.copyfile(saved, running_elf)
                running_elf.chmod(0o755)
                folder = out / "pairs" / f"{pair:02d}" / arm
                result = capture_test(running_elf, receipt, MAIN_TEST, runtime, env, folder)
                audit_path = folder / "audit.json"
                audit_error = None
                try:
                    proof.command(["python3", str(HERE / "verify_trace_v2.py"), "--log", str(folder / "stdout.log"), "--log", str(folder / "stderr.log"), "--output", str(audit_path)], repo, env, folder / "raw-audit", 180)
                except (AssertionError, subprocess.TimeoutExpired) as failure:
                    audit_error = repr(failure)
                audit = json.loads(audit_path.read_text()) if audit_path.is_file() else {"audit_verified": False, "complete": False}
                completion_path = folder / "raw-audit/completion.json"
                audit_completion = json.loads(completion_path.read_text()) if completion_path.is_file() else {}
                audit_exit_success = audit_process_succeeded(audit_completion, audit_error)
                usable = result["exact_one_test_passed"] and audit_exit_success and audit.get("audit_verified") is True and audit.get("complete") is True
                entry = {"pair": pair, "order": list(order), "arm": arm, "folder": str(folder.relative_to(out)), "exact": result, "audit_error": audit_error, "audit_exit_success": audit_exit_success, "audit_completion": audit_completion, "audit_verified": audit.get("audit_verified") is True, "complete": usable}
                state["trace_executions"].append(entry)
                if usable:
                    records = []
                    for name in ("stdout.log", "stderr.log"):
                        for line in (folder / name).read_text(errors="replace").splitlines():
                            marker = "TS_BIND_ALL_THREADS "
                            at = line.find(marker)
                            if at >= 0:
                                records.append(json.loads(line[at + len(marker):]))
                    if len(records) != 1:
                        raise AssertionError("Validated complete trace record count changed")
                    pair_records[(pair, arm)] = records[0]
                proof.write(out / "state.json", state)
        comparisons = [compare_pair(pair_records.get((pair, "parent")), pair_records.get((pair, "candidate")), pair) for pair in range(4)]
        proof.write(out / "all-pair-phases.json", {"pairs": comparisons, "all_raw_counters_and_signed_deltas_retained": True, "all_failures_retained": True, "candidate_accepted": False})
        for arm, moved in moved_sources.items():
            after = source_state(moved)
            proof.write(out / arm / "source-after-tests.json", after)
            if after != source_before[arm]:
                raise AssertionError(f"Source changed across complete test interval: {arm}")
        proof.write(out / "fixture-source-after.json", source_state(fixtures))
        if source_state(fixtures) != fixture_before:
            raise AssertionError("Fixture source changed")
        study_after = source_state(repo)
        proof.write(out / "study-source-after.json", study_after)
        if study_after != study_before:
            raise AssertionError("Study source changed")
        state["complete_traces"] = sum(x["complete"] for x in state["trace_executions"])
        state["layout_checks"] = [x.get("layout_checks") for x in comparisons]
        if state["complete_traces"] != 8:
            raise AssertionError("One or more frozen trace executions failed; entire original panel remains retained")
        if not all(all(x["layout_checks"].values()) for x in comparisons):
            raise AssertionError("Declared actual layout invariant failed; original negative result retained")
        state.update(state="completed_private_allocation_evidence_only", ended_at=proof.utc())
        proof.write(out / "state.json", state)
    except BaseException as error:
        state.update(state="failed", error=repr(error), ended_at=proof.utc())
        proof.write(out / "state.json", state)
        (out / "failure.log").write_text(traceback.format_exc())
        raise
    finally:
        inventory = [{"path": str(file.relative_to(out)), **proof.digest(file)} for file in sorted(out.rglob("*")) if file.is_file() and file.name != "inventory.json"]
        proof.write(out / "inventory.json", inventory)
    print(json.dumps({"state": state["state"], "profile": args.profile, "complete_traces": state["complete_traces"], "candidate_accepted": False}))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--repo", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--profile", choices=PROFILES, required=True)
    parser.add_argument("--execute", action="store_true", help="also requires committed execution_enabled=true")
    run(parser.parse_args())
