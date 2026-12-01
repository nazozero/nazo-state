#!/usr/bin/env python3
"""Fixed closed-loop RESP panels. Timed runs never load the allocator probe."""
import argparse
import contextlib
import hashlib
import json
import math
import os
from pathlib import Path
import platform
import re
import socket
import struct
import sys
import tempfile
import time


COUNTERS = ("malloc", "calloc", "realloc", "aligned", "free_nonnull", "requested_bytes")
CASES = ("get1", "exists1", "two", "eight", "sixty_three", "same_x63", "eight_x63", "all_arities")
HEADER = re.compile(r"^[0-9a-f]+-[0-9a-f]+\s")


def memory(pid):
    root = Path(f"/proc/{pid}")
    executable = os.readlink(root / "exe")
    result = {}
    for line in (root / "smaps_rollup").read_text().splitlines():
        if line.split(":")[0] in ("Rss", "Pss", "Pss_File", "Pss_Anon"):
            result[line.split(":")[0] + "_KiB"] = int(line.split()[1])
    mapped = False
    for line in (root / "smaps").read_text().splitlines():
        if HEADER.match(line):
            fields = line.split(maxsplit=5)
            mapped = len(fields) == 6 and "x" in fields[1] and fields[5] == executable
        elif mapped and line.split(":")[0] in ("Rss", "Pss", "Size"):
            key = "elf_exec_" + line.split(":")[0] + "_KiB"
            result[key] = result.get(key, 0) + int(line.split()[1])
    return result


def templates(frame, case):
    result = []
    for i in range(62):
        width = {"get1": 1, "exists1": 1, "two": 2, "eight": 8, "sixty_three": 63,
                 "same_x63": 63, "eight_x63": 63, "all_arities": i + 2}[case]
        distinct = {"same_x63": 1, "eight_x63": 8}.get(case, width)
        indexes = [(i * 19 + (j % distinct) * 13) % 128 for j in range(width)]
        keys = [f"k{n:03d}".encode() for n in indexes]
        if case == "get1":
            expected = b"$1\r\nv\r\n" if indexes[0] % 2 == 0 else b"$-1\r\n"
            result.append((frame(b"GET", *keys), expected))
        else:
            expected = f":{sum(n % 2 == 0 for n in indexes)}\r\n".encode()
            result.append((frame(b"EXISTS", *keys), expected))
    return result


