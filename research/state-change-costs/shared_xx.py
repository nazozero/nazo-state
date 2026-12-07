"""Measure concurrent SET XX on a shared key, including TCP, WAL acknowledgement, and cross-reopen."""
import argparse
import concurrent.futures
from contextlib import nullcontext
import gzip
import itertools
import json
import os
from pathlib import Path
import socket
import sys
import tempfile
import threading
import time

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "crates/nazo-state-server/tests/linux"))
from write_contract import frame, reply, server

parser = argparse.ArgumentParser(description=__doc__)
for name in ("baseline", "candidate", "disk", "output"):
    parser.add_argument(name, type=Path)
parser.add_argument("--long-sync", action="store_true", help="record 8,192 acknowledgements per Sync window and every worker's response times")
a = parser.parse_args()
arms = {"A": a.baseline.resolve(), "AA": a.baseline.resolve(), "B": a.candidate.resolve()}
cpus = sorted(os.sched_getaffinity(0))
server_cores, client_cores = set(cpus[:max(1, len(cpus)//2)]), set(cpus[max(1, len(cpus)//2):] or cpus)
os.sched_setaffinity(0, client_cores)
a.disk.mkdir(parents=True, exist_ok=True)

def measure(arm, mode, width, callers, rnd, trace):
    count = 8_192 // callers if a.long_sync else (128 if width == 524288 else 512)
    key = b"shared"
    def payload(worker, turn):
        return bytes([worker, turn % 251]) * (width // 2)
    final = [payload(i, count - 1) for i in range(callers)]
    with tempfile.TemporaryDirectory(dir=a.disk) as directory:
        args = [str(Path(directory)/"db"), mode]
        with server(arms[arm], args) as (proc, addr):
            for task in Path(f"/proc/{proc.pid}/task").iterdir():
                os.sched_setaffinity(int(task.name), server_cores)
            with socket.create_connection(addr, timeout=30) as sock, sock.makefile("rb") as stream:
                sock.sendall(frame(b"SET", key, b"seed", b"PX", b"600000"))
                assert reply(stream) == b"+OK\r\n"
            ready = threading.Barrier(callers + 1)
            go = threading.Event()
            def writer(i):
                with socket.create_connection(addr, timeout=30) as sock, sock.makefile("rb") as stream:
                    sock.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
                    # Reuse alternating request buffers. The final request identifies the last writer.
                    requests = [frame(b"SET", key, payload(i, v), b"XX") for v in (0, 1, count-1)]
                    ready.wait(timeout=30)
                    go.wait(timeout=30)
                    lat = []
                    for j in range(count):
                        start = time.monotonic_ns()
                        sock.sendall(requests[2 if j == count-1 else j % 2])
                        assert reply(stream) == b"+OK\r\n"
                        lat.append(time.monotonic_ns()-start)
                    return lat
            def cpu():
                return sum(int(p.read_text().split()[0]) for p in Path(f"/proc/{proc.pid}/task").glob("*/schedstat"))
            with concurrent.futures.ThreadPoolExecutor(max_workers=callers) as pool:
                tasks = [pool.submit(writer, i) for i in range(callers)]
                ready.wait(timeout=30)
                c0, start = cpu(), time.monotonic_ns()
                go.set()
                lat = [v for task in tasks for v in task.result()]
                elapsed, used = time.monotonic_ns()-start, cpu()-c0
            with socket.create_connection(addr, timeout=30) as sock, sock.makefile("rb") as stream:
                sock.sendall(frame(b"GET", key) + frame(b"PTTL", key))
                actual = reply(stream)
                assert actual in final and reply(stream) == b":-1\r\n"
            pss = int(next(l for l in Path(f"/proc/{proc.pid}/smaps_rollup").read_text().splitlines() if l.startswith("Pss:")).split()[1])
        with server(arms["A" if arm == "B" else "B"], args) as (_,addr), socket.create_connection(addr,timeout=30) as sock, sock.makefile("rb") as stream:
            sock.sendall(frame(b"GET", key) + frame(b"PTTL", key))
            assert reply(stream) == actual and reply(stream) == b":-1\r\n"
    n = callers * count
    if trace is not None:
        for i, ns in enumerate(lat):
            trace.write(f"{rnd},{arm},{width},{i // count},{i % count},{ns}\n")
    ordered = sorted(lat)
    return dict(ops=n, elapsed=elapsed, server_cpu=used, p99_ns=ordered[(n*99+99)//100-1],
                p999_ns=ordered[(n*999+999)//1000-1],
                pss_kib=pss, server_cpus=sorted(server_cores), client_cpus=sorted(client_cores))

cases = (("sync",4096,4),("write",524288,4),("sync",524288,4),("sync",65536,1))
if a.long_sync:
    cases = (("sync",4096,4),("sync",65536,1))
trace_context = gzip.open(a.output.with_suffix(".calls.csv.gz"), "xt") if a.long_sync else nullcontext()
with a.output.open("x") as output, trace_context as trace:
    if trace is not None:
        trace.write("round,arm,width,worker,sequence,latency_ns\n")
    for rnd, order in enumerate(itertools.permutations(arms)):
        for mode,width,callers in cases:
            for arm in order:
                print(json.dumps(dict(round=rnd,arm=arm,mode=mode,width=width,callers=callers,
                                      **measure(arm,mode,width,callers,rnd,trace))), file=output, flush=True)
