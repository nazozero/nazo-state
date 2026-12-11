#!/usr/bin/env python3
"""Build both Native TS protocol arms serially, then execute one finite panel.

Only --execute starts subprocesses. Both services compile at the same absolute
source path. git worktree move preserves each completed source for validation;
the original build receipts are never rewritten to disguise that relocation.
"""
import argparse
import hashlib
import importlib.util
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import traceback

sys.dont_write_bytecode = True
HERE = Path(__file__).resolve().parent
BASE = "fd4f648f7c6a4225071186e6448045717e7799e8"
CANDIDATE = "c7b15a78da72346f3a70eeaec6bd81065baa7faa"
CONTROL_PATH = "crates/nazo-state-server/src/timeseries_cluster.rs"
SOURCE_MANIFEST = "docs/convergence/source-manifest.json"
NATIVE_FILES = ("run.py", "driver.rs", "build_driver.py", "README.md",
                "baseline-distributed.patch", "baseline-control.json", "cloud.py",
                "preflight_checks.py", "compatibility.py")


def digest(path):
    with Path(path).open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def save(path, value):
    Path(path).write_text(json.dumps(value, indent=2, sort_keys=True) + "\n")


def require(ok, message):
    if not ok:
        raise RuntimeError(message)


def load_helpers(repo):
    path = repo / "tools/redis_compat/pr158_session_g/cloud.py"
    spec = importlib.util.spec_from_file_location("g_shared_command_receipts", path)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def freeze_harness(repo, output):
    frozen = output / "harness"
    inherited = repo / "tools/redis_compat"
    paths = [path.relative_to(repo) for path in inherited.glob("*.py")]
    paths += [Path("tools/redis_compat/compatibility_scope.json")]
    paths += [Path("tools/redis_compat/pr158_performance/run.py")]
    paths += [Path("tools/redis_compat/pr158_session_g") / name
              for name in ("build.py", "driver.rs", "cloud.py")]
    paths += [Path("tools/redis_compat/pr158_native_ts") / name for name in NATIVE_FILES]
    receipt = {}
    for relative in paths:
        source, target = repo / relative, frozen / relative
        target.parent.mkdir(parents=True, exist_ok=True)
        shutil.copy2(source, target)
        require(digest(source) == digest(target), "Harness changed while copying: " + str(relative))
        receipt[str(relative)] = {"sha256": digest(target), "bytes": target.stat().st_size}
        target.chmod(0o444)
    save(output / "harness-manifest.json", receipt)
    return frozen


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--repo", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--cargo", default="cargo")
    parser.add_argument("--rustc", default="rustc")
    parser.add_argument("--execute", action="store_true")
    args = parser.parse_args()
    args.repo, args.output = args.repo.resolve(), args.output.resolve()
    require(not args.output.is_relative_to(args.repo), "Output must be outside the harness repository")
    args.output.mkdir(parents=True, exist_ok=False)
    report = {
        "schema": "pr158.session-g.native-ts.cloud.v1", "complete": False,
        "baseline_commit": BASE, "candidate_commit": CANDIDATE,
        "baseline_control": "Only the already inherited A distributed predicate, frozen by whole-file hash",
        "profile": "research-o3-lto-off-cgu128-debug0", "build_jobs": 2,
        "compiler": "Rust/Cargo 1.100.0 x86_64-unknown-linux-gnu",
        "source_path_contract": "One common build path, then explicit git worktree move; raw build receipts unchanged",
        "measurement": "Memory TCP; closed-loop pipeline one; both service processes plus client CPU reported",
        "server_connection_limit": 32,
        "service_launcher": "Native-specific launcher records explicit CONNECTION_LIMIT=32 independently of unchanged CPU affinity",
        "aa_pairs": 4, "ab_pairs": 4, "aa_ms": 1000, "ab_ms": 1500,
        "max_window_ms": 15000, "minimum_samples": 1000, "panel_budget_seconds": 900,
        "service_controls": ["kv-get", "ts-range-local"],
        "negative_control": "Compressed old DUMP versus native 16-byte samples for large regular timestamps",
        "latest_large_timestamp": "Known parent counterexample is correctness-only, never an error-throughput ratio",
        "scope": "No automatic adoption, retry, sample deletion, A/A bias subtraction or cross-runner pooling",
        "interop": "Untimed actual legacy and TimeSeries-off peer builds before the paired panel",
        "builds": {}, "relocations": {},
    }
    save(args.output / "result.json", report)
    if not args.execute:
        print(json.dumps({"status": "plan_only", "result": str(args.output / "result.json")}))
        return
    frozen = freeze_harness(args.repo, args.output)
    helper = load_helpers(frozen)
    commands = helper.Commands(args.output / "commands", 3600)
    env = os.environ.copy()
    for name in tuple(env):
        if name.startswith("CARGO_PROFILE_") or name.startswith("CARGO_TARGET_") or name in (
                "RUSTFLAGS", "CARGO_ENCODED_RUSTFLAGS", "RUSTC_WRAPPER", "RUSTC_WORKSPACE_WRAPPER",
                "CARGO_BUILD_TARGET", "CARGO_BUILD_RUSTFLAGS"):
            env.pop(name)
    env.update(CARGO=args.cargo, RUSTC=args.rustc, PYTHONDONTWRITEBYTECODE="1",
               RUSTUP_TOOLCHAIN="1.100.0", CARGO_INCREMENTAL="0", CARGO_BUILD_JOBS="2",
               CARGO_PROFILE_RELEASE_OPT_LEVEL="3", CARGO_PROFILE_RELEASE_LTO="off",
               CARGO_PROFILE_RELEASE_DEBUG="0", CARGO_PROFILE_RELEASE_CODEGEN_UNITS="128")
    source = args.output / "source"
    target = args.output / "private-target"
    try:
        report["host_before"] = helper.host()
        report["started_at_utc"] = helper.now()
        native = frozen / "tools/redis_compat/pr158_native_ts"
        algorithm = frozen / "tools/redis_compat/pr158_session_g"
        commands.run("controller-preflight", [sys.executable, native / "preflight_checks.py"], args.output, 60, env)
        rustc = commands.text("rustc-version", [args.rustc, "-Vv"], args.repo, env=env)
        cargo = commands.text("cargo-version", [args.cargo, "-V"], args.repo, env=env)
        require("release: 1.100.0" in rustc.splitlines() and
                "host: x86_64-unknown-linux-gnu" in rustc.splitlines() and
                cargo.startswith("cargo 1.100.0 "), "Unexpected compiler identity")
        report["toolchain"] = {"rustc": rustc, "cargo": cargo}
        commands.run("build-common-wire-driver", [sys.executable, native / "build_driver.py",
                     "--output", args.output / "wire-build"], args.output, 120, env)
        control = json.loads((native / "baseline-control.json").read_text())
        require(digest(native / "baseline-distributed.patch") == control["patch_sha256"], "Control patch changed")
        cargo_lock = None
        for role, commit in (("baseline", BASE), ("candidate", CANDIDATE)):
            commands.run("prepare-" + role, ["git", "-C", args.repo, "worktree", "add", "--detach",
                         source, commit], args.output)
            if role == "baseline":
                require(digest(source / CONTROL_PATH) == control["before_sha256"], "Parent control file differs")
                commands.run("inherit-a-predicate", ["git", "apply", "--index",
                             native / "baseline-distributed.patch"], source)
                require(digest(source / CONTROL_PATH) == control["after_sha256"], "Derived control differs")
                manifest_path = source / SOURCE_MANIFEST
                manifest = json.loads(manifest_path.read_text())
                manifest["files"][CONTROL_PATH] = {
                    "sha256": digest(source / CONTROL_PATH), "bytes": (source / CONTROL_PATH).stat().st_size}
                save(manifest_path, manifest)
            lock_hash = digest(source / "Cargo.lock")
            require(cargo_lock is None or cargo_lock == lock_hash, "Dependency lock differs between arms")
            cargo_lock = lock_hash
            commands.run("fetch-dependencies-" + role, [args.cargo, "fetch", "--locked"], source, 600, env)
            build = args.output / "builds" / role
            commands.run("build-" + role, [sys.executable, algorithm / "build.py", "--repo", source,
                         "--output", build, "--target-dir", target, "--jobs", "2"], args.output, 1200, env)
            original = build / "manifest.json"
            manifest = json.loads(original.read_text())
            require(manifest["complete"] and manifest["source"]["head"] == commit and
                    manifest["repository"] == str(source), "Unexpected source/build receipt")
            require(manifest["profile"] == report["profile"], "Build profile differs")
            for binary in manifest["binaries"].values():
                require(digest(binary["path"]) == binary["sha256"], "Build binary changed")
                Path(binary["path"]).chmod(0o555)
            source_evidence = args.output / "source-evidence" / role
            source_evidence.mkdir(parents=True)
            shutil.copy2(source / SOURCE_MANIFEST, source_evidence / "source-manifest.json")
            tracked = subprocess.check_output(["git", "ls-files", "-z"], cwd=source).decode().split("\0")
            for relative in filter(None, tracked):
                path = Path(relative)
                if path.name in ("Cargo.toml", "Cargo.lock", "rust-toolchain", "rust-toolchain.toml") or (
                        ".cargo" in path.parts and path.name in ("config", "config.toml")):
                    destination = source_evidence / "cargo-metadata" / relative
                    destination.parent.mkdir(parents=True, exist_ok=True)
                    shutil.copy2(source / relative, destination)
            moved = args.output / ("frozen-source-" + role)
            before_receipt_hash = digest(original)
            commands.run("freeze-source-" + role, ["git", "-C", args.repo, "worktree", "move", source, moved], args.output)
            require(digest(original) == before_receipt_hash, "A raw build receipt was modified during relocation")
            report["builds"][role] = {"manifest": str(original), "sha256": before_receipt_hash,
                                        "server": manifest["binaries"]["server"]}
            report["relocations"][role] = {"original_build_repository": str(source),
                                             "validation_source": str(moved)}
            save(args.output / "result.json", report)
        # This third binary is exclusively an interoperability peer, never a
        # performance arm. Preserve the two full binaries before cleaning the
        # first-party Cargo cache for this explicit reduced service build.
        spec = importlib.util.spec_from_file_location("g_shared_builder", algorithm / "build.py")
        builder = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(builder)
        off_source = args.output / "frozen-source-candidate"
        off_dir = args.output / "off-build"
        off_dir.mkdir()
        before = builder.identity(off_source)
        require(before == json.loads((args.output / "builds/candidate/manifest.json").read_text())["source"],
                "Relocated candidate changed before building the off peer")
        env["CARGO_TARGET_DIR"] = str(target)
        clean = [args.cargo, "clean", "--release", "--offline", "--locked", "-p", "nazo-state", "-p", "nazo-state-server"]
        commands.run("clean-off-peer-first-party", clean, off_source, 120, env)
        off_command = [args.cargo, "build", "--release", "--offline", "--locked", "--message-format=json",
                       "-p", "nazo-state-server", "--bin", "nazo-state-server", "--no-default-features",
                       "--features", "sentinel,vector,probabilistic"]
        log_dir = commands.run("build-off-peer", off_command, off_source, 1200, env)
        cargo_json = off_dir / "cargo.jsonl"
        shutil.copy2(log_dir / "stdout", cargo_json)
        built = builder.artifacts(cargo_json)
        for name, expected in (("nazo_state", set(helper.CORE) - {"timeseries"}),
                               ("nazo_state_server", {"sentinel", "vector", "probabilistic"})):
            rows = [row for row in built if row["target"]["name"] == name]
            require(rows and all(set(row["features"]) == expected for row in rows), "Off peer feature union differs: " + name)
            require(all(row["profile"]["opt_level"] == "3" and not row["profile"]["debug_assertions"] for row in rows),
                    "Off peer code generation differs")
        servers = [row["executable"] for row in built
                   if row.get("executable") and row["target"]["name"] == "nazo-state-server"]
        require(len(servers) == 1, "Expected one off peer executable")
        shutil.copy2(servers[0], off_dir / "server")
        (off_dir / "server").chmod(0o555)
        require(builder.identity(off_source) == before, "Off peer source changed during build")
        off_manifest = {"schema": "pr158.session-g.off-peer-build.v1", "complete": True,
            "source": before, "repository": str(off_source), "profile": report["profile"],
            "rustc": rustc + "\n", "cargo": cargo, "artifacts": built,
            "environment": {name: value for name, value in env.items() if name.startswith("CARGO_PROFILE_") or name in (
                "RUSTC", "CARGO_TARGET_DIR", "CARGO_INCREMENTAL", "CARGO_BUILD_JOBS")},
            "commands": [clean, off_command],
            "binaries": {"server": {"path": str(off_dir / "server"), "sha256": digest(off_dir / "server")}},
            "not_performance": True}
        save(off_dir / "manifest.json", off_manifest)
        report["builds"]["off-peer"] = {"manifest": str(off_dir / "manifest.json"),
            "sha256": digest(off_dir / "manifest.json"), "not_performance": True}
        cpus = sorted(os.sched_getaffinity(0))
        groups = {}
        for cpu in cpus:
            topology = Path(f"/sys/devices/system/cpu/cpu{cpu}/topology/thread_siblings_list")
            groups.setdefault(topology.read_text().strip() if topology.exists() else str(cpu), []).append(cpu)
        require(len(groups) >= 2 and len(cpus) >= 3, "Need at least three logical CPUs in two physical groups")
        first, second = list(groups.values())[:2]
        coordinator, peer, client = first[0], first[1] if len(first) > 1 else first[0], second[0]
        report["cpu_allocation"] = {"coordinator": coordinator, "peer": peer, "client": client,
            "thread_sibling_groups": groups,
            "scope": "Services share one physical group; client uses another. No independent-core or peak-scaling claim."}
        save(args.output / "result.json", report)
        commands.run("actual-legacy-and-off-peer-interop", [sys.executable, native / "compatibility.py",
                     "--repo", frozen, "--baseline-manifest", args.output / "builds/baseline/manifest.json",
                     "--candidate-manifest", args.output / "builds/candidate/manifest.json",
                     "--off-manifest", off_dir / "manifest.json", "--output", args.output / "compatibility",
                     "--service-cpus", coordinator, "--client-cpus", client], args.output, 180, env)
        commands.run("paired-native-ts-panel", [sys.executable, native / "run.py", "--repo", frozen,
                     "--baseline-manifest", args.output / "builds/baseline/manifest.json",
                     "--candidate-manifest", args.output / "builds/candidate/manifest.json",
                     "--baseline-validation-source", args.output / "frozen-source-baseline",
                     "--candidate-validation-source", args.output / "frozen-source-candidate",
                     "--candidate-commit", CANDIDATE,
                     "--driver-manifest", args.output / "wire-build/manifest.json",
                     "--coordinator-cpus", coordinator, "--peer-cpus", peer, "--client-cpus", client,
                     "--runtime-seconds", "900", "--output", args.output / "panel"], args.output, 960, env)
        report["complete"] = True
    except BaseException as error:
        report["failure"] = {"type": type(error).__name__, "message": str(error)}
        (args.output / "failure.txt").write_text(traceback.format_exc())
        raise
    finally:
        report["finished_at_utc"] = helper.now()
        report["host_after"] = helper.host()
        save(args.output / "result.json", report)


if __name__ == "__main__":
    main()
