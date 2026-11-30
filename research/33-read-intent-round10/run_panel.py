#!/usr/bin/env python3
"""Execute each frozen P10 observation at most once under the shared timing lock."""
import argparse
import datetime
import fcntl
import gzip
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys
import time


def sha(path):
    with open(path, "rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def write_json(path, value, exclusive=False):
    data = (json.dumps(value, ensure_ascii=False, indent=2) + "\n").encode()
    if exclusive:
        with open(path, "xb") as stream:
            stream.write(data)
            stream.flush()
            os.fsync(stream.fileno())
    else:
        temporary = path.with_suffix(path.suffix + ".tmp")
        with open(temporary, "wb") as stream:
            stream.write(data)
            stream.flush()
            os.fsync(stream.fileno())
        os.replace(temporary, path)


def check_inputs(root, manifest, binary):
    for name, expected in manifest["inputs"].items():
        if sha(root / name) != expected:
            raise RuntimeError(f"frozen input changed: {name}")
    if sha(binary) != manifest["binary_sha256"]:
        raise RuntimeError("frozen benchmark binary changed")


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--binary", type=Path, required=True)
    parser.add_argument("--manifest", type=Path, required=True)
    parser.add_argument("--timeout", type=int, default=180)
    args = parser.parse_args()
    directory = Path(__file__).resolve().parent
    root = directory.parent.parent
    manifest = json.loads(args.manifest.read_text())
    binary = args.binary.resolve()
    plan = json.loads((directory / "plan.json").read_text())
    attempts = directory / "results" / "attempts"
    raw = directory / "results" / "raw"
    compact = directory / "results" / "compact"
    for target in [attempts, raw, compact]:
        target.mkdir(parents=True, exist_ok=True)
    failures = []
    for number, row in enumerate(plan, 1):
        receipt = attempts / (row["id"] + ".json")
        if receipt.exists():
            previous = json.loads(receipt.read_text())
            if previous.get("state") != "succeeded":
                failures.append(row["id"])
            continue
        with open("/tmp/nazo-state-round5-timing.lock", "a+b") as lock:
            waiting = time.monotonic_ns()
            fcntl.flock(lock.fileno(), fcntl.LOCK_EX)
            acquired = time.monotonic_ns()
            if receipt.exists():
                continue
            check_inputs(root, manifest, binary)
            command = [str(binary)]
            for key, value in {
                "mode": row["mode"], "hash": row["hash"], "pass": row["bench_pass"],
                "threads": row["threads"], "ops": row["ops"], "warmup-ops": row["warmup_ops"],
                "singles": row["singles"], "pairs": row["pairs"], "shards": row["shards"],
                "bytes": row["bytes"], "percent": ",".join(map(str, row["percent"])), "seed": row["seed"],
            }.items():
                command.extend(["--" + key, str(value)])
            started = {
                "id": row["id"], "state": "started", "plan": row, "command": command,
                "binary_sha256": manifest["binary_sha256"], "manifest_sha256": sha(args.manifest),
                "lock_inode": os.fstat(lock.fileno()).st_ino,
                "lock_wait_ns": acquired - waiting,
                "utc": datetime.datetime.now(datetime.timezone.utc).isoformat(),
                "monotonic_start_ns": time.monotonic_ns(),
            }
            write_json(receipt, started, exclusive=True)
            stdout = stderr = b""
            code = None
            failure = None
            try:
                process = subprocess.run(command, stdout=subprocess.PIPE, stderr=subprocess.PIPE,
                                         pass_fds=(lock.fileno(),), timeout=args.timeout, check=False)
                stdout, stderr, code = process.stdout, process.stderr, process.returncode
                if code != 0:
                    failure = f"exit {code}"
            except subprocess.TimeoutExpired as error:
                stdout, stderr = error.stdout or b"", error.stderr or b""
                failure = "timeout"
            finally:
                for kind, data in [("stdout", stdout), ("stderr", stderr)]:
                    target = raw / (row["id"] + "." + kind + ".gz")
                    with open(target, "xb") as stream:
                        stream.write(gzip.compress(data, compresslevel=6, mtime=0))
            try:
                result = json.loads(stdout)
                if not result["oracle"]["passed"]:
                    raise ValueError("oracle failed")
                if result["measurement"]["calls"] != row["threads"] * row["ops"]:
                    raise ValueError("incomplete operation count")
                if result["config"]["mode"] != row["mode"]:
                    raise ValueError("incorrect mode")
                # Raw streams retain every exact bucket. Compact output is a
                # convenience only and cannot replace raw distribution review.
                for phase in [result.get("warmup"), result["measurement"]]:
                    if phase:
                        for distribution in phase["latency"].values():
                            distribution.pop("histogram", None)
                write_json(compact / (row["id"] + ".json"), result, exclusive=True)
            except (ValueError, KeyError, TypeError) as error:
                failure = f"{failure or ''}; output: {error}"
            completed = dict(started, state="succeeded" if failure is None else "failed",
                             exit_code=code, error=failure, monotonic_end_ns=time.monotonic_ns(),
                             stdout_sha256=hashlib.sha256(stdout).hexdigest(),
                             stderr_sha256=hashlib.sha256(stderr).hexdigest())
            write_json(receipt, completed)
            # The inherited fd keeps the same lock alive throughout the child.
            fcntl.flock(lock.fileno(), fcntl.LOCK_UN)
        if failure:
            failures.append(row["id"])
            print(f"{number}/{len(plan)} FAILED {row['id']}: {failure}", flush=True)
            # A correctness/launch failure requires inspection, not automatic retry.
            break
        print(f"{number}/{len(plan)} {row['id']} complete", flush=True)
    write_json(directory / "results" / "runner-status.json", {
        "planned": len(plan), "attempts": len(list(attempts.glob('*.json'))),
        "failed_or_uncertain": failures,
    })
    if failures:
        sys.exit(1)


if __name__ == "__main__":
    main()
