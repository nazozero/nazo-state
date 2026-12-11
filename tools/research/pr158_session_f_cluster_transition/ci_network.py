#!/usr/bin/env python3
"""Run the existing normal Cluster TCP contracts against only local Nazo nodes.

No performance claims, old-source reproduction, or remote target selection.
Retain every fixture's native Sync files, node logs and observed wire replies.
"""
from __future__ import annotations

import argparse
from datetime import datetime, timezone
import hashlib
import json
import os
from pathlib import Path
import signal
import subprocess
import sys
import traceback

sys.dont_write_bytecode = True
REPO = Path(__file__).resolve().parents[3]
HELPERS = ("cluster.py", "replica.py", "topology.py", "wire.py")


def digest(path):
    with Path(path).open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def save(path, value):
    path.write_text(json.dumps(value, ensure_ascii=False, indent=2, sort_keys=True) + "\n")


def utc():
    return datetime.now(timezone.utc).isoformat(timespec="microseconds")


def interrupted(number, _frame):
    raise TimeoutError(f"local Cluster contract interrupted by signal {number}")


def worker(args):
    sys.path.insert(0, str(REPO / "tools/redis_compat"))
    import cluster
    import wire

    signal.signal(signal.SIGTERM, interrupted)
    signal.signal(signal.SIGALRM, interrupted)
    signal.alarm(240)
    result = {"passed": False, "clock_source": "ci-runner", "started_utc": utc(),
              "candidate_nodes_only": True, "durability": "native Sync", "scenarios": {}}
    try:
        for name, run in (("routing_restart", cluster.run), ("failover_rejoin", cluster.failover)):
            traces = []
            try:
                with wire.recording() as traces:
                    value = run(args.candidate, args.cli, evidence_root=args.output / name)
                result["scenarios"][name] = {"passed": True, "result": value}
            except BaseException as error:
                result["scenarios"][name] = {"passed": False, "error": repr(error),
                                             "traceback": traceback.format_exc()}
                raise
            finally:
                save(args.output / (name + "-wire.json"), traces)
                save(args.output / "result.json", result)
        result["passed"] = True
    finally:
        signal.alarm(0)
        result["ended_utc"] = utc()
        save(args.output / "result.json", result)


def stop_group(child):
    try:
        os.killpg(child.pid, signal.SIGTERM)
    except ProcessLookupError:
        pass
    try:
        child.wait(timeout=5)
    except subprocess.TimeoutExpired:
        pass
    # The leader may already have exited while an owned descendant remains.
    # Signal that process group independently of the leader's wait result.
    try:
        os.killpg(child.pid, signal.SIGKILL)
    except ProcessLookupError:
        pass
    child.wait(timeout=5)


def parent(args):
    args.output.mkdir(parents=True, exist_ok=False)
    assert args.build_receipt is not None
    events = [json.loads(line) for line in args.build_receipt.read_text().splitlines() if line.strip()]
    artifacts = [event for event in events if event.get("reason") == "compiler-artifact"
                 and event.get("target", {}).get("name") == "nazo-state-server"
                 and event.get("executable") == str(args.candidate)]
    assert len(artifacts) == 1, "the tested server needs one actual Cargo executable artifact"
    artifact = artifacts[0]
    assert not artifact["profile"]["test"] and artifact["profile"]["debug_assertions"]
    assert artifact["features"] == ["default", "probabilistic", "sentinel", "timeseries", "vector"]
    assert any(e.get("reason") == "build-finished" and e.get("success") for e in events)
    head = subprocess.check_output(["git", "rev-parse", "HEAD", "HEAD^{tree}"], cwd=REPO,
                                   text=True).splitlines()
    assert head[0] == os.environ["GITHUB_SHA"]
    inputs = {"tools/redis_compat/" + name: digest(REPO / "tools/redis_compat" / name)
              for name in HELPERS}
    for name in ("Cargo.toml", "Cargo.lock", "crates/nazo-state-server/Cargo.toml",
                 ".github/workflows/pr158-session-f-cluster-network.yml",
                 "tools/research/pr158_session_f_cluster_transition/ci_network.py"):
        inputs[name] = digest(REPO / name)
    receipt = {"passed": False, "clock_source": "ci-runner", "started_utc": utc(),
               "source": head, "inputs_sha256": inputs, "artifact": artifact,
               "server": {"path": str(args.candidate), "bytes": args.candidate.stat().st_size,
                          "sha256": digest(args.candidate)},
               "cli": {"path": str(args.cli), "sha256": digest(args.cli)},
               "cargo_messages_sha256": digest(args.build_receipt),
               "scope": "Default-feature debug executable; normal public Cluster commands on loopback Nazo nodes. Native Sync, routing/restart and four-node election/rejoin/manual failover. No full power-loss, UPDATE wire-path incidence or performance claim."}
    save(args.output / "receipt.json", receipt)
    command = [sys.executable, "-B", str(Path(__file__).resolve()), "--worker",
               "--candidate", str(args.candidate), "--cli", str(args.cli), "--output", str(args.output)]
    child = None
    try:
        with (args.output / "stdout.log").open("wb") as out, (args.output / "stderr.log").open("wb") as err:
            child = subprocess.Popen(command, cwd=REPO, stdout=out, stderr=err, start_new_session=True)
            code = child.wait(timeout=270)
        receipt["returncode"] = code
        assert code == 0, f"normal Cluster TCP contract exited {code}; retained original logs and fixtures"
        result = json.loads((args.output / "result.json").read_text())
        assert result["passed"] and set(result["scenarios"]) == {"routing_restart", "failover_rejoin"}
        assert all(row["passed"] for row in result["scenarios"].values())
        assert digest(args.candidate) == receipt["server"]["sha256"]
        assert inputs == {name: digest(REPO / name) for name in inputs}
        receipt["passed"] = True
    except BaseException as error:
        receipt["failure"] = {"error": repr(error), "traceback": traceback.format_exc()}
        raise
    finally:
        unwinding = sys.exc_info()[0] is not None
        cleanup_error = None
        if child is not None:
            try:
                stop_group(child)
            except BaseException as error:
                cleanup_error = error
                receipt["passed"] = False
                receipt["cleanup_failure"] = {"error": repr(error), "traceback": traceback.format_exc()}
        receipt["ended_utc"] = utc()
        save(args.output / "receipt.json", receipt)
        inventory = {str(p.relative_to(args.output)): {"bytes": p.stat().st_size, "sha256": digest(p)}
                     for p in sorted(args.output.rglob("*")) if p.is_file()
                     and p != args.output / "file-hashes.json"}
        save(args.output / "file-hashes.json", inventory)
        if cleanup_error is not None and not unwinding:
            raise RuntimeError("owned process cleanup failed; receipt retained") from cleanup_error


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--candidate", type=Path, required=True)
    p.add_argument("--cli", type=Path, required=True)
    p.add_argument("--output", type=Path, required=True)
    p.add_argument("--build-receipt", type=Path)
    p.add_argument("--worker", action="store_true")
    args = p.parse_args()
    args.candidate = args.candidate.resolve(strict=True)
    args.cli = args.cli.resolve(strict=True)
    args.output = args.output.resolve()
    if args.worker:
        worker(args)
    else:
        assert os.environ.get("GITHUB_ACTIONS") == "true", "dedicated isolated CI entry point"
        parent(args)


if __name__ == "__main__":
    main()
