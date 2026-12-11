#!/usr/bin/env python3
"""Freeze and compare one PR158 Lua candidate on one dedicated Linux CI runner.

This file is a source-only delivery until invoked by a workflow. Each matrix
entry (hooks, lifecycle, bootstrap) invokes it once with one exact candidate
commit. It creates its own checkout, uses the same absolute source/target/common
driver paths for both builds, retains both build trees, and runs A/A before A/B.
It never installs a toolchain, fetches a remote Git ref, or publishes anything.
"""

import argparse
from collections import Counter
from datetime import datetime, timezone
import fcntl
import hashlib
import json
import math
import os
from pathlib import Path
import platform
import re
import shutil
import subprocess
import sys
import time
import tomllib
import traceback


PARENT = "3207c15d75d926846fde6d3e368d4de81a4dca3d"
EXTERNS = ("nazo_state", "nazo_state_server", "serde_json", "sha1", "libc")
FEATURES = "sentinel,vector,timeseries,probabilistic"
PROFILE = {
    "CARGO_INCREMENTAL": "0",
    "CARGO_PROFILE_RELEASE_OPT_LEVEL": "3",
    "CARGO_PROFILE_RELEASE_LTO": "off",
    "CARGO_PROFILE_RELEASE_DEBUG": "0",
    "CARGO_PROFILE_RELEASE_CODEGEN_UNITS": "128",
}
WORKLOADS = "eval_const,eval_loop,evalsha_loop,fcall_const,fcall_loop,fcall_calls,fcall_gc,get"
ALLOWED_WORKLOADS = set(WORKLOADS.split(",")) | {"fcall_catalog", "fcall_acl", "fcall_bytes_small", "fcall_bytes_large"}
ALLOWED_WORKLOADS.update(f"evalsha_{kind}_{size}" for kind in ("read", "ro") for size in (8, 128, 512))
ALLOWED_WORKLOADS.add("evalsha_write_128")
ALLOWED_WORKLOADS.update("cache_get cache_get_catalog cache_pinned4 cache_pinned3584 cache_pinned3585 cache_mixed cache_hot cache_round_robin cache_skew cache_probe cache_unique cache_history".split())


RUSTC_WRAPPER = r'''#!/usr/bin/env python3
import json, os, sys
entry = {"argv": sys.argv[1:], "cwd": os.getcwd()}
fd = os.open(os.environ["PR158_RUSTC_LOG"], os.O_WRONLY | os.O_CREAT | os.O_APPEND, 0o644)
try:
    data = (json.dumps(entry) + "\n").encode()
    written = os.write(fd, data)
    if written != len(data):
        raise RuntimeError("short rustc invocation log write")
finally:
    os.close(fd)
os.execv(sys.argv[1], sys.argv[1:])
'''


STARTUP_SOURCE = r'''//! Common public-API startup probe; no Lua command is executed.
use nazo_state::{ByteStore, DurableStore, WriteStore};
use nazo_state_server::{EmbeddedCommands, resp_codec::RespVersion};
use serde_json::{Value, json};
use std::{io, path::Path, time::Instant};

fn cpu() -> io::Result<u64> {
    let mut value = libc::timespec { tv_sec: 0, tv_nsec: 0 };
    // SAFETY: the pointer is writable and CLOCK_PROCESS_CPUTIME_ID needs no PID.
    if unsafe { libc::clock_gettime(libc::CLOCK_PROCESS_CPUTIME_ID, &mut value) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(value.tv_sec as u64 * 1_000_000_000 + value.tv_nsec as u64)
}
fn memory() -> io::Result<Value> {
    let text = std::fs::read_to_string("/proc/self/smaps_rollup")?;
    let field = |name: &str| -> io::Result<u64> {
        text.lines().find_map(|line| line.strip_prefix(name))
            .and_then(|line| line.split_whitespace().next())
            .ok_or_else(|| io::Error::other("missing memory field"))?
            .parse().map_err(io::Error::other)
    };
    let status = std::fs::read_to_string("/proc/self/status")?;
    let threads: u64 = status.lines().find_map(|line| line.strip_prefix("Threads:"))
        .ok_or_else(|| io::Error::other("missing Threads"))?.trim().parse().map_err(io::Error::other)?;
    Ok(json!({"rss_kib": field("Rss:")?, "pss_kib": field("Pss:")?, "threads": threads}))
}
fn timed<T>(run: impl FnOnce() -> T) -> io::Result<(T, Value)> {
    let cpu_before = cpu()?;
    let start = Instant::now();
    let result = run();
    let wall_ns = start.elapsed().as_nanos() as u64;
    let cpu_after = cpu()?;
    Ok((result, json!({"wall_ns": wall_ns, "process_cpu_before_ns": cpu_before,
        "process_cpu_after_ns": cpu_after, "process_cpu_ns": cpu_after - cpu_before})))
}
fn finish<'a>(mode: &str, before: Value, store: Value,
    make: impl FnOnce() -> EmbeddedCommands<'a>) -> io::Result<Value> {
    let (runtime, runtime_time) = timed(make)?;
    let after_runtime = memory()?;
    let (mut connection, connect_time) = timed(|| runtime.connect(RespVersion::Resp2))?;
    let (reply, ping_time) = timed(|| connection.command(&[b"PING"]))?;
    if reply? != b"+PONG\r\n" {
        return Err(io::Error::other("startup PING reply differs"));
    }
    let after_ping = memory()?;
    let (_, close_connection) = timed(|| drop(connection))?;
    let (_, close_runtime) = timed(|| drop(runtime))?;
    let after_close = memory()?;
    Ok(json!({"schema": "pr158.lua-startup.v1", "status": "ok", "mode": mode,
        "pid": std::process::id(), "shards": 4, "lua_used": false, "ping_verified": true,
        "store_construction": store, "runtime_construction": runtime_time,
        "connection_construction": connect_time, "first_ping": ping_time,
        "memory_before_store": before, "memory_after_runtime": after_runtime,
        "memory_after_ping": after_ping, "memory_after_close": after_close,
        "connection_close": close_connection, "runtime_close": close_runtime,
        "scope": "fresh process; public store/runtime/connect/PING; no Lua; no page-cache eviction; memory reads outside phase timers"}))
}
fn run(mode: &str, path: &Path) -> io::Result<Value> {
    let before = memory()?;
    match mode {
        "memory" => {
            let (store, timing) = timed(|| ByteStore::new(4))?;
            finish(mode, before, timing, || EmbeddedCommands::memory(&store))
        }
        "write" => {
            let (store, timing) = timed(|| WriteStore::open_with_shards(path, 4))?;
            let store = store?;
            finish(mode, before, timing, || EmbeddedCommands::write(&store))
        }
        "sync" => {
            let (store, timing) = timed(|| DurableStore::open_with_shards(path, 4))?;
            let store = store?;
            finish(mode, before, timing, || EmbeddedCommands::sync(&store))
        }
        _ => Err(io::Error::other("invalid startup mode")),
    }
}
fn main() -> io::Result<()> {
    let args: Vec<_> = std::env::args().collect();
    if args.len() != 3 { return Err(io::Error::other("usage: startup MODE DATA_PATH")); }
    println!("{}", run(&args[1], Path::new(&args[2]))?);
    Ok(())
}
'''


