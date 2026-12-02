"""Replay the eight native smoke processes with prebuilt fixed-work drivers."""
import argparse
import json
import os
from pathlib import Path
import subprocess

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("directory", type=Path, help="contains af-bin and integration-bin")
parser.add_argument("--worker", type=int, default=0)
parser.add_argument("--controller", type=int, default=1)
args = parser.parse_args()
root = args.directory.resolve()
output = root / "raw"
output.mkdir(exist_ok=True)
environment = os.environ | {"AUDIT_STEPS": "2000000", "AUDIT_CPUS": str(args.worker)}
for repetition, seed in enumerate([4101, 4102], start=1):
    workloads = ["read", "tx2"] if repetition == 1 else ["tx2", "read"]
    arms = ["af", "integration"] if repetition == 1 else ["integration", "af"]
    for workload in workloads:
        for arm in arms:
            command = [
                "taskset", "-c", f"{args.worker},{args.controller}", str(root / f"{arm}-bin"),
                "--engine", "nazo", "--workload", workload, "--mode", "memory",
                "--pass", "throughput", "--threads", "1", "--shards", "256",
                "--keys", "8192", "--payload", "64", "--seconds", "2",
                "--warmup", "0.25", "--seed", str(seed), "--directory", str(root / "unused"),
            ]
            raw = subprocess.check_output(command, env=environment)
            path = output / f"{repetition}-{workload}-{arm}.json"
            path.write_bytes(raw)
            result = json.loads(raw)["result"]
            measurement = result["measurement"]
            counter = "transactions" if workload == "tx2" else "read_operations"
            assert measurement[counter] == measurement["operations"] == 2_000_000
            assert measurement["latency"]["samples"] == 0
            assert result["warmup"]["operations"] == 256_000
            assert result["warmup"]["errors"] == measurement["errors"] == 0
            assert result["oracle"]["passed"] and result["oracle"]["verified_keys"] == 8192
