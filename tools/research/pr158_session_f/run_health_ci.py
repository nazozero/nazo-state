#!/usr/bin/env python3
"""Serial session F Cluster health experiment; prepare/build/measure on one CI runner.

The measurement checkout stays at one absolute path. The immutable baseline
is 3207c15; the candidate changes only the pinned healthy() patch. Existing B
build_full.py is used unchanged. New ELFs are performance artifacts; inherited
correctness receipts are references, not tests of these new executable bytes.
"""

import argparse
from contextlib import contextmanager
from datetime import datetime, timezone
import fcntl
import hashlib
import json
import os
from pathlib import Path
import shutil
import signal
import subprocess
import sys
import time
import traceback

sys.dont_write_bytecode = True
HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import cluster_perf as perf
import cluster_perf_receipts as receipts

BASE = "3207c15d75d926846fde6d3e368d4de81a4dca3d"
BUILDER_SHA = "d0d59c88a354dcf9017b60fe6651a5b4b965b540e684487b84947b406455cbfd"
PATCH_SHA = "f6ac9919fcdaab12930b46fff70fd769ad1781c51de9f1e89cea3461af9978ee"
CLUSTER_PATH = "crates/nazo-state-server/src/cluster.rs"
WIRE_PATH = "tools/redis_compat/pr158_performance/driver.rs"


def require(condition, message):
    if not condition:
        raise RuntimeError(message)


def digest(path):
    with Path(path).open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def utc():
    return datetime.now(timezone.utc).isoformat(timespec="microseconds")


def write_json(path, value):
    temporary = path.with_name(path.name + ".tmp")
    temporary.write_text(json.dumps(value, indent=2, sort_keys=True) + "\n")
    temporary.replace(path)


def kill_group(child):
    # Kill the whole cargo/rustc or runner/server/client process group, including
    # on a deadline. Killing only the top-level Python builder is insufficient.
    try:
        os.killpg(child.pid, signal.SIGTERM)
    except ProcessLookupError:
        return
    try:
        child.wait(timeout=5)
    except subprocess.TimeoutExpired:
        pass
    try:
        os.killpg(child.pid, signal.SIGKILL)
    except ProcessLookupError:
        pass
    child.wait(timeout=5)


def interrupted(number, _frame):
    raise InterruptedError(f"received signal {number}")


@contextmanager
def resource_lock(path):
    with path.open("a+") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        yield