RUNNER_ADAPTER = r'''#!/usr/bin/env python3
"""Preserve the frozen runner, adding separately timed TCP startup evidence."""
import argparse, importlib.util, json, queue, shutil, socket, subprocess, sys, threading, time
from contextlib import contextmanager
from pathlib import Path

parser = argparse.ArgumentParser()
parser.add_argument("--runner", type=Path, required=True)
parser.add_argument("--startup-output", type=Path, required=True)
parser.add_argument("arguments", nargs=argparse.REMAINDER)
options = parser.parse_args()
options.startup_output.mkdir(parents=True, exist_ok=False)
spec = importlib.util.spec_from_file_location("frozen_lua_runner", options.runner)
runner = importlib.util.module_from_spec(spec)
spec.loader.exec_module(runner)
serial = 0

@contextmanager
def recorded_server(binary, directory, mode, cpus):
    global serial
    folder = options.startup_output / f"server-{serial:04d}"
    ordinal = serial
    serial += 1
    folder.mkdir()
    command = ["taskset", "-c", cpus, str(binary), "127.0.0.1:0", "32"]
    if mode != "memory":
        command += [str(directory / "data"), mode]
    record = {"tcp_ordinal": ordinal, "mode": mode, "command": command,
              "directory": str(directory), "ready_definition": "announcement parsed and loopback connect completed",
              "server_connection_limit": 32, "server_shards": None,
              "server_shards_scope": "default selected by the server; not directly observed", "status": "starting"}
    first = queue.Queue(maxsize=1)
    process = None
    reader = None
    with (folder / "server.stdout").open("wb") as stdout, (directory / "server.stderr").open("wb") as stderr:
        try:
            record["before_popen_monotonic_ns"] = time.monotonic_ns()
            process = subprocess.Popen(command, cwd=directory, stdout=subprocess.PIPE, stderr=stderr)
            record["after_popen_monotonic_ns"] = time.monotonic_ns()
            record["pid"] = process.pid
            def drain():
                announced = False
                try:
                    for line in iter(process.stdout.readline, b""):
                        stdout.write(line)
                        stdout.flush()
                        if not announced:
                            first.put(line)
                            announced = True
                finally:
                    if not announced:
                        first.put(b"")
            reader = threading.Thread(target=drain, daemon=True)
            reader.start()
            line = first.get(timeout=20)
            if not line:
                raise RuntimeError("server closed stdout before readiness")
            record["announcement_utf8"] = line.decode()
            address = line.decode().strip().rsplit(" ", 1)[-1]
            port = int(address.rsplit(":", 1)[1])
            with socket.create_connection(("127.0.0.1", port), timeout=5):
                pass
            record["ready_monotonic_ns"] = time.monotonic_ns()
            record["spawn_to_ready_ns"] = record["ready_monotonic_ns"] - record["before_popen_monotonic_ns"]
            record["smaps_rollup_after_ready"] = Path(f"/proc/{process.pid}/smaps_rollup").read_text()
            record["status"] = "ready"
            yield process, port, command
        except BaseException as error:
            record["error"] = repr(error)
            raise
        finally:
            if process is not None:
                if process.poll() is None:
                    process.terminate()
                try:
                    process.wait(timeout=5)
                except subprocess.TimeoutExpired:
                    process.kill()
                    process.wait()
                record["server_exit_code"] = process.returncode
                if reader is not None:
                    reader.join(timeout=5)
                    record["stdout_fully_drained"] = not reader.is_alive()
                process.stdout.close()
            record["finished_monotonic_ns"] = time.monotonic_ns()
            stderr.flush()
            shutil.copyfile(directory / "server.stderr", folder / "server.stderr")
            (folder / "startup.json").write_text(json.dumps(record, indent=2) + "\n")

runner.server = recorded_server
remaining = options.arguments
if remaining and remaining[0] == "--":
    remaining = remaining[1:]
sys.argv = [str(options.runner), *remaining]
raise SystemExit(runner.main())
'''


def require(condition, message):
    if not condition:
        raise ValueError(message)


def now():
    return datetime.now(timezone.utc).isoformat()


def sha(path):
    with Path(path).open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def write_json(path, value):
    Path(path).write_text(json.dumps(value, indent=2) + "\n")


def git(repo, *args):
    return subprocess.check_output(["git", "-C", str(repo), *args])


def rows_from(path):
    rows = [json.loads(line) for line in Path(path).read_text().splitlines() if line.strip()]
    require(any(row.get("reason") == "build-finished" and row.get("success") for row in rows),
            f"Cargo build-finished success is missing: {path}")
    return [row for row in rows if row.get("reason") == "compiler-artifact"]


def library(rows, name):
    found = [(row, Path(filename)) for row in rows
             if row["target"]["name"] == name and row["target"]["kind"] == ["lib"]
             and str(row["profile"]["opt_level"]) == "3" and not row["profile"]["test"]
             for filename in row["filenames"] if filename.endswith(".rlib")]
    require(len(found) == 1, f"{name}: expected one O3 runtime rlib, found {len(found)}")
    return found[0]


def signatures(rows):
    return Counter(json.dumps({"package": row["package_id"], "target": row["target"]["name"],
        "kind": row["target"]["kind"], "features": sorted(row["features"]),
        "profile": row["profile"]}, sort_keys=True) for row in rows)


def rustc_options(argv):
    options = {}
    for index, arg in enumerate(argv):
        value = argv[index + 1] if arg == "-C" and index + 1 < len(argv) else arg[2:] if arg.startswith("-C") else None
        if value is not None:
            key, _, setting = value.partition("=")
            options[key] = setting or "yes"
    return options


def flag(argv, name):
    try:
        return argv[argv.index(name) + 1]
    except (ValueError, IndexError):
        return None


def verify_codegen(row, log, filename=None):
    expected = row["target"]["name"].replace("-", "_")
    suffix = None
    if filename is not None:
        suffix = filename.stem.removeprefix("lib" + expected)
    matches = []
    for entry in log:
        argv = entry["argv"]
        if flag(argv, "--crate-name") != expected:
            continue
        if row["target"]["kind"] == ["bin"] and flag(argv, "--crate-type") != "bin":
            continue
        opts = rustc_options(argv)
        if suffix is not None and opts.get("extra-filename") != suffix:
            continue
        matches.append((entry, opts))
    require(len(matches) == 1, f"ambiguous/missing rustc invocation for {expected}: {len(matches)}")
    entry, opts = matches[0]
    require(opts.get("opt-level") == "3" and opts.get("codegen-units") == "128",
            f"wrong actual O3/CGU flags for {expected}: {opts}")
    require(opts.get("debuginfo", "0") == "0" and opts.get("lto", "off") in ("off", "no"),
            f"wrong actual debug/LTO flags for {expected}: {opts}")
    return {"argv": entry["argv"], "resolved_codegen": opts,
            "defaults": "omitted debuginfo=0 and lto=off are rustc defaults"}


