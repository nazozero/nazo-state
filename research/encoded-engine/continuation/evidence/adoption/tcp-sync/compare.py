"""Single outstanding TCP SET with a stable-acknowledgement configuration and crash/reopen audit."""
import argparse
from contextlib import contextmanager
import csv
import hashlib
import itertools
import json
import math
import os
from pathlib import Path
import random
import socket
import subprocess
import sys
import tempfile
import time


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def pin(cpus):
    return ["taskset", "-c", str(cpus)]


@contextmanager
def server(engine, binary, directory, cpus):
    with socket.socket() as reserved:
        reserved.bind(("127.0.0.1", 0))
        port = reserved.getsockname()[1]
    if engine == "Nazo":
        args = [f"127.0.0.1:{port}", "8", str(directory / "db"), "sync"]
    else:
        args = ["--bind", "127.0.0.1", "--port", str(port), "--save", "", "--appendonly", "yes",
                "--appendfsync", "always", "--no-appendfsync-on-rewrite", "no",
                "--auto-aof-rewrite-percentage", "0", "--io-threads", "1", "--dir", str(directory)]
    with (directory / "log").open("ab") as log:
        proc = subprocess.Popen(pin(cpus) + [binary, *args], stdout=log, stderr=log)
        try:
            until = time.monotonic() + 15
            while True:
                try:
                    sock = socket.create_connection(("127.0.0.1", port), timeout=2)
                    break
                except OSError:
                    if proc.poll() is not None or time.monotonic() > until:
                        raise RuntimeError((directory / "log").read_text()[-1000:])
                    time.sleep(.005)
            with sock, sock.makefile("rb") as reader:
                sock.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
                # Some peers accept connections while replay is still in progress.
                from churn import frame
                while True:
                    sock.sendall(frame([b"GET", b"unused-readiness-key"]))
                    response = reader.readline()
                    if response == b"$-1\r\n":
                        break
                    if not response.startswith(b"-LOADING ") or time.monotonic() > until:
                        raise RuntimeError(("recovery readiness", response))
                    time.sleep(.005)
                yield proc, sock, reader
        finally:
            proc.kill()
            proc.wait(timeout=10)


def process_cpu(pid):
    fields = Path(f"/proc/{pid}/stat").read_text().split()
    return (int(fields[13]) + int(fields[14])) / os.sysconf("SC_CLK_TCK")


def observed(engine, binary, d, keys, updates, frame, reply, server_cpu):
    with server(engine, binary, d, server_cpu) as (proc, sock, reader):
        latencies = []
        cpu = process_cpu(proc.pid)
        start = time.monotonic_ns()
        for request in updates:
            t = time.monotonic_ns()
            sock.sendall(request)
            if reply(reader) != b"OK":
                raise RuntimeError("unacknowledged SET")
            latencies.append(time.monotonic_ns() - t)
        elapsed = (time.monotonic_ns() - start) / 1e9
        cpu = process_cpu(proc.pid) - cpu
        pss = int(next(line for line in Path(f"/proc/{proc.pid}/smaps_rollup").read_text().splitlines()
                       if line.startswith("Pss:")).split()[1])
    disk = sum(x.stat().st_size for x in d.rglob("*") if x.is_file() and x.name != "log")
    with server(engine, binary, d, server_cpu) as (_, sock, reader):
        for key, expected in keys.items():
            sock.sendall(frame([b"GET", key]))
            if reply(reader) != expected:
                raise AssertionError("recovery disagrees with last acknowledged value")
    latencies.sort()
    n = len(updates)
    return [n, n/elapsed, cpu*1e6/n, latencies[math.ceil(.99*n)-1]/1e3, pss, disk, len(keys)]


def main():
    p = argparse.ArgumentParser(description=__doc__)
    for name in ("repo", "device", "output", "nazo", "valkey", "redis"):
        p.add_argument(name, type=Path)
    p.add_argument("--server-cpu", type=int, required=True)
    p.add_argument("--client-cpu", type=int, required=True)
    p.add_argument("--rounds", type=int, default=6)
    args = p.parse_args()
    sys.path.insert(0, str(args.repo / "research/encoded-engine/tcp"))
    from churn import frame, reply
    os.sched_setaffinity(0, {args.client_cpu})
    bins = {"Nazo":args.nazo, "Valkey":args.valkey, "Redis":args.redis}
    args.output.mkdir(exist_ok=True, parents=True)
    meta = {"binary_sha256":{k:digest(v) for k, v in bins.items()}, "uname":os.uname().release,
            "server_cpu":args.server_cpu, "client_cpu":args.client_cpu, "clock_ticks":os.sysconf("SC_CLK_TCK"),
            "fs":subprocess.check_output(["stat","-f","-c","%T",args.device],text=True).strip()}
    (args.output / "identity.json").write_text(json.dumps(meta,indent=2)+"\n")
    with (args.output / "results.csv").open("w") as out:
        rows = csv.writer(out,lineterminator="\n")
        rows.writerow(["round","width","position","engine","set_acks","commands_per_second",
                       "server_cpu_us","p99_us","pss_kib","logical_disk_bytes","keys_verified_after_sigkill"])
        for rnd, order in zip(range(args.rounds), itertools.cycle(itertools.permutations(bins))):
            for width in ([64,16384] if rnd%2==0 else [16384,64]):
                rng = random.Random(133+991*rnd+width)
                keys = {}
                updates = []
                for i in range(1536):
                    key = ((i % 128) * 3266489917).to_bytes(8, "little")
                    keys[key] = rng.randbytes(width)
                    updates.append(frame([b"SET",key,keys[key]]))
                for position, engine in enumerate(order):
                    with tempfile.TemporaryDirectory(dir=args.device) as temp:
                        result = observed(engine, bins[engine], Path(temp), keys, updates, frame, reply, args.server_cpu)
                    rows.writerow([rnd+1,width,position+1,engine,*result])
                    out.flush()


if __name__ == "__main__":
    main()
