"""Run the checked RESP drivers serially on disjoint CPU sets."""
import argparse
from contextlib import contextmanager
import hashlib
import json
import os
from pathlib import Path
import socket
import subprocess
import tempfile
import time


@contextmanager
def server(name, binary, cpus):
    with tempfile.TemporaryDirectory() as temp:
        with socket.socket() as free_port:
            free_port.bind(("127.0.0.1", 0))
            port = free_port.getsockname()[1]
        if name in {"main", "candidate", "receive"}:
            args = [f"127.0.0.1:{port}", "64"]
        else:
            args = ["--bind", "127.0.0.1", "--port", str(port), "--dir", temp]
            if name in {"redis", "valkey"}:
                args += ["--io-threads", str(len(cpus)), "--save", "", "--appendonly", "no"]
            elif name == "kevy":
                args += ["--threads", str(len(cpus)), "--no-aof"]
            elif name == "kivi":
                args += ["--threads", str(len(cpus))]
            else:
                raise ValueError(name)
        with tempfile.TemporaryFile() as log:
            p = subprocess.Popen(pin(cpus) + [binary, *args], cwd=temp,
                                 stdout=log, stderr=subprocess.STDOUT)
            try:
                for _ in range(500):
                    try:
                        with socket.create_connection(("127.0.0.1", port), timeout=.2) as peer:
                            peer.sendall(b"*1\r\n$4\r\nPING\r\n")
                            if peer.makefile("rb").readline() == b"+PONG\r\n":
                                break
                    except OSError:
                        pass
                    if p.poll() is not None:
                        log.seek(0)
                        raise RuntimeError(log.read()[-512:].decode(errors="replace"))
                    time.sleep(.01)
                else:
                    raise TimeoutError("server did not answer PING")
                yield port, p.pid
            finally:
                p.kill()
                p.wait()


def pin(cpus):
    return ["taskset", "-c", ",".join(map(str, cpus))]


def case(profile, command, seed, port, pid, directory):
    if profile == "hot":
        return [directory / "hot", port, pid, command, seed]
    width, callers, count, space = {
        "large": (524288, 4, 128, 128),
        "tail": (64, 16, 131072, 131072),
    }[profile]
    return [directory / "meter", port, pid, command, width, callers, 1, count, space, seed]


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--drivers", required=True, type=Path)
    p.add_argument("--rounds", type=int, default=4)
    p.add_argument("--output", required=True, type=Path)
    p.add_argument("engine", nargs="+", help="main=PATH candidate=PATH redis=PATH ...")
    args = p.parse_args()
    binaries = {name: Path(path).resolve() for name, path in (s.split("=", 1) for s in args.engine)}
    cpus = sorted(os.sched_getaffinity(0))
    size = min(len(cpus) // 2, 4)
    if not size:
        raise ValueError("two non-overlapping CPU sets are required")
    server_cpus, client_cpus = cpus[:size], cpus[size:2 * size]
    meta = {"platform": list(os.uname()), "cpus": [server_cpus, client_cpus],
            "sha256": {k: hashlib.sha256(v.read_bytes()).hexdigest() for k, v in binaries.items()}}
    args.output.with_suffix(".identity.json").write_text(json.dumps(meta, indent=2))
    profiles = {"large": ["DEL", "SET_NX", "SET_NX_FAIL", "SET", "MSET", "SETEX"],
                "hot": ["INCR", "GETDEL", "SET_NX"],
                "tail": ["GET", "SETEX"]}
    failed = 0
    with args.output.open("x", buffering=1) as out:
        for r in range(args.rounds):
            arms = list(binaries)
            offset = (r // 2) % len(arms)
            arms = arms[offset:] + arms[:offset]
            if r % 2:
                arms.reverse()
            seed = 751292 + r
            for profile, commands in profiles.items():
                for name in arms:
                    with server(name, binaries[name], server_cpus) as (port, pid):
                        for command in commands:
                            row = dict(round=r + 1, seed=seed, engine=name,
                                       profile=profile, command=command)
                            fixture = case(profile, command, seed, port, pid, args.drivers.resolve())
                            run = subprocess.run(pin(client_cpus) + list(map(str, fixture)),
                                                 capture_output=True, text=True, timeout=120)
                            if run.returncode:
                                row["error"] = (run.stderr + run.stdout)[-512:]
                                failed += 1
                            else:
                                tag, *values = run.stdout.split()
                                assert tag == "OK" and len(values) == 13
                                keys = ("ops", "wall_ns", "client_cpu_ns", "server_cpu_ns",
                                        "server_pss_kib", "server_rss_kib", "client_pss_kib",
                                        "client_rss_kib", "samples", "p50_ns", "p95_ns",
                                        "sample_p99_ns", "sample_p999_ns")
                                row.update(zip(keys, map(int, values)))
                            print(json.dumps(row), file=out)
    if failed:
        raise SystemExit(f"{failed} cells failed verification")


if __name__ == "__main__":
    main()
