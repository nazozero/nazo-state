#!/usr/bin/env python3
"""One-shot launch of separately published remaining semantic audit.

Contains no scientific interpretation, retries, product or metric execution.
It verifies publication and preserves the separate first supplemental result.
"""
import argparse
import datetime as dt
import hashlib
import json
import os
from pathlib import Path
import re
import signal
import subprocess
import sys

ROOT = Path("/workspace/scratch/024e410a9d99")
OUTPUT = ROOT / "g-results/ts-bind-hot-semantic-continuation-first"


def utc(): return dt.datetime.now(dt.timezone.utc).isoformat()


def proof(path):
    digest, size = hashlib.sha256(), 0
    with path.open("rb") as stream:
        while block := stream.read(1024 * 1024):
            digest.update(block)
            size += len(block)
    return dict(path=str(path), bytes=size, sha256=digest.hexdigest())


def write(path, value):
    with path.open("x") as stream:
        json.dump(value, stream, sort_keys=True, indent=2, allow_nan=False)
        stream.write("\n")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--freeze", required=True, type=Path)
    parser.add_argument("--freeze-sha256", required=True)
    parser.add_argument("--publication", required=True)
    args = parser.parse_args()
    names = ("launch.json", "completion.json", "stdout.log", "stderr.log", "report.json", "reads.jsonl")
    OUTPUT.mkdir(parents=True, exist_ok=True)
    if any((OUTPUT / name).exists() for name in names):
        raise SystemExit("Supplement first output already exists; overwrite and automatic retry are forbidden")
    environment = dict(os.environ, GIT_NO_LAZY_FETCH="1", PYTHONDONTWRITEBYTECODE="1",
        GIT_ALTERNATE_OBJECT_DIRECTORIES=str(ROOT / "g-ts-source-audit.git/objects"))
    launch = dict(schema="session-g.ts-hot.semantic-continuation-first-launch.v1", started_at=utc(),
        original_run=48856166807, original_head="89db6ef49da2953918b285b357b24cb4c4d3a13b",
        first_failure_report_sha256="83057878b5571f0c94e8951830d6358f3f4386f6badfc4029eba1a3952c3dbf8",
        first_supplement_report_sha256="e4444c33a8b65b346f2815482980ae6705e2f472a8dbaebd8dc94ab830b4479a",
        freeze=dict(path=str(args.freeze), sha256=args.freeze_sha256), publication=args.publication,
        affinity=sorted(os.sched_getaffinity(0)), launcher=proof(Path(__file__)),
        product_execution=False, metrics_recomputed=False, original_first_report_overwritten=False,
        environment={key:environment[key] for key in ("GIT_NO_LAZY_FETCH", "PYTHONDONTWRITEBYTECODE", "GIT_ALTERNATE_OBJECT_DIRECTORIES")})
    write(OUTPUT / "launch.json", launch)
    completion = dict(launch, coordinator_started=False, coordinator_exit_code=None,
                      timed_out=False, acceptance_interpreted_by_launcher=False)
    child = None
    try:
        if launch["affinity"] != [6, 7, 8] or re.fullmatch("[0-9a-f]{40}", args.publication) is None:
            raise ValueError("Explicit CPU6-8 and exact native Git publication required")
        raw = args.freeze.read_bytes()
        if hashlib.sha256(raw).hexdigest() != args.freeze_sha256:
            raise ValueError("Frozen supplemental contract changed")
        freeze = json.loads(raw)
        if freeze["ready_for_actual_semantic_continuation"] is not True:
            raise ValueError("Supplemental review has not closed")
        published = subprocess.run(["git", "-C", str(ROOT / "nazo-state-g"), "show",
            args.publication + ":" + freeze["publication_path"]], env=environment,
            stdout=subprocess.PIPE, stderr=subprocess.PIPE, timeout=90, check=True).stdout
        if published != raw:
            raise ValueError("Actual published freeze does not match reviewed local bytes")
        for item in freeze["modules"].values():
            actual = proof(Path(item["path"]))
            if actual["sha256"] != item["sha256"]:
                raise ValueError("Frozen supplemental module changed: " + item["path"])
        for item in freeze["python_dependencies"].values():
            if proof(Path(item["path"]))["sha256"] != item["sha256"]:
                raise ValueError("Existing published Python dependency changed: " + item["path"])
        if freeze["launcher"]["sha256"] != launch["launcher"]["sha256"]:
            raise ValueError("Actual launcher differs from published freeze")
        argv = [sys.executable, freeze["modules"]["coordinator"]["path"], "--freeze", str(args.freeze),
                "--freeze-sha256", args.freeze_sha256, "--output", str(OUTPUT / "report.json"),
                "--ledger", str(OUTPUT / "reads.jsonl")]
        completion["argv"] = argv
        with (OUTPUT / "stdout.log").open("xb") as stdout, (OUTPUT / "stderr.log").open("xb") as stderr:
            child = subprocess.Popen(argv, cwd=Path(freeze["modules"]["coordinator"]["path"]).parent,
                env=environment, stdout=stdout, stderr=stderr, start_new_session=True)
            completion.update(coordinator_started=True, coordinator_pid=child.pid, coordinator_started_at=utc())
            try:
                completion["coordinator_exit_code"] = child.wait(timeout=1800)
            except subprocess.TimeoutExpired:
                completion["timed_out"] = True
                raise
    except BaseException as error:
        completion["launch_or_execution_error"] = type(error).__name__ + ": " + str(error)
    finally:
        if child is not None and child.poll() is None:
            try:
                try:
                    os.killpg(child.pid, signal.SIGKILL)
                except ProcessLookupError:
                    pass
                child.wait(timeout=10)
                completion.update(coordinator_exit_code=child.returncode, coordinator_group_stopped=True)
            except Exception as error:
                completion["cleanup_error"] = repr(error)
        completion["finished_at"] = utc()
        completion["retained_outputs"] = {name:proof(OUTPUT/name) for name in names
                                          if name != "completion.json" and (OUTPUT/name).is_file()}
        write(OUTPUT / "completion.json", completion)
    print(json.dumps({"output": str(OUTPUT), "coordinator_started": completion["coordinator_started"],
        "exit_code": completion["coordinator_exit_code"], "timed_out": completion["timed_out"],
        "error": completion.get("launch_or_execution_error")}))
    return 0 if completion["coordinator_exit_code"] == 0 and "launch_or_execution_error" not in completion else 1


if __name__ == "__main__":
    raise SystemExit(main())