def warm_catalog_aa_decision(summary, protocol):
    """Fail closed before A/B unless every prospective warm A/A case passes."""
    require(summary.get("valid") is True, "warm catalog A/A evidence is invalid")
    panels = summary.get("panels", [])
    require(len(panels) == 1, "warm catalog A/A requires exactly one Memory panel")
    panel = panels[0]
    require(panel.get("comparison") == "A/A" and panel.get("valid") is True
        and panel.get("catalog_state") == protocol["catalog_state"], "wrong warm catalog A/A panel")
    expected = {(path, mode, workload) for path in protocol["paths"]
        for mode in protocol["modes"] for workload in protocol["workloads"]}
    cells = len(expected) * protocol["blocks_per_panel"] * 2
    require(cells == protocol["expected_aa_cells"] and cells * 2 == protocol["expected_measured_cells"],
        "warm catalog declared totals are inconsistent")
    require(panel.get("planned_cells") == panel.get("observed_cells") == cells,
        "warm catalog A/A cell count differs from the declaration")
    cases = panel.get("cases", [])
    observed = [(case.get("path"), case.get("mode"), case.get("workload")) for case in cases]
    require(len(observed) == len(expected) and set(observed) == expected,
        "warm catalog A/A case inventory differs from the declaration")
    failed = []
    for key, case in zip(observed, cases):
        require(case.get("valid") is True and case.get("catalog_state") == protocol["catalog_state"],
            "invalid warm catalog A/A case")
        gate = case.get("aa_attribution_gate", {})
        require(gate.get("panel_valid") is True and type(gate.get("passed")) is bool,
            "warm catalog A/A gate has no whole-panel integrity proof")
        metrics = gate.get("metrics", {})
        passed = True
        for metric, (lower, upper) in protocol["aa_bounds_peer_over_parent"].items():
            item = metrics.get(metric, {})
            median = item.get("median_peer_over_parent")
            require(item.get("lower") == lower and item.get("upper") == upper
                and type(median) in (int, float) and math.isfinite(median),
                "warm catalog A/A metric is missing or its bounds changed")
            within = lower <= median <= upper
            require(item.get("passed") is within, "warm catalog A/A metric gate is inconsistent")
            passed = passed and within
        require(gate["passed"] is passed, "warm catalog A/A case gate is inconsistent")
        if not passed:
            failed.append(dict(zip(("path", "mode", "workload"), key)))
    return {"passed": not failed, "aa_cells": cells, "aa_cases": len(expected),
        "failed_cases": failed, "ab_allowed": not failed,
        "policy": "all declared warm A/A cases must pass before any A/B cell; no retries or threshold changes"}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--repository", type=Path, required=True, help="existing local CI clone containing both commits")
    parser.add_argument("--parent", default=PARENT, help="full 40-character parent commit SHA; defaults to the inherited frozen parent")
    parser.add_argument("--candidate", required=True, help="full 40-character candidate commit SHA")
    parser.add_argument("--label", choices=("hooks", "lifecycle", "bootstrap", "selection", "metadata", "arguments", "evalsha", "completion", "cache"), required=True)
    parser.add_argument("--output", type=Path, required=True, help="new evidence directory, outside the build workspace")
    parser.add_argument("--work", type=Path, help="new private workspace under RUNNER_TEMP")
    parser.add_argument("--driver-source", type=Path, required=True)
    parser.add_argument("--runner-source", type=Path, required=True)
    parser.add_argument("--analyzer-source", type=Path, required=True)
    parser.add_argument("--toolchain-bin", type=Path, help="installed Rust 1.100.0 bin; otherwise rustup which is used")
    parser.add_argument("--features", default=FEATURES, help="explicit server capabilities; Cargo defaults stay enabled")
    parser.add_argument("--metadata-oracle-gate", action="store_true", help="run both shared metadata public oracles on each role before performance")
    parser.add_argument("--catalog-state", choices=("as-is", "public-command"), default="as-is",
        help="public-command selects the separate, frozen warm catalog study; as-is preserves the inherited protocol")
    parser.add_argument("--completion-study", action="store_true", help="frozen eager completion ownership study")
    parser.add_argument("--evalsha-study", action="store_true", help="frozen complete cache-hit identity/recovery study")
    parser.add_argument("--cache-study", action="store_true", help="frozen public exact-LRU cache lifecycle study")
    parser.add_argument("--blocks", type=int, default=3)
    parser.add_argument("--seconds", type=float, default=0.5)
    parser.add_argument("--min-samples", type=int, default=1000)
    parser.add_argument("--warmup-samples", type=int, default=32)
    parser.add_argument("--startup-samples", type=int, default=3)
    parser.add_argument("--modes", default="memory,write,sync")
    parser.add_argument("--workloads", default=WORKLOADS, help="memory-mode workloads")
    parser.add_argument("--durable-workloads", default="fcall_calls,eval_loop,get")
    parser.add_argument("--seed", type=int, default=15804)
    args = parser.parse_args()
    require(sys.platform == "linux", "this CI evidence protocol requires Linux")
    require(re.fullmatch(r"[0-9a-f]{40}", args.parent), "parent must be an exact lowercase commit SHA")
    require(re.fullmatch(r"[0-9a-f]{40}", args.candidate), "candidate must be an exact lowercase commit SHA")
    require(args.blocks > 0 and math.isfinite(args.seconds) and args.seconds > 0
            and args.min_samples > 0 and args.warmup_samples >= 0 and args.startup_samples > 0,
            "invalid observation counts/durations")
    modes = args.modes.split(",")
    require(modes and len(set(modes)) == len(modes) and set(modes) <= {"memory", "write", "sync"}, "invalid modes")
    workloads = args.workloads.split(",")
    require(workloads and len(set(workloads)) == len(workloads) and set(workloads) <= ALLOWED_WORKLOADS, "invalid workloads")
    durable_workloads = args.durable_workloads.split(",")
    require(durable_workloads and len(set(durable_workloads)) == len(durable_workloads)
            and set(durable_workloads) <= ALLOWED_WORKLOADS, "invalid durable workloads")
    require(set(FEATURES.split(",")) <= set(args.features.split(",")), "full server capabilities must stay enabled")
    require(not args.metadata_oracle_gate or args.label == "metadata", "metadata oracle gate requires label metadata")
    require((args.label == "evalsha") is args.evalsha_study, "evalsha label and protocol flag must agree")
    evalsha_protocol = None
    if args.evalsha_study:
        from lua_evalsha_gate import load_protocol
        evalsha_protocol = load_protocol(Path(__file__).with_name("evalsha_protocol.json"))
        require(args.parent == evalsha_protocol["parent_commit"] and args.candidate == evalsha_protocol["candidate_commit"]
            and args.catalog_state == "as-is" and not args.metadata_oracle_gate, "evalsha frozen production pair/state differs")
        require(modes == evalsha_protocol["modes"] and workloads == evalsha_protocol["workloads"]
            and args.blocks == evalsha_protocol["blocks_per_panel"] and args.seconds == evalsha_protocol["seconds_per_cell"]
            and args.min_samples == evalsha_protocol["min_samples_per_cell"] and args.warmup_samples == evalsha_protocol["warmup_samples"]
            and args.seed == evalsha_protocol["seed"] and args.features == evalsha_protocol["explicit_features"]
            and PROFILE == evalsha_protocol["profile"], "evalsha case/timing/features/profile protocol differs")
    require((args.label == "completion") is args.completion_study, "completion label and protocol flag must agree")
    completion_protocol = None
    if args.completion_study:
        from lua_completion_ci import load_protocol as load_completion, verify_source_pair
        completion_protocol = load_completion(Path(__file__).with_name("completion_protocol.json"))
        require(args.parent == completion_protocol["parent_commit"] and args.candidate == completion_protocol["candidate_commit"]
            and args.catalog_state == "as-is" and not args.metadata_oracle_gate and not args.evalsha_study,
            "completion frozen pair/state differs")
        require(modes == completion_protocol["modes"] and workloads == completion_protocol["workloads"]
            and args.blocks == completion_protocol["blocks_per_panel"] and args.seconds == completion_protocol["seconds_per_cell"]
            and args.min_samples == completion_protocol["min_samples_per_cell"] and args.warmup_samples == completion_protocol["warmup_samples"]
            and args.seed == completion_protocol["seed"] and args.features == completion_protocol["explicit_features"]
            and PROFILE == completion_protocol["profile"], "completion timing/features/profile declaration differs")
        completion_source_proof = verify_source_pair(args.repository.resolve(), completion_protocol)
    require((args.label == "cache") is args.cache_study, "cache label and protocol flag must agree")
    cache_protocol = None
    if args.cache_study:
        from lua_cache_ci import load_protocol as load_cache, verify_source_pair as verify_cache_sources
        cache_protocol = load_cache(Path(__file__).with_name("cache_protocol.json"))
        require(args.parent == cache_protocol["parent_commit"] and args.candidate == cache_protocol["candidate_commit"]
            and args.catalog_state == "as-is" and not args.metadata_oracle_gate
            and not args.evalsha_study and not args.completion_study, "cache frozen pair/state differs")
        require(modes == cache_protocol["modes"] and workloads == cache_protocol["memory_workloads"]
            and durable_workloads == cache_protocol["durable_workloads"]
            and args.blocks == cache_protocol["blocks_per_panel"] and args.seconds == cache_protocol["seconds_per_cell"]
            and args.min_samples == cache_protocol["min_samples_per_cell"] and args.warmup_samples == cache_protocol["warmup_samples"]
            and args.seed == cache_protocol["seed"] and args.features == cache_protocol["explicit_features"]
            and PROFILE == cache_protocol["profile"], "cache timing/workloads/features/profile declaration differs")
        cache_source_proof = verify_cache_sources(args.repository.resolve(), cache_protocol)
    catalog_protocol = None
    catalog_protocol_path = Path(__file__).with_name("warm_catalog_protocol.json")
    if args.catalog_state == "public-command":
        catalog_protocol = json.loads(catalog_protocol_path.read_text())
        require(catalog_protocol["schema"] == "pr158.lua-warm-command-catalog.v1", "wrong warm catalog protocol")
        require(args.parent == catalog_protocol["parent_commit"] and args.candidate == catalog_protocol["candidate_commit"]
            and args.label == catalog_protocol["label"] and args.catalog_state == catalog_protocol["catalog_state"],
            "warm catalog production pair/state differs from the predeclared protocol")
        require(modes == catalog_protocol["modes"] and workloads == catalog_protocol["workloads"]
            and args.blocks == catalog_protocol["blocks_per_panel"] and args.seconds == catalog_protocol["seconds_per_cell"]
            and args.min_samples == catalog_protocol["min_samples_per_cell"] and args.warmup_samples == catalog_protocol["warmup_samples"]
            and args.seed == catalog_protocol["seed"], "warm catalog case/duration/order protocol differs")
        require(args.features == catalog_protocol["explicit_features"] and PROFILE == catalog_protocol["profile"]
            and args.metadata_oracle_gate is catalog_protocol["metadata_oracle_gate"], "warm catalog feature/profile/oracle protocol differs")
    runner_temp = Path(os.environ["RUNNER_TEMP"]).resolve()
    require(runner_temp.is_dir(), "RUNNER_TEMP must exist")
    allowed = sorted(os.sched_getaffinity(0))
    require(len(allowed) >= 2, "at least two available logical CPUs are required")
    server_cpus, driver_cpus = ",".join(map(str, allowed[:-1])), str(allowed[-1])
    repo = args.repository.resolve()
    for commit in (args.parent, args.candidate):
        require(git(repo, "rev-parse", commit + "^{commit}").decode().strip() == commit, f"missing commit {commit}")
    suffix = "-warm-catalog" if catalog_protocol else "-identity" if evalsha_protocol else "-completion" if completion_protocol else "-public-cache" if cache_protocol else ""
    work = (args.work or runner_temp / ("pr158-lua-" + args.label + suffix)).resolve()
    out = args.output.resolve()
    require(work.is_relative_to(runner_temp) and work != runner_temp, "workspace must be a private RUNNER_TEMP child")
    require(not work.exists() and not out.exists(), "workspace/output already exists; raw evidence is never overwritten")
    require(not out.is_relative_to(work) and not work.is_relative_to(out), "workspace and evidence directory must be separate")
    require(not repo.is_relative_to(work) and not work.is_relative_to(repo), "workspace must not overlap the input repository")
    if args.toolchain_bin:
        toolchain = args.toolchain_bin.resolve()
    else:
        rustc = subprocess.check_output(["rustup", "which", "--toolchain", "1.100.0", "rustc"], text=True).strip()
        toolchain = Path(rustc).resolve().parent
    lock_path = runner_temp / "pr158-lua-heavy.lock"
    with lock_path.open("a+") as lock:
        try:
            fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except BlockingIOError:
            print(json.dumps({"status": "resource-busy", "lock": str(lock_path), "utc": now()}), flush=True)
            return 75
        work.mkdir(parents=True)
        out.mkdir(parents=True)
        common = out / "common"
        common.mkdir()
        source, target = work / "source", work / "target"
        env = os.environ.copy()
        removed = []
        for key in list(env):
            if key == "CARGO" or key.startswith("CARGO_") or key.startswith("RUST"):
                removed.append(key)
                del env[key]
        env.update(PROFILE)
        env.update(CARGO_BUILD_JOBS=str(min(2, len(allowed))), CARGO_HOME=str(work / "cargo-home"),
            CARGO_TARGET_DIR=str(target), RUSTC=str(toolchain / "rustc"), RUSTDOC=str(toolchain / "rustdoc"),
            RUSTC_WRAPPER=str(common / "rustc-wrapper.py"), PYTHONDONTWRITEBYTECODE="1",
            PATH=str(toolchain) + os.pathsep + env.get("PATH", ""))
        manifest = {"schema": "pr158.lua-remote-ci.v1", "status": "running", "started": now(),
            "label": args.label, "parent_commit": args.parent, "candidate_commit": args.candidate,
            "catalog_state": args.catalog_state, "catalog_protocol": catalog_protocol,
            "evalsha_protocol": evalsha_protocol,
            "completion_protocol": completion_protocol,
            "cache_protocol": cache_protocol,
            "source_directory": str(source), "target_directory_during_each_build": str(target),
            "workspace": str(work), "lock": str(lock_path), "runner": list(platform.uname()),
            "affinity": allowed, "server_cpus": server_cpus, "driver_cpus": driver_cpus,
            "cpuinfo": Path("/proc/cpuinfo").read_text(), "commands": [], "builds": {},
            "builder_sha256": sha(__file__), "removed_environment_names": sorted(removed),
            "environment": {key: env[key] for key in env if key.startswith(("CARGO_", "RUST"))},
            "profile_scope": "runtime O3/LTO off/debug0/CGU128; host/build variants retained separately",
            "startup_scope": ("no standalone embedded startup panel; attached TCP spawn-to-ready precedes public COMMAND and is diagnostic only; workload cold follows COMMAND then prepare"
                if catalog_protocol else "embedded public construction/connect/PING probe and TCP spawn-to-ready; cold command follows prepare; no page-cache eviction"),
            "path_contract": {"embedded_shards": 4, "tcp_connection_limit": 32, "tcp_shards": None,
                "tcp_shards_scope": "server default; not directly observed; positional 32 is connection limit",
                "embedded_api": "command",
                "comparison": "within each path; cross-path deltas include server default topology and API differences"},
            "raw_scope": "all measurement/build logs, histograms, server stdout/stderr and startup evidence; driver-managed temporary WAL directories are not archived"}
        if catalog_protocol:
            manifest["warm_catalog_ab_started"] = False
        if evalsha_protocol:
            manifest["startup_scope"] = "no standalone startup panel; attached TCP startup diagnostic precedes SCRIPT LOAD/cold; every measured EVALSHA includes fresh VM preparation/compilation"
        if cache_protocol:
            manifest["startup_scope"] = "whole cell includes open/preload/history/cold/warmup/measure/verify/close and durable normal reopen; no GC/trim; unique child-family CPU is not added to phase CPU"

        def save():
            write_json(out / "manifest.json", manifest)

        def run(name, command, cwd, run_env=None, timeout=None):
            stdout, stderr = out / (name + ".stdout"), out / (name + ".stderr")
            stdout.parent.mkdir(parents=True, exist_ok=True)
            entry = {"name": name, "command": [str(part) for part in command], "cwd": str(cwd), "started": now()}
            manifest["commands"].append(entry)
            save()
            print(json.dumps({"status": name, "utc": now()}), flush=True)
            start = time.monotonic_ns()
            with stdout.open("wb") as output, stderr.open("wb") as error:
                try:
                    result = subprocess.run(entry["command"], cwd=cwd, env=run_env or env,
                        stdout=output, stderr=error, pass_fds=(lock.fileno(),), timeout=timeout)
                    entry["exit_code"] = result.returncode
                except BaseException as exception:
                    entry.update(error=repr(exception), timed_out=isinstance(exception, subprocess.TimeoutExpired))
                    raise
                finally:
                    output.flush()
                    error.flush()
                    entry.update(finished=now(), wall_ns=time.monotonic_ns() - start,
                        stdout=str(stdout), stderr=str(stderr), stdout_sha256=sha(stdout), stderr_sha256=sha(stderr))
                    save()
            if result.returncode:
                print(json.dumps({"failed_stage": name,
                    "stderr_tail": stderr.read_text(errors="replace")[-8000:],
                    "stdout_tail": stdout.read_text(errors="replace")[-2000:]}),
                    file=sys.stderr, flush=True)
            require(result.returncode == 0, f"{name} failed; all available logs retained")
            return stdout

        def check_binaries():
            for build in manifest["builds"].values():
                for item in build["executables"].values():
                    require(sha(item["path"]) == item["sha256"], f"frozen ELF changed: {item['path']}")

        try:
            save()
            for origin, name in ((args.driver_source, "lua_path_bench.rs"), (args.runner_source, "lua_research.py"),
                                 (args.analyzer_source, "lua_research_analyze.py")):
                shutil.copyfile(origin.resolve(), common / name)
            if catalog_protocol:
                shutil.copyfile(catalog_protocol_path, common / "warm_catalog_protocol.json")
            support = args.driver_source.resolve().parent / "lua_path_bench/evalsha.rs"
            if support.is_file():
                (common / "lua_path_bench").mkdir()
                shutil.copyfile(support, common / "lua_path_bench/evalsha.rs")
            completion_support = args.driver_source.resolve().parent / "lua_path_bench/completion.rs"
            if completion_support.is_file():
                (common / "lua_path_bench").mkdir(exist_ok=True)
                shutil.copyfile(completion_support, common / "lua_path_bench/completion.rs")
            cache_support = args.driver_source.resolve().parent / "lua_path_bench/cache.rs"
            if cache_support.is_file():
                (common / "lua_path_bench").mkdir(exist_ok=True)
                shutil.copyfile(cache_support, common / "lua_path_bench/cache.rs")
            if evalsha_protocol:
                require(support.is_file(), "evalsha driver support source missing")
                shutil.copyfile(args.driver_source.resolve().parent / "lua_evalsha_recovery.rs", common / "lua_evalsha_recovery.rs")
                for name in ("evalsha_protocol.json", "lua_evalsha_sources.py", "lua_evalsha_gate.py", "lua_evalsha_ci.py", "lua_evalsha_analyze.py"):
                    shutil.copyfile(Path(__file__).with_name(name), common / name)
            if completion_protocol:
                for name in ("completion_protocol.json", "lua_completion_ci.py", "lua_completion_panel.py", "lua_completion_analyze.py",
                             "lua_evalsha_ci.py", "lua_evalsha_gate.py", "lua_evalsha_sources.py"):
                    shutil.copyfile(Path(__file__).with_name(name), common / name)
                completion_support = args.driver_source.resolve().parent / "lua_path_bench/completion.rs"
                require(completion_support.is_file(), "completion driver support missing")
                (common / "lua_path_bench").mkdir(exist_ok=True)
                shutil.copyfile(completion_support, common / "lua_path_bench/completion.rs")
                manifest["completion_source_proof"] = completion_source_proof
            if cache_protocol:
                require(cache_support.is_file(), "cache driver support missing")
                for name in ("cache_protocol.json", "lua_cache_ci.py", "lua_cache_panel.py", "lua_cache_analyze.py",
                             "lua_evalsha_ci.py", "lua_evalsha_gate.py", "lua_evalsha_sources.py"):
                    shutil.copyfile(Path(__file__).with_name(name), common / name)
                manifest["cache_source_proof"] = cache_source_proof
            (common / "lua_startup_probe.rs").write_text(STARTUP_SOURCE)
            (common / "rustc-wrapper.py").write_text(RUSTC_WRAPPER)
            (common / "rustc-wrapper.py").chmod(0o755)
            (common / "runner_adapter.py").write_text(RUNNER_ADAPTER)
            shutil.copyfile(__file__, common / "lua_remote_ci.py")
            manifest["common_files"] = {str(path.relative_to(common)): sha(path) for path in common.rglob("*") if path.is_file()}
            rustc = subprocess.check_output([str(toolchain / "rustc"), "-Vv"], text=True, env=env)
            cargo = subprocess.check_output([str(toolchain / "cargo"), "-V"], text=True, env=env)
            require("release: 1.100.0\n" in rustc and cargo.startswith("cargo 1.100.0 "), "Rust/Cargo 1.100.0 is required")
            manifest.update(rustc=rustc, cargo=cargo)
            (out / "candidate.diff").write_bytes(git(repo, "diff", "--binary", args.parent, args.candidate))
            manifest["candidate_diff_sha256"] = sha(out / "candidate.diff")
            if evalsha_protocol:
                require(git(repo, "diff", "--name-only", args.parent, args.candidate).decode().splitlines()
                    == ["crates/nazo-state-server/src/script.rs", "docs/convergence/source-manifest.json"],
                    "evalsha comparison contains additional production changes")
            # The CI input is shallow and the explicitly fetched comparison
            # objects may have no branch ref. Use that already verified object
            # database directly instead of a second clone's object selection.
            run("checkout-worktree", ["git", "-C", str(repo), "worktree", "add",
                "--detach", "--no-checkout", str(source), args.parent], work)
            all_rows = {}
            for role, commit in (("parent", args.parent), ("candidate", args.candidate)):
                require(shutil.disk_usage(work).free >= 2 * 1024 ** 3, "less than 2 GiB free; no cache or evidence is deleted")
                run(role + "/checkout", ["git", "checkout", "--detach", "--force", commit], source)
                require(not git(source, "status", "--porcelain=v1", "--untracked-files=all"), "checkout is not clean")
                if catalog_protocol:
                    require(sha(source / "crates/nazo-state-server/src/commands/catalog.json")
                        == catalog_protocol["preprocessing"]["source_catalog_sha256"], "warm catalog source inventory changed")
                if evalsha_protocol or completion_protocol or cache_protocol:
                    frozen_protocol = evalsha_protocol or completion_protocol or cache_protocol
                    require(git(source, "rev-parse", "HEAD^{tree}").decode().strip() == frozen_protocol[role + "_tree"],
                        "frozen evalsha product tree differs")
                    checked = run(role + "/source-manifest-before", [sys.executable, "tools/source_manifest.py", "check"], source)
                    require(json.loads(checked.read_text()).get("passed") is True, "complete frozen source manifest failed")
                build_dir = out / role
                build_env = env.copy()
                build_env["PR158_RUSTC_LOG"] = str(build_dir / "rustc-invocations.jsonl")
                package = tomllib.loads((source / "crates/nazo-state-server/Cargo.toml").read_text())["package"]
                build_env["CARGO_PKG_VERSION"] = package["version"]
                identity = {"role": role, "commit": commit,
                    "tree": git(source, "rev-parse", "HEAD^{tree}").decode().strip(),
                    "cargo_lock_sha256": sha(source / "Cargo.lock"), "features_requested": args.features,
                    "driver_source_sha256": sha(common / "lua_path_bench.rs"), "rustc": rustc,
                    "common_driver_sources": {str(path.relative_to(common)): sha(path)
                        for path in [common / "lua_path_bench.rs", *sorted((common / "lua_path_bench").glob("*.rs"))]},
                    "source_directory": str(source), "profile_environment": PROFILE, "executables": {}}
                build_json = run(role + "/cargo-build", [str(toolchain / "cargo"), "build", "--locked", "--release",
                    "--message-format=json-render-diagnostics", "--features", args.features,
                    "-p", "nazo-state-server", "--bin", "nazo-state-server"], source, build_env)
                rows = rows_from(build_json)
                all_rows[role] = rows
                invocations = [json.loads(line) for line in (build_dir / "rustc-invocations.jsonl").read_text().splitlines()]
                server = [row for row in rows if row["target"]["name"] == "nazo-state-server"
                          and row["target"]["kind"] == ["bin"] and row.get("executable")]
                require(len(server) == 1 and str(server[0]["profile"]["opt_level"]) == "3", "missing O3 server executable")
                selected = {name: library(rows, name) for name in EXTERNS}
                identity["actual_codegen"] = {"server": verify_codegen(server[0], invocations)}
                identity["actual_features"] = {name: row["features"] for name, (row, _) in selected.items()}
                if evalsha_protocol or completion_protocol or cache_protocol:
                    from lua_evalsha_ci import verify_build, runtime_libraries
                    frozen_protocol = evalsha_protocol or completion_protocol or cache_protocol
                    identity["full_feature_verification"] = verify_build(rows, frozen_protocol)
                    identity["runtime_libraries"] = runtime_libraries(rows, frozen_protocol, sha)
                    write_json(build_dir / "measured-runtime-libraries.json", identity["runtime_libraries"])
                for name, (row, filename) in selected.items():
                    identity["actual_codegen"][name] = verify_codegen(row, invocations, filename)
                write_json(build_dir / "cargo-artifacts.json", rows)
                identity["artifact_files"] = {filename: {"sha256": sha(filename), "bytes": Path(filename).stat().st_size}
                    for row in rows for filename in row["filenames"] if Path(filename).is_file()}
                identity["runtime_externs"] = {name: {"path": str(filename), "sha256": sha(filename)}
                    for name, (_, filename) in selected.items()}
                directories = sorted({str(Path(filename).parent) for row in rows for filename in row["filenames"]
                    if filename.endswith((".rlib", ".so"))})
                frozen = {"server": Path(server[0]["executable"])}
                standalone = [("driver", "lua_path_bench"), ("startup", "lua_startup_probe")]
                if evalsha_protocol:
                    standalone.append(("recovery", "lua_evalsha_recovery"))
                for kind, name in standalone:
                    binary = work / name
                    command = [str(toolchain / "rustc"), "--edition=2024", "--crate-name", name,
                        "-C", "opt-level=3", "-C", "lto=off", "-C", "debuginfo=0", "-C", "codegen-units=128"]
                    for directory in directories:
                        command += ["-L", "dependency=" + directory]
                    for extern, (_, filename) in selected.items():
                        command += ["--extern", extern + "=" + str(filename)]
                    command += [str(common / (name + ".rs")), "-o", str(binary)]
                    run(role + "/link-" + kind, command, source, build_env)
                    frozen[kind] = binary
                for kind, origin in frozen.items():
                    destination = build_dir / kind
                    shutil.copy2(origin, destination)
                    with destination.open("rb") as stream:
                        require(stream.read(4) == b"\x7fELF", f"not an ELF: {destination}")
                    destination.chmod(0o555)
                    identity["executables"][kind] = {"path": str(destination), "sha256": sha(destination),
                        "bytes": destination.stat().st_size}
                if evalsha_protocol:
                    from lua_evalsha_ci import run_oracles
                    identity["evalsha_oracles"] = run_oracles(role=role, protocol=evalsha_protocol, source=source,
                        out=out, toolchain=toolchain, features=args.features, build_env=build_env, run=run,
                        rows_from=rows_from, verify_codegen=verify_codegen, sha=sha,
                        product_runtime=identity["full_feature_verification"], product_libraries=identity["runtime_libraries"])
                    checked = run(role + "/source-manifest-after", [sys.executable, "tools/source_manifest.py", "check"], source)
                    require(json.loads(checked.read_text()).get("passed") is True, "frozen source changed after optimized gates")
                if completion_protocol:
                    from lua_completion_ci import run_oracles as run_completion_oracles
                    identity["completion_oracles"] = run_completion_oracles(role=role, protocol=completion_protocol, source=source,
                        out=out, toolchain=toolchain, features=args.features, build_env=build_env, run=run,
                        rows_from=rows_from, verify_codegen=verify_codegen, sha=sha,
                        product_runtime=identity["full_feature_verification"], product_libraries=identity["runtime_libraries"])
                    checked = run(role + "/source-manifest-after", [sys.executable, "tools/source_manifest.py", "check"], source)
                    require(json.loads(checked.read_text()).get("passed") is True, "frozen completion source changed after gates")
                if cache_protocol:
                    from lua_cache_ci import run_oracles as run_cache_oracles
                    identity["cache_oracles"] = run_cache_oracles(role=role, protocol=cache_protocol, source=source,
                        out=out, toolchain=toolchain, features=args.features, build_env=build_env, run=run,
                        rows_from=rows_from, verify_codegen=verify_codegen, sha=sha,
                        product_runtime=identity["full_feature_verification"], product_libraries=identity["runtime_libraries"])
                    checked = run(role + "/source-manifest-after", [sys.executable, "tools/source_manifest.py", "check"], source)
                    require(json.loads(checked.read_text()).get("passed") is True, "frozen cache source changed after gates")
                if args.metadata_oracle_gate:
                    gate_json = run(role + "/metadata-oracle-build", [str(toolchain / "cargo"), "test",
                        "--locked", "--release", "--features", args.features, "-p", "nazo-state-server",
                        "--test", "tcp", "--test", "embedded_commands", "--no-run",
                        "--message-format=json-render-diagnostics"], source, build_env)
                    gate_rows = rows_from(gate_json)
                    gate_invocations = [json.loads(line) for line in (build_dir / "rustc-invocations.jsonl").read_text().splitlines()]
                    write_json(build_dir / "metadata-oracle-cargo-artifacts.json", gate_rows)
                    expected_tests = {
                        "tcp": "protocol::lua_command_metadata::lua_command_metadata_preserves_tcp_errors_acl_and_write_prefix",
                        "embedded_commands": "lua_command_metadata_preserves_embedded_errors_acl_and_write_prefix",
                    }
                    identity["metadata_oracle_gate"] = []
                    for target_name, test_name in expected_tests.items():
                        found = [row for row in gate_rows if row["target"]["name"] == target_name
                            and row["target"]["kind"] == ["test"] and row["profile"]["test"] and row.get("executable")]
                        require(len(found) == 1, f"expected one metadata oracle executable for {target_name}")
                        artifact = found[0]
                        require(str(artifact["profile"]["opt_level"]) == "3"
                            and sorted(artifact["features"]) == sorted(server[0]["features"]),
                            "metadata oracle profile/features differ from the measured server")
                        test_binary = Path(artifact["executable"])
                        test_hash = sha(test_binary)
                        listed = run(role + "/metadata-oracle-" + target_name + "-list",
                            [test_binary, "lua_command_metadata_", "--list", "--format", "terse"], source, build_env, timeout=120)
                        names = [line.removesuffix(": test") for line in listed.read_text().splitlines() if line.endswith(": test")]
                        require(names == [test_name], f"wrong metadata oracle test inventory: {names}")
                        observed = run(role + "/metadata-oracle-" + target_name,
                            [test_binary, test_name, "--exact", "--test-threads=1", "--nocapture", "--color", "never"],
                            source, build_env, timeout=240)
                        text = observed.read_text()
                        require(re.search(r"test " + re.escape(test_name) + r" \.\.\. ok", text)
                            and re.search(r"test result: ok\. 1 passed; 0 failed; 0 ignored; 0 measured;", text),
                            "metadata oracle did not actually execute exactly one passing test")
                        require(sha(test_binary) == test_hash, "metadata oracle executable changed during execution")
                        identity["metadata_oracle_gate"].append({"test": test_name, "artifact": artifact,
                            "sha256": test_hash, "codegen": verify_codegen(artifact, gate_invocations), "status": "passed"})
                    for item in identity["executables"].values():
                        require(sha(item["path"]) == item["sha256"], "frozen measured executable changed during oracle gates")
                require(not git(source, "status", "--porcelain=v1", "--untracked-files=all"), "source changed during build")
                identity["sources_unchanged"] = True
                write_json(build_dir / "identity.json", identity)
                manifest["builds"][role] = identity
                retained = work / ("retained-target-" + role)
                target.rename(retained)
                identity["retained_target"] = str(retained)
                for filename, item in identity["artifact_files"].items():
                    item["retained_path"] = str(retained / Path(filename).relative_to(target))
                for item in identity["runtime_externs"].values():
                    item["retained_path"] = str(retained / Path(item["path"]).relative_to(target))
                for item in identity.get("runtime_libraries", {}).values():
                    item["retained_path"] = str(retained / Path(item["path"]).relative_to(target))
                write_json(build_dir / "identity.json", identity)
                save()
            require(signatures(all_rows["parent"]) == signatures(all_rows["candidate"]),
                "actual Cargo artifact features/profiles/dependency identity differ; comparison stopped")
            require(manifest["builds"]["parent"]["cargo_lock_sha256"] == manifest["builds"]["candidate"]["cargo_lock_sha256"],
                "Cargo.lock differs; dependency attribution needs a separate protocol")
            manifest["features_profiles_dependency_identity_equal"] = True
            if catalog_protocol or evalsha_protocol or completion_protocol or cache_protocol:
                manifest["actual_artifact_signatures"] = {role: signatures(rows) for role, rows in all_rows.items()}
            save()

            if cache_protocol:
                from lua_cache_ci import run_study as run_cache_study
                outcome = run_cache_study(protocol=cache_protocol, manifest=manifest, out=out, work=work,
                    common=common, lock_path=lock_path, lock_fd=lock.fileno(), server_cpus=server_cpus,
                    driver_cpus=driver_cpus, run=run, save=save, check_binaries=check_binaries)
                require(all(sha(common / name) == expected for name, expected in manifest["common_files"].items()),
                    "cache common research source changed")
                check_binaries()
                manifest.update(status=outcome["status"], finished=now(), panel_order=outcome["panel_order"],
                    frozen_binaries_unchanged=True, startup_quantile_claim=False)
                save()
                inventory = {str(path.relative_to(out)): {"sha256": sha(path), "bytes": path.stat().st_size}
                    for path in out.rglob("*") if path.is_file()}
                write_json(out / "evidence-sha256.json", inventory)
                print(json.dumps({"status": outcome["status"], "output": str(out)}), flush=True)
                return 0

            if completion_protocol:
                from lua_completion_ci import run_study as run_completion_study
                outcome = run_completion_study(protocol=completion_protocol, manifest=manifest, out=out, work=work,
                    common=common, lock_path=lock_path, lock_fd=lock.fileno(), server_cpus=server_cpus,
                    driver_cpus=driver_cpus, run=run, save=save, check_binaries=check_binaries,
                    aa_gate=warm_catalog_aa_decision)
                require(all(sha(common / name) == expected for name, expected in manifest["common_files"].items()), "completion common source changed")
                check_binaries()
                manifest.update(status=outcome["status"], finished=now(), panel_order=outcome["panel_order"],
                    frozen_binaries_unchanged=True, startup_quantile_claim=False)
                save()
                inventory = {str(path.relative_to(out)): {"sha256": sha(path), "bytes": path.stat().st_size}
                    for path in out.rglob("*") if path.is_file()}
                write_json(out / "evidence-sha256.json", inventory)
                print(json.dumps({"status": outcome["status"], "output": str(out)}), flush=True)
                return 0

            if evalsha_protocol:
                from lua_evalsha_ci import run_study
                outcome = run_study(protocol=evalsha_protocol, manifest=manifest, out=out, work=work,
                    common=common, lock_path=lock_path, lock_fd=lock.fileno(), server_cpus=server_cpus,
                    driver_cpus=driver_cpus, run=run, save=save, check_binaries=check_binaries,
                    aa_gate=warm_catalog_aa_decision)
                require(all(sha(common / name) == expected for name, expected in manifest["common_files"].items()),
                    "common study source changed during execution")
                check_binaries()
                manifest.update(status=outcome["status"], finished=now(), panel_order=outcome["panel_order"],
                    frozen_binaries_unchanged=True, startup_quantile_claim=False)
                save()
                inventory = {str(path.relative_to(out)): {"sha256": sha(path), "bytes": path.stat().st_size}
                    for path in out.rglob("*") if path.is_file()}
                write_json(out / "evidence-sha256.json", inventory)
                print(json.dumps({"status": outcome["status"], "output": str(out)}), flush=True)
                return 0

            # Optional excluded-runtime correctness gates can be inserted here
            # by the workflow integration, before any performance observation.
            panels = []
            catalog_replies = []
            warm_catalog_ab_allowed = True
            cases = []
            if "memory" in modes:
                cases.append(("memory", "memory", args.workloads))
            durable_modes = ",".join(mode for mode in modes if mode != "memory")
            if durable_modes:
                cases.append(("durable", durable_modes, args.durable_workloads))
            for panel, aa in (("aa", True), ("ab", False)):
                if catalog_protocol and not aa:
                    require(warm_catalog_ab_allowed, "A/B entered without warm catalog A/A permission")
                check_binaries()
                roles = {"parent": manifest["builds"]["parent"],
                         "peer": manifest["builds"]["parent" if aa else "candidate"]}
                if not catalog_protocol:
                    startup = out / (panel + "-embedded-startup")
                    startup.mkdir()
                    with (startup / "runs.jsonl").open("w") as raw:
                        index = 0
                        for mode in modes:
                            for repeat in range(args.startup_samples):
                                order = ("parent", "peer") if repeat % 2 == 0 else ("peer", "parent")
                                for role in order:
                                    data = work / "startup-data" / panel / f"cell-{index:04d}"
                                    data.mkdir(parents=True)
                                    stdout = run(f"{panel}-embedded-startup/cell-{index:04d}", ["taskset", "-c", server_cpus,
                                        roles[role]["executables"]["startup"]["path"], mode, str(data)], work, timeout=120)
                                    result = json.loads(stdout.read_text())
                                    require(result.get("status") == "ok" and result.get("ping_verified") is True
                                        and result.get("lua_used") is False and result.get("mode") == mode, "startup oracle failed")
                                    record = {"cell": index, "repeat": repeat, "mode": mode, "role": role,
                                        "comparison": "A/A" if aa else "A/B", "result": result,
                                        "binary_sha256": roles[role]["executables"]["startup"]["sha256"]}
                                    raw.write(json.dumps(record) + "\n")
                                    raw.flush()
                                    index += 1
                for group, group_modes, group_workloads in cases:
                    name = panel + "-" + group
                    panels.append(out / name)
                    command = [sys.executable, str(common / "runner_adapter.py"), "--runner", str(common / "lua_research.py"),
                        "--startup-output", str(out / (name + "-tcp-startup")), "--",
                        "--parent-driver", roles["parent"]["executables"]["driver"]["path"],
                        "--candidate-driver", roles["peer"]["executables"]["driver"]["path"],
                        "--parent-server", roles["parent"]["executables"]["server"]["path"],
                        "--candidate-server", roles["peer"]["executables"]["server"]["path"],
                        "--parent-identity", str(out / "parent/identity.json"),
                        "--candidate-identity", str(out / ("parent" if aa else "candidate") / "identity.json"),
                        "--output", str(out / name), "--data-root", str(work / "bench-data" / name),
                        "--lock", str(lock_path), "--lock-fd", str(lock.fileno()),
                        "--blocks", str(args.blocks), "--seconds", str(args.seconds), "--min-samples", str(args.min_samples),
                        "--warmup-samples", str(args.warmup_samples), "--paths", "embedded,tcp", "--modes", group_modes,
                        "--workloads", group_workloads, "--server-cpus", server_cpus, "--driver-cpus", driver_cpus,
                        "--seed", str(args.seed)]
                    if catalog_protocol:
                        command += ["--catalog-state", args.catalog_state]
                    if aa:
                        command.append("--aa")
                    elif catalog_protocol:
                        manifest["warm_catalog_ab_started"] = True
                        save()
                    run(name + "-panel", command, work)
                    for raw in (out / name / "runs.jsonl").read_text().splitlines():
                        result = json.loads(raw)["result"]
                        require(result["seconds"] >= result["requested_seconds"], "measured duration below requested duration")
                        if catalog_protocol:
                            prime = result.get("catalog_prime", {})
                            require(result.get("catalog_state") == args.catalog_state and prime.get("verified") is True
                                and prime.get("position") == catalog_protocol["preprocessing"]["position"]
                                and prime.get("requests") == catalog_protocol["preprocessing"]["requests"], "warm catalog preprocessing missing")
                            for field in ("top_level_commands", "total_rows_including_subcommands", "row_fields", "inventory_sha1"):
                                require(prime.get(field) == catalog_protocol["preprocessing"][field], "warm catalog inventory verification differs")
                            catalog_replies.append((prime["command_reply_bytes"], prime["command_reply_sha1"]))
                    check_binaries()
                if catalog_protocol and aa:
                    run("aa-analysis", [sys.executable, str(common / "lua_research_analyze.py"), *map(str, panels),
                        "--output", str(out / "aa-analysis")], work)
                    decision = warm_catalog_aa_decision(json.loads((out / "aa-analysis/summary.json").read_text()), catalog_protocol)
                    manifest.update(warm_catalog_aa_decision=decision, warm_catalog_ab_started=False)
                    warm_catalog_ab_allowed = decision["ab_allowed"]
                    save()
                    if not warm_catalog_ab_allowed:
                        break
            if catalog_protocol:
                expected_cells = catalog_protocol["expected_measured_cells"] if warm_catalog_ab_allowed else catalog_protocol["expected_aa_cells"]
                require(len(catalog_replies) == expected_cells, "warm catalog panel is incomplete")
                require(len(set(catalog_replies)) == 1, "COMMAND replies differ across warm cells or roles")
                manifest["catalog_verification"] = {"verified_cells": len(catalog_replies),
                    "command_reply_bytes": catalog_replies[0][0], "command_reply_sha1": catalog_replies[0][1],
                    "same_reply_all_roles_and_cells": True, "position": catalog_protocol["preprocessing"]["position"]}
                save()
            run("analysis", [sys.executable, str(common / "lua_research_analyze.py"), *map(str, panels),
                "--output", str(out / "analysis")], work)
            require(all(sha(common / name) == expected for name, expected in manifest["common_files"].items()), "common source changed")
            check_binaries()
            status = "inconclusive" if catalog_protocol and not warm_catalog_ab_allowed else "complete"
            manifest.update(status=status, finished=now(), panel_order=[panel.name for panel in panels],
                startup_quantile_claim=False, frozen_binaries_unchanged=True)
            save()
            inventory = {str(path.relative_to(out)): {"sha256": sha(path), "bytes": path.stat().st_size}
                for path in out.rglob("*") if path.is_file()}
            write_json(out / "evidence-sha256.json", inventory)
            print(json.dumps({"status": status, "output": str(out)}), flush=True)
            return 0
        except BaseException as error:
            manifest.update(status="failed", failed_at=now(), error=repr(error), traceback=traceback.format_exc())
            save()
            if evalsha_protocol:
                try:
                    inventory = {str(path.relative_to(out)): {"sha256": sha(path), "bytes": path.stat().st_size}
                        for path in out.rglob("*") if path.is_file() and path.name != "evidence-sha256.json"}
                    write_json(out / "evidence-sha256.json", inventory)
                except BaseException as inventory_error:
                    manifest["failure_inventory_error"] = repr(inventory_error)
                    save()
            print(json.dumps({"status": "failed", "error": repr(error), "output": str(out)}), file=sys.stderr, flush=True)
            return 130 if isinstance(error, KeyboardInterrupt) else 1


if __name__ == "__main__":
    raise SystemExit(main())