def groups(ops, depth):
    return [(b"".join(ops[(i * depth + j) % len(ops)][0] for j in range(depth)),
             b"".join(ops[(i * depth + j) % len(ops)][1] for j in range(depth)))
            for i in range(len(ops) // math.gcd(depth, len(ops)))]


def exchange(sock, inp, txn):
    request, reply = txn
    sock.sendall(request)
    got = inp.read(len(reply))
    if got != reply:
        raise RuntimeError(f"reply mismatch: {got[:100]!r}, expected {reply[:100]!r}")


def run_case(sock, inp, grouped, count, depth, pid, histogram):
    samples = []
    wall = time.perf_counter_ns
    client = time.process_time_ns
    clock_id = (~pid << 3) | 2  # Linux per-process CPU clock (all threads).
    start_cpu = time.clock_gettime_ns(clock_id)
    start_client = client()
    start = wall()
    batches = count // depth
    for i in range(batches):
        if histogram:
            sent = wall()
        exchange(sock, inp, grouped[i % len(grouped)])
        if histogram:
            samples.append(wall() - sent)
    elapsed = wall() - start
    client_ns = client() - start_client
    server_ns = time.clock_gettime_ns(clock_id) - start_cpu
    result = {"ops": batches * depth, "depth": depth, "elapsed_ns": elapsed,
              "client_cpu_ns": client_ns, "server_cpu_ns": server_ns}
    if samples:
        samples.sort()
        for p in (50, 95, 99, 99.9):
            result[f"rtt_p{p}_ns"] = samples[math.ceil(len(samples) * p / 100) - 1]
        result["rtt_max_ns"] = samples[-1]
    return result


def load_counters(file):
    return struct.unpack("=6Q", Path(file).read_bytes()[:48])


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--base", required=True)
    parser.add_argument("--candidate", required=True)
    parser.add_argument("--harness", required=True, help="directory containing server_harness.py")
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--alloc", help="allocator interposer; separate diagnostic panel")
    parser.add_argument("--rounds", type=int, default=4)
    parser.add_argument("--ops", type=int, default=32768)
    parser.add_argument("--rtt", type=int, default=12288)
    parser.add_argument("--server-core", type=int, default=3)
    parser.add_argument("--client-core", type=int, default=5)
    a = parser.parse_args()
    if a.server_core == a.client_core or a.ops < 32 or a.rtt < 1:
        parser.error("distinct CPUs, at least 32 pipeline requests and positive serial count required")
    sys.path.insert(0, str(Path(a.harness).resolve()))
    from server_harness import frame, server
    arms = {"baseline": str(Path(a.base).resolve()), "dynamic": str(Path(a.candidate).resolve())}
    cpus = sorted(os.sched_getaffinity(0))
    os.sched_setaffinity(0, {a.client_core})
    ops = {c: templates(frame, c) for c in CASES}
    group = {(c, d): groups(ops[c], d) for c in CASES for d in (1, 32)}
    hashes = {k: hashlib.sha256(Path(v).read_bytes()).hexdigest() for k, v in arms.items()}
    with a.out.open("x") as out:
        def emit(data):
            print(json.dumps(data, separators=(",", ":")), file=out, flush=True)
        emit({"record": "environment", "uname": platform.uname()._asdict(), "allowed_cpus": cpus,
              "cpu_model": next((ln.split(":",1)[1].strip() for ln in
                  Path("/proc/cpuinfo").read_text().splitlines() if ln.startswith("model name")), None),
              "clock_resolution_s": time.clock_getres((~os.getpid() << 3) | 2),
              "python": sys.version, "args": vars(a) | {"out": str(a.out)}, "binary_sha256": hashes,
              "clock": "Linux process CPU clock", "counter_fields": COUNTERS,
              "modes": ["memory", "sync"], "cases": CASES, "start_utc": time.strftime("%FT%TZ", time.gmtime())})
        for rnd in range(a.rounds):
            for mode_index, mode in enumerate(("memory", "sync")):
                order = ("baseline", "dynamic")
                if (rnd + mode_index) % 2:
                    order = order[::-1]
                for ordinal, arm in enumerate(order):
                    label = {"round": rnd + 1, "mode": mode, "arm": arm, "ordinal": ordinal}
                    with contextlib.ExitStack() as stack:
                        state = stack.enter_context(tempfile.NamedTemporaryFile())
                        env = None
                        if a.alloc:
                            state.truncate(4096)
                            state.flush()
                            env = os.environ | {"LD_PRELOAD": str(Path(a.alloc).resolve()), "F42_ALLOC_FILE": state.name}
                        addr, srv = stack.enter_context(server("nazo", arms[arm], a.server_core, sync=mode=="sync", env=env))
                        sock = stack.enter_context(socket.create_connection(addr, 8))
                        sock.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
                        inp = stack.enter_context(sock.makefile("rb"))
                        for n in range(0, 128, 2):
                            exchange(sock, inp, (frame(b"SET", f"k{n:03d}".encode(), b"v"), b"+OK\r\n"))
                        for cmd in ops["get1"]:
                            exchange(sock, inp, cmd)
                        emit(label | {"record":"get_only_memory", "server":memory(srv.pid)})
                        shift = rnd % (len(CASES) - 1)
                        ordered = CASES[shift:-1] + CASES[:shift] + CASES[-1:]
                        for case in ordered:
                            for cmd in group[case, 32]:
                                exchange(sock, inp, cmd)
                            if a.alloc:
                                before = load_counters(state.name)
                                info = run_case(sock, inp, group[case,32], 3968, 32, srv.pid, False)
                                after = load_counters(state.name)
                                emit(label | {"record":"allocator", "case":case, "ops":info["ops"],
                                              **{k:y-x for k,x,y in zip(COUNTERS,before,after)}})
                            else:
                                for depth,num in ((1,a.rtt), (32,a.ops)):
                                    measured = run_case(sock,inp,group[case,depth],num,depth,srv.pid,depth==1)
                                    emit(label | {"record":"timed", "case":case, **measured, "server":memory(srv.pid)})
                        emit(label | {"record":"final_memory", "server":memory(srv.pid)})


if __name__ == "__main__":
    main()