class Study:
    def __init__(self, output, seconds):
        output.mkdir(parents=True, exist_ok=False)
        self.output = output
        self.logs = output / "steps"
        self.logs.mkdir()
        self.deadline = time.monotonic() + seconds
        self.state = dict(schema="pr158-session-f-health-ci-v1", complete=False,
                          clock_source="ci-runner", started_utc=utc(), deadline_seconds=seconds,
                          base=BASE, patch_sha256=PATCH_SHA, builder_sha256=BUILDER_SHA, steps=[],
                          scope="New O3/off/debug0/global-CGU128 full-service ELFs for a paired native Memory TCP experiment only; inherited health oracle results do not claim correctness tests of these new ELF bytes.",
                          run=dict(id=os.environ.get("GITHUB_RUN_ID"), attempt=os.environ.get("GITHUB_RUN_ATTEMPT"),
                                   repository=os.environ.get("GITHUB_REPOSITORY"), ref=os.environ.get("GITHUB_REF"),
                                   sha=os.environ.get("GITHUB_SHA"), runner=os.environ.get("RUNNER_NAME")),
                          builder_clock_note="The unmodified B builder calls its --actual-time field clock_tool_observation. This CI wrapper passes a value explicitly prefixed 'ci-runner UTC'; it is runner time, never a clock-tool claim.")
        self.save()

    def save(self):
        write_json(self.output / "orchestration.json", self.state)

    def step(self, label, command, *, cwd, env, timeout):
        remaining = self.deadline - time.monotonic()
        require(remaining > 0, "whole CI study deadline exceeded before " + label)
        budget = min(timeout, remaining)
        index = len(self.state["steps"])
        prefix = self.logs / f"{index:02d}-{label}"
        stdout, stderr = prefix.with_suffix(".stdout.log"), prefix.with_suffix(".stderr.log")
        item = dict(label=label, command=list(map(str, command)), cwd=str(cwd), timeout_seconds=budget,
                    started_utc=utc(), stdout=str(stdout), stderr=str(stderr), complete=False)
        self.state["steps"].append(item)
        self.save()
        print(json.dumps(dict(phase=label, started_utc=item["started_utc"], timeout_seconds=budget)), flush=True)
        started = time.monotonic()
        child = None
        try:
            with stdout.open("wb") as out, stderr.open("wb") as err:
                child = subprocess.Popen(item["command"], cwd=cwd, env=env, stdout=out, stderr=err,
                                         start_new_session=True)
                item["pid"] = child.pid
                self.save()
                code = child.wait(timeout=budget)
            item.update(exit_code=code, complete=code == 0)
            require(code == 0, f"step {label} exited {code}; see original logs")
        except BaseException as error:
            item["failure"] = repr(error)
            if child is not None:
                kill_group(child)
                item["exit_code"] = child.returncode
            raise
        finally:
            item.update(ended_utc=utc(), elapsed_seconds=time.monotonic() - started)
            for key, path in (("stdout_sha256", stdout), ("stderr_sha256", stderr)):
                if path.exists():
                    item[key] = digest(path)
            self.save()
        return stdout

    def finish(self):
        self.state["ended_utc"] = utc()
        self.save()
        # Dependencies remain in place for validation/measurement. Upload may
        # omit their bytes; their individual hashes are still in this inventory.
        files = {}
        for path in sorted(self.output.rglob("*")):
            if path.is_file() and path != self.output / "file-hashes.json":
                files[str(path.relative_to(self.output))] = dict(bytes=path.stat().st_size, sha256=digest(path))
        write_json(self.output / "file-hashes.json", dict(algorithm="sha256", files=files,
                   excludes="file-hashes.json itself to avoid a circular hash; no measured dependency files were deleted"))


def build_environment(work):
    env = dict(os.environ)
    for key in list(env):
        if key.startswith(("CARGO_PROFILE_", "CARGO_BUILD_", "CARGO_TARGET_")) or key in (
                "RUSTFLAGS", "CARGO_ENCODED_RUSTFLAGS", "RUSTC_WRAPPER", "RUSTC_WORKSPACE_WRAPPER",
                "RUSTC_BOOTSTRAP", "RUSTC", "CARGO", "CARGO_NET_OFFLINE"):
            env.pop(key)
    env.update(CARGO_HOME=str(work / "cargo-home"), CARGO_TARGET_DIR=str(work / "target"),
               CARGO_BUILD_JOBS="2", CARGO_INCREMENTAL="0", RUSTUP_TOOLCHAIN="1.100.0",
               PYTHONDONTWRITEBYTECODE="1")
    return env


def retained_environment(env):
    # Do not dump arbitrary CI environment values or credential variables.
    return {k: v for k, v in env.items() if k.startswith(("CARGO_PROFILE_", "CARGO_BUILD_", "CARGO_TARGET_"))
            or k in ("CARGO_HOME", "CARGO", "RUSTC", "RUSTUP_TOOLCHAIN", "CARGO_INCREMENTAL",
                     "RUSTFLAGS", "CARGO_ENCODED_RUSTFLAGS", "RUSTC_WRAPPER", "RUSTC_WORKSPACE_WRAPPER")}


