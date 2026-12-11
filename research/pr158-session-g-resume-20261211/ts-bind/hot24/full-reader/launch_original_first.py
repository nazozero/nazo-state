#!/usr/bin/env python3
"""One-shot launcher for the already published Hot24 independent reader.

This file contains no artifact interpretation or acceptance rules. It records
the exact launch, preserves stdout/stderr and the first result, and never retries.
Invoke only after root supplies and authorizes the original artifact metadata.
"""
import argparse
import datetime as dt
import hashlib
import json
import os
from pathlib import Path
import signal
import subprocess
import sys

ROOT = Path("/workspace/scratch/024e410a9d99")
PREP = ROOT / "g-results/ts-bind-hot-reader-preparation"
OUTPUT = ROOT / "g-results/ts-bind-hot-original-first"
FREEZE = "61bbd0271c5091fdf1921735e1e7f6a4fe384e7fb9b0eb06c3467c4aceb532a4"
PUBLISHED = "093aa7f628523065bcfc16f678f722653498c97e"
IDENTITY = "01cb274cff8733c27891dec5fc9452455b163bb203ea244c90975acf79ede0fe"
CACHE = "8b89d6a897611dc6d63a3a4ad4d5d9740131bf295b1c770cc93860ff2c04f699"


def utc():
    return dt.datetime.now(dt.timezone.utc).isoformat()


def proof(path):
    value, size = hashlib.sha256(), 0
    with path.open("rb") as stream:
        while block := stream.read(1024 * 1024):
            value.update(block)
            size += len(block)
    return {"path": str(path), "bytes": size, "sha256": value.hexdigest()}


def write(path, value):
    with path.open("x") as stream:
        json.dump(value, stream, sort_keys=True, indent=2, allow_nan=False)
        stream.write("\n")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--download-receipt", required=True, type=Path)
    parser.add_argument("--download-sha256", required=True)
    parser.add_argument("--api-metadata", required=True, type=Path)
    parser.add_argument("--api-sha256", required=True)
    args = parser.parse_args()
    OUTPUT.mkdir(parents=True, exist_ok=True)
    names = ["launch.json", "completion.json", "stdout.log", "stderr.log", "report.json", "source-digests.json"]
    if any((OUTPUT / name).exists() for name in names):
        raise SystemExit("First-run output already exists; no overwrite or automatic retry is permitted")
    argv = [sys.executable, str(PREP / "hot_outer_v1.py"),
            "--identity", str(PREP / "study-identity-89db-first.json"), "--identity-sha256", IDENTITY,
            "--download-receipt", str(args.download_receipt), "--download-sha256", args.download_sha256,
            "--api-metadata", str(args.api_metadata), "--api-sha256", args.api_sha256,
            "--repo", str(ROOT / "nazo-state-g"),
            "--source-cache", str(PREP / "prefix-source-digests-first.json"), "--source-cache-sha256", CACHE,
            "--objects-helper", str(ROOT / "g-results/ts-bind-first-use/outer-native-objects.py"),
            "--metrics-module", str(ROOT / "g-results/ts-bind-hot-preparation/audit-preparation/hot_metrics_v1.py"),
            "--cache-output", str(OUTPUT / "source-digests.json"), "--output", str(OUTPUT / "report.json")]
    environment = dict(os.environ, GIT_NO_LAZY_FETCH="1", PYTHONDONTWRITEBYTECODE="1",
                       GIT_ALTERNATE_OBJECT_DIRECTORIES=str(ROOT / "g-ts-source-audit.git/objects"))
    launch = dict(schema="session-g.ts-hot.original-first-launch.v1", at_utc=utc(), argv=argv,
                  cwd=str(PREP), reader_published_commit=PUBLISHED, frozen_reader_sha256=FREEZE,
                  original_run=48856166807, original_job=150234400138,
                  original_head="89db6ef49da2953918b285b357b24cb4c4d3a13b",
                  affinity=sorted(os.sched_getaffinity(0)), launcher=proof(Path(__file__)),
                  product_execution=False, measurements_rerun=False,
                  environment={key: environment[key] for key in
                               ("GIT_NO_LAZY_FETCH", "PYTHONDONTWRITEBYTECODE", "GIT_ALTERNATE_OBJECT_DIRECTORIES")})
    write(OUTPUT / "launch.json", launch)
    completion = dict(launch, reader_started=False, reader_exit_code=None,
                      timed_out=False, acceptance_interpreted_by_launcher=False)
    child = None
    try:
        if launch["affinity"] != [6, 7, 8]:
            raise ValueError("Launch requires explicit taskset -c 6-8")
        frozen = PREP / "outer-final-freeze-v2.json"
        if proof(frozen)["sha256"] != FREEZE:
            raise ValueError("Published reader freeze changed")
        freeze = json.loads(frozen.read_bytes())
        for name, expected in freeze["code"].items():
            actual = proof(PREP / name)
            if (actual["bytes"], actual["sha256"]) != (expected["bytes"], expected["sha256"]):
                raise ValueError("Frozen reader body changed: " + name)
        dependencies = {"hot_evidence_v1.py": PREP / "hot_evidence_v1.py",
                        "hot_metrics_v1.py": ROOT / "g-results/ts-bind-hot-preparation/audit-preparation/hot_metrics_v1.py",
                        "outer-native-objects.py": ROOT / "g-results/ts-bind-first-use/outer-native-objects.py"}
        for name, path in dependencies.items():
            if proof(path)["sha256"] != freeze["existing_published_dependencies"][name]["sha256"]:
                raise ValueError("Existing published dependency changed: " + name)
        for path, expected in ((args.download_receipt, args.download_sha256),
                               (args.api_metadata, args.api_sha256)):
            if proof(path)["sha256"] != expected:
                raise ValueError("Root-supplied original metadata bytes do not match: " + str(path))
        with (OUTPUT / "stdout.log").open("xb") as stdout, (OUTPUT / "stderr.log").open("xb") as stderr:
            child = subprocess.Popen(argv, cwd=PREP, env=environment, stdout=stdout, stderr=stderr,
                                     start_new_session=True)
            completion.update(reader_started=True, reader_pid=child.pid, reader_started_at=utc())
            try:
                completion["reader_exit_code"] = child.wait(timeout=1800)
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
                completion["reader_exit_code"] = child.returncode
                completion["reader_group_stopped"] = True
            except Exception as error:
                completion["reader_cleanup_error"] = repr(error)
        completion["finished_at_utc"] = utc()
        completion["retained_outputs"] = {name: proof(OUTPUT / name) for name in names
                                          if name not in ("completion.json",) and (OUTPUT / name).is_file()}
        write(OUTPUT / "completion.json", completion)
    print(json.dumps({"output_directory": str(OUTPUT), "reader_started": completion["reader_started"],
                      "reader_exit_code": completion["reader_exit_code"], "timed_out": completion["timed_out"],
                      "error": completion.get("launch_or_execution_error")}))
    return 0 if completion["reader_exit_code"] == 0 and "launch_or_execution_error" not in completion else 1


if __name__ == "__main__":
    raise SystemExit(main())
