"""Paired Linux loopback benchmark with fixed clients, data size and acknowledgement policy."""
import argparse
import contextlib
import hashlib
import json
import os
from pathlib import Path
import random
import socket
import statistics
import subprocess
import tempfile
import time


def digest(path):
    with path.open("rb") as file:
        return hashlib.file_digest(file, "sha256").hexdigest()


@contextlib.contextmanager
def server(binary, redis, mode, cores):
    with tempfile.TemporaryDirectory() as tmp:
        if redis:
            with socket.socket() as sock:
                sock.bind(("127.0.0.1", 0))
                port = sock.getsockname()[1]
            cmd = [binary, "--bind", "127.0.0.1", "--port", str(port), "--save", "",
                   "--logfile", "redis.log", "--appendonly", "no" if mode == "memory" else "yes"]
            if mode != "memory":
                cmd += ["--appendfsync", "always" if mode == "sync-group" else "no",
                        "--auto-aof-rewrite-percentage", "0"]
        else:
            cmd = [binary, "127.0.0.1:0", "4"]
            if mode != "memory":
                cmd += [tmp, mode]
        proc = subprocess.Popen(cmd, cwd=tmp, stdout=subprocess.PIPE,
                                preexec_fn=lambda: os.sched_setaffinity(0, cores))
        try:
            if not redis:
                port = int(proc.stdout.readline().decode().strip().rsplit(":", 1)[1])
            for _ in range(200):
                if proc.poll() is not None:
                    raise RuntimeError(f"{binary} exited during startup")
                try:
                    with socket.create_connection(("127.0.0.1", port), timeout=.1):
                        break
                except OSError:
                    time.sleep(.01)
            else:
                raise TimeoutError("server startup")
            yield port, proc.pid
        finally:
            proc.kill()
            proc.wait()
            proc.stdout.close()


def run(args):
    programs = {"main": args.baseline, "candidate": args.candidate, "redis": args.redis_server}
    cpus = sorted(os.sched_getaffinity(0))
    if len(cpus) < 8:
        raise ValueError("benchmark requires eight logical CPUs for separate process affinities")
    args.output.mkdir(exist_ok=True, parents=True)
    modes = ("memory", "write-group", "sync-group")
    workloads = ("GET", "SET", "80% GET / 20% SET")
    metadata = {"baseline_commit": args.baseline_commit, "candidate_commit": args.candidate_commit,
                "sha256": {k:digest(v) for k,v in programs.items()}, "server_cpus": cpus[:4],
                "client_cpus": cpus[4:8], "warmup_ms": 500, "sample_ms": args.sample_ms,
                "blocks": args.blocks, "clients": 4, "pipeline": 16, "value_bytes": 64,
                "keys_per_client": 1024, "latency_unit": "pipeline round trip in microseconds",
                "reference_modes": {"memory":"no AOF or automatic RDB", "write-group":"AOF appendfsync no",
                                    "sync-group":"AOF appendfsync always"}}
    (args.output / "metadata.json").write_text(json.dumps(metadata, indent=2)+"\n")
    rng = random.Random(8120158)
    rows = []
    with tempfile.TemporaryDirectory() as build, (args.output / "runs.jsonl").open("w") as output:
        load = Path(build) / "redis-load"
        source = Path(__file__).resolve().parents[2] / "research/redis-capabilities/dispatch-20261208/load.c"
        subprocess.run(["cc", "-include", "string.h", "-include", "unistd.h", "-O3", "-pthread",
                        str(source), "-o", load], check=True)
        for block in range(args.blocks):
            cells = [(mode, kind) for mode in modes for kind in range(len(workloads))]
            rng.shuffle(cells)
            for mode, kind in cells:
                for role in rng.sample(list(programs), len(programs)):
                    with server(programs[role], role == "redis", mode, cpus[:4]) as (port, pid):
                        data = json.loads(subprocess.check_output(
                            [load, str(port), str(kind), str(args.sample_ms), str(pid)], timeout=60,
                            preexec_fn=lambda: os.sched_setaffinity(0, cpus[4:8])))
                    row = {"mode":mode, "workload":workloads[kind], "role":role, "block":block, **data}
                    rows.append(row)
                    print(json.dumps(row), file=output, flush=True)
    summary = []
    for mode in modes:
        for workload in workloads:
            group = [r for r in rows if r["mode"] == mode and r["workload"] == workload]
            m = {role:{field:statistics.median(r[field] for r in group if r["role"] == role)
                       for field in ("cmd_s", "p99_us")} for role in programs}
            paired = {field:[next(r[field] for r in group if r["role"]=="candidate" and r["block"]==i) /
                             next(r[field] for r in group if r["role"]=="main" and r["block"]==i)
                             for i in range(args.blocks)] for field in ("cmd_s", "p99_us")}
            summary.append({"mode":mode, "workload":workload, "medians":m, "candidate_over_main":paired})
    (args.output/"summary.json").write_text(json.dumps(summary, indent=2)+"\n")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("baseline", "candidate", "redis-server", "output"):
        parser.add_argument("--"+name, required=True, type=lambda x: Path(x).resolve())
    for name in ("baseline-commit", "candidate-commit"):
        parser.add_argument("--"+name, required=True)
    parser.add_argument("--sample-ms", type=int, default=1500)
    parser.add_argument("--blocks", type=int, default=5)
    run(parser.parse_args())
