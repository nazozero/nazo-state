#!/usr/bin/env python3
"""Observe one engine for 30 minutes on an independent CI host.

This is a finite stability observation, not a cross-host performance comparison.
Each memory instance survives 60 consecutive 30-second measurement windows;
workers and maintenance threads restart between windows. The checkpoint profile
uses one durable store and uninterrupted writers for the requested interval.
"""

import argparse
import hashlib
import json
import os
from pathlib import Path
import platform
import subprocess
import time


def sha(path):
    return hashlib.sha256(Path(path).read_bytes()).hexdigest()


def command_output(command):
    return subprocess.check_output(command, text=True).strip()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--profile", required=True, choices=("nazo", "kevy", "valkey", "checkpoint"))
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--valkey-server", required=True)
    args = parser.parse_args()
    args.output.mkdir(parents=True, exist_ok=False)
    cpus = sorted(os.sched_getaffinity(0))[:8]
    affinity = ",".join(map(str, cpus))
    executable = Path("benchmarks/target/release") / ("checkpoint_soak" if args.profile == "checkpoint" else "soak")
    command = ["taskset", "-c", affinity, str(executable)]
    if args.profile == "checkpoint":
        command += ["--seconds", "1800", "--threads", "8", "--keys", "1024",
                    "--checkpoint-ms", "5000", "--directory", str(args.output / "store")]
    else:
        command += ["--engine", args.profile, "--workload", "churn", "--threads", "8",
                    "--shards", "1024", "--keys", "65536", "--payload", "64",
                    "--ttl-ms", "20", "--maintenance-ms", "100", "--warmup", "1",
                    "--seconds", "30", "--repetitions", "60", "--sample-every", "64",
                    "--io-threads", "4", "--valkey-server", args.valkey_server,
                    "--directory", str(args.output / "work")]
    paths = [Path(p) for p in ("Cargo.toml", "Cargo.lock", "benchmarks/Cargo.toml",
                               "benchmarks/Cargo.lock", "benchmarks/build.rs",
                               "benchmarks/scripts/stability_ci.py", ".github/workflows/stability.yml")]
    paths += sorted(Path("src").glob("*.rs")) + sorted(Path("benchmarks/src").rglob("*.rs"))
    metadata = {
        "purpose": "finite retained-state observation; hosts are not equivalent performance repeats",
        "profile": args.profile, "command": command,
        "git_head": command_output(["git", "rev-parse", "HEAD"]),
        "git_tree": command_output(["git", "rev-parse", "HEAD^{tree}"]),
        "rustc": command_output(["rustc", "-Vv"]), "uname": platform.uname()._asdict(),
        "cpu": json.loads(command_output(["lscpu", "--json"])),
        "filesystem": json.loads(command_output(["findmnt", "-J", "-T", str(args.output)])),
        "build_environment": {key: os.environ.get(key) for key in
                              ("RUSTFLAGS", "CARGO_ENCODED_RUSTFLAGS", "CARGO_PROFILE_RELEASE_DEBUG",
                               "CARGO_PROFILE_RELEASE_LTO", "CARGO_PROFILE_RELEASE_CODEGEN_UNITS")},
        "cpus_entire_process_tree": cpus,
        "source_files_sha256": {str(path): sha(path) for path in paths},
        "binary_sha256": {str(executable): sha(executable)},
        "started_unix_seconds": time.time(),
    }
    if args.profile == "valkey":
        metadata["binary_sha256"][args.valkey_server] = sha(args.valkey_server)
        metadata["valkey_version"] = command_output([args.valkey_server, "--version"])
    (args.output / "provenance.json").write_text(json.dumps(metadata, indent=2) + "\n")
    started = time.monotonic()
    with (args.output / "observations.jsonl").open("w") as output, (args.output / "stderr.txt").open("w") as error:
        result = subprocess.run(command, stdout=output, stderr=error)
    status = {"returncode": result.returncode, "elapsed_seconds": time.monotonic() - started, "verified": False}
    try:
        if result.returncode:
            raise ValueError(f"observation process exited {result.returncode}")
        rows = [json.loads(line) for line in (args.output / "observations.jsonl").read_text().splitlines()]
        if args.profile == "checkpoint":
            final = rows[-1]
            if (rows[0]["event"] != "start" or final["event"] != "verified"
                    or not final["per_key_recovery_equal"]
                    or final["committed_ops"] != final["live_sum"]
                    or final["committed_ops"] != final["recovered_sum"]
                    or final["committed_ops"] <= 0
                    or final["checkpoints"] != len(rows) - 2
                    or final["checkpoints"] <= 0):
                raise ValueError("checkpoint acknowledgement or recovery validation failed")
            status.update(committed_ops=final["committed_ops"], checkpoints=final["checkpoints"])
        else:
            if len(rows) != 60:
                raise ValueError(f"expected 60 completed windows, observed {len(rows)}")
            for index, row in enumerate(rows):
                m = row["measurement"]
                if (row["window"] != index or row["harness_version"] < 3
                        or row["config"]["engine"] != args.profile
                        or m["errors"] != 0 or not m["invariant_ok"]
                        or m["successful_operations"] != m["attempted_operations"]
                        or m["successful_operations"] <= 0):
                    raise ValueError(f"window {index} failed validation")
            status.update(windows=len(rows), completed_pairs=sum(row["measurement"]["successful_operations"] for row in rows))
        status["verified"] = True
    except (ValueError, KeyError, IndexError, TypeError) as error:
        status["validation_error"] = str(error)
    (args.output / "status.json").write_text(json.dumps(status, indent=2) + "\n")
    print(json.dumps(status), flush=True)
    if not status["verified"]:
        raise SystemExit(1)


if __name__ == "__main__":
    main()