def run(args):
    repository = args.repository.resolve(strict=True)
    work, output = args.work_root.resolve(), args.output.resolve()
    for left, right in ((repository, work), (repository, output), (work, output)):
        require(left != right and left not in right.parents and right not in left.parents,
                "harness checkout, work root and output root must be separate directories")
    require(not work.exists(), "work root already exists; never reset or clean another checkout")
    study = Study(output, args.total_timeout)
    try:
        require(os.environ.get("GITHUB_ACTIONS") == "true", "this entry point is explicitly a CI-runner-clock study")
        require(digest(HERE / "build_full.py") == BUILDER_SHA, "shared B builder bytes changed")
        require(digest(HERE / "cluster-health.patch") == PATCH_SHA, "healthy-only patch bytes changed")
        origin = json.loads((HERE / "build-origin.json").read_text())
        require(origin["sha256"] == BUILDER_SHA and origin["modified"] is False, "shared B builder provenance mismatch")
        protocol = json.loads((HERE / "protocol-origin.json").read_text())["protocol"]
        require(protocol["aa_pairs"] == 2 and protocol["ab_pairs"] == 4
                and protocol["inclusive_bounds"] == {k: list(v) for k, v in perf.AA_BOUNDS.items()},
                "fixed E A/A protocol and runner thresholds disagree")
        work.mkdir(parents=True, exist_ok=False)
        source, target = work / "source", work / "target"
        lock = work / "heavy.lock"
        inputs = output / "inputs"
        inputs.mkdir()
        for path in sorted(HERE.rglob("*")):
            if path.is_file() and "__pycache__" not in path.parts:
                relative = path.relative_to(HERE)
                destination = inputs / relative
                destination.parent.mkdir(parents=True, exist_ok=True)
                shutil.copyfile(path, destination)
        workflow = repository / ".github/workflows/pr158-session-f-health.yml"
        shutil.copyfile(workflow, inputs / workflow.name)
        input_hashes = {str(p.relative_to(inputs)): digest(p) for p in inputs.rglob("*") if p.is_file()}
        write_json(output / "inputs.json", input_hashes)
        builder, candidate_patch, runner = (inputs / name for name in
                                           ("build_full.py", "cluster-health.patch", "cluster_perf.py"))
        env = build_environment(work)
        def step(label, command, cwd=repository, timeout=120):
            return study.step(label, command, cwd=cwd, env=env, timeout=timeout)
        harness_head = step("harness-head", ["git", "rev-parse", "HEAD", "HEAD^{tree}"]).read_text().splitlines()
        step("measurement-checkout", ["git", "worktree", "add", "--detach", str(source), BASE])
        head = step("baseline-head", ["git", "rev-parse", "HEAD"], cwd=source).read_text().strip()
        status = step("baseline-status", ["git", "status", "--porcelain", "--untracked-files=all"], cwd=source).read_text()
        require(head == BASE and not status, "measurement source must be clean pinned baseline")
        step("static-harness-checks", [sys.executable, "-B", str(inputs / "static_checks.py"),
                                      "--repo", str(source), "--report", str(output / "static-checks.json")],
             cwd=source, timeout=120)
        # A fresh CARGO_HOME avoids inherited user Cargo config. Source and all
        # ancestors are checked so unrecorded package/profile overrides cannot
        # silently defeat the global-CGU-128 contract.
        config_files = [base / ".cargo" / name for base in (source, *source.parents)
                        for name in ("config", "config.toml") if (base / ".cargo" / name).exists()]
        require(not config_files, "unexpected ambient Cargo configuration: " + repr(list(map(str, config_files))))
        rustc = step("rustc-path", ["rustup", "which", "--toolchain", "1.100.0", "rustc"]).read_text().strip()
        cargo = step("cargo-path", ["rustup", "which", "--toolchain", "1.100.0", "cargo"]).read_text().strip()
        env.update(RUSTC=rustc, CARGO=cargo)
        compiler = step("compiler-version", [rustc, "-Vv"], cwd=source).read_text()
        require("release: 1.100.0\n" in compiler, "unexpected compiler release")
        cargo_version = step("cargo-version", [cargo, "-V"], cwd=source).read_text().strip()
        study.state.update(harness_source=harness_head, measurement_source=str(source),
                           target_directory=str(target), output_directory=str(output),
                           compiler=dict(rustc=compiler, rustc_path=rustc, rustc_sha256=digest(rustc),
                                         cargo=cargo_version, cargo_path=cargo, cargo_sha256=digest(cargo)),
                           compiler_environment=retained_environment(env),
                           contract=dict(aa_pairs=2, ab_pairs=4, clients=args.clients, pipeline=16,
                                         aa_bounds=perf.AA_BOUNDS, cpu_sharing="explicitly enabled",
                                         clock_source="ci-runner", case_scope="standalone/cluster, get/mixed50, native Memory"))
        study.save()
        with resource_lock(lock):
            step("fetch-locked-dependencies", [cargo, "fetch", "--locked"], cwd=source, timeout=600)
        before_cluster_sha = digest(source / CLUSTER_PATH)
        wire_source_sha = digest(source / WIRE_PATH)
        build_root = output / "builds"
        build_root.mkdir()
        build_paths = {}
        for role in ("parent", "candidate"):
            if role == "candidate":
                step("patch-check", ["git", "apply", "--check", str(candidate_patch)], cwd=source)
                step("apply-healthy-only", ["git", "apply", str(candidate_patch)], cwd=source)
                changed = step("changed-paths", ["git", "diff", "--name-only", "HEAD"], cwd=source).read_text().splitlines()
                require(changed == [CLUSTER_PATH], "candidate changed more than the pinned healthy() file")
                actual_patch = step("candidate-source-patch", ["git", "diff", "--binary", "HEAD"], cwd=source)
                shutil.copyfile(actual_patch, output / "candidate-source.patch")
                step("candidate-index-clean", ["git", "diff", "--cached", "--exit-code"], cwd=source)
            destination = build_root / role
            build_paths[role] = destination
            observed = utc()
            write_json(output / f"{role}-build-clock.json", dict(source="ci-runner", observed_utc=observed,
                       passed_to_unmodified_builder="ci-runner UTC " + observed,
                       legacy_field_name="clock_tool_observation", clock_tool_used=False))
            command = [sys.executable, "-B", str(builder), "--repo", str(source),
                       "--out", str(destination), "--target", str(target), "--lock", str(lock),
                       "--freeze-deps", "--actual-time", "ci-runner UTC " + observed]
            step(role + "-full-build", command, cwd=source, timeout=args.build_timeout)
            require(json.loads((destination / "manifest.json").read_text())["complete"] is True,
                    role + " builder did not complete")
        manifests = {role: json.loads((path / "manifest.json").read_text()) for role, path in build_paths.items()}
        parent_sources, candidate_sources = (manifests[role]["source_sha256"] for role in ("parent", "candidate"))
        changed = sorted(k for k in parent_sources.keys() | candidate_sources.keys()
                         if parent_sources.get(k) != candidate_sources.get(k))
        require(changed == [CLUSTER_PATH], "actual built source maps differ beyond healthy()")
        require(manifests["parent"]["core_rlib"]["sha256"] == manifests["candidate"]["core_rlib"]["sha256"],
                "service-only health experiment must reuse byte-identical core library")
        require(digest(source / WIRE_PATH) == wire_source_sha, "original wire source changed")
        write_json(output / "source-comparison.json", dict(base=BASE, changed_paths=changed,
                   input_patch_sha256=PATCH_SHA, actual_git_diff_sha256=digest(output / "candidate-source.patch"),
                   baseline_cluster_sha256=before_cluster_sha, candidate_cluster_sha256=digest(source / CLUSTER_PATH),
                   source_path=str(source), target_path=str(target)))
        wire_dir = output / "wire"
        wire_dir.mkdir()
        wire_binary, wire_receipt_path = wire_dir / "wire-driver", wire_dir / "receipt.json"
        wire_command = [rustc, "--edition=2024", "--cfg", "wire_only", "--check-cfg", "cfg(wire_only)",
                        "--check-cfg", "cfg(embedded_commands)", "-C", "opt-level=3", "-C", "lto=off",
                        "-C", "debuginfo=0", "-C", "codegen-units=128", str(source / WIRE_PATH), "-o", str(wire_binary)]
        wire_receipt = dict(schema=receipts.WIRE_SCHEMA, complete=False, clock_source="ci-runner", started_utc=utc(),
                            rustc=compiler, command=wire_command, environment=retained_environment(env),
                            source=dict(path=str(source / WIRE_PATH), sha256=wire_source_sha),
                            binary=dict(path=str(wire_binary), sha256=None))
        write_json(wire_receipt_path, wire_receipt)
        try:
            with resource_lock(lock):
                step("standalone-wire-build", wire_command, cwd=source, timeout=180)
            wire_receipt.update(exit_code=0, source_unchanged=digest(source / WIRE_PATH) == wire_source_sha)
            wire_receipt["binary"]["sha256"] = digest(wire_binary)
            wire_receipt["complete"] = wire_receipt["source_unchanged"]
        except BaseException as error:
            previous = study.state["steps"][-1]
            wire_receipt.update(failure=repr(error),
                                exit_code=previous.get("exit_code") if previous["label"] == "standalone-wire-build" else None,
                                source_unchanged=digest(source / WIRE_PATH) == wire_source_sha)
            if wire_binary.exists():
                wire_receipt["binary"]["sha256"] = digest(wire_binary)
            raise
        finally:
            wire_receipt["ended_utc"] = utc()
            write_json(wire_receipt_path, wire_receipt)
        h = perf.helpers(source)
        identities = {role: receipts.identify(build_paths[arm] / "server", build_paths[arm] / "manifest.json", h)
                      for role, arm in (("baseline", "parent"), ("candidate", "candidate"))}
        receipts.require_comparable(identities)
        wire_identity = receipts.identify_wire(wire_binary, wire_receipt_path, identities, h)
        write_json(output / "preflight-contracts.json", dict(passed=True, identities=identities, wire=wire_identity,
                   note="Actual file hashes checked before measurement. Build and wire receipts remain original independent artifacts."))
        command = [sys.executable, "-B", str(runner), "--repo", str(source),
                   "--baseline", str(build_paths["parent"] / "server"), "--candidate", str(build_paths["candidate"] / "server"),
                   "--baseline-receipt", str(build_paths["parent"] / "manifest.json"),
                   "--candidate-receipt", str(build_paths["candidate"] / "manifest.json"),
                   "--wire-driver", str(wire_binary), "--wire-receipt", str(wire_receipt_path),
                   "--heavy-lock", str(lock), "--outdir", str(output / "measurement"),
                   "--aa-blocks", "2", "--ab-blocks", "4", "--clients", ",".join(map(str, args.clients)),
                   "--allow-cpu-sharing", "--clock-source", "ci-runner", "--clock-utc", utc(),
                   "--total-timeout", str(args.measurement_timeout)]
        step("paired-aa-then-ab", command, cwd=source, timeout=args.measurement_timeout + 30)
        metadata = json.loads((output / "measurement/metadata.json").read_text())
        require(metadata["complete"] is True and metadata["aa_gate"]["state"] == "passed",
                "measurement was incomplete or lacked a passed pre-A/B A/A gate")
        require(input_hashes == {str(p.relative_to(inputs)): digest(p) for p in inputs.rglob("*") if p.is_file()},
                "retained harness inputs changed")
        require(digest(HERE / "build_full.py") == BUILDER_SHA and digest(HERE / "cluster-health.patch") == PATCH_SHA,
                "builder or patch changed during the study")
        study.state["complete"] = True
    except BaseException as error:
        study.state["failure"] = dict(error=repr(error), traceback=traceback.format_exc())
        raise
    finally:
        study.finish()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--repository", type=Path, required=True)
    parser.add_argument("--work-root", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--clients", type=perf.client_counts, default=[1, 4])
    parser.add_argument("--total-timeout", type=int, default=3000)
    parser.add_argument("--build-timeout", type=int, default=1200)
    parser.add_argument("--measurement-timeout", type=int, default=900)
    args = parser.parse_args()
    require(all(value > 0 for value in (args.total_timeout, args.build_timeout, args.measurement_timeout)),
            "all deadlines must be positive")
    signal.signal(signal.SIGTERM, interrupted)
    signal.signal(signal.SIGINT, interrupted)
    run(args)


if __name__ == "__main__":
    main()
