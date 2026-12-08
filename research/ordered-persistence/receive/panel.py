import os
from pathlib import Path
import csv, fcntl, subprocess, sys, tempfile, socket, time, concurrent.futures as cf, threading, statistics as st, math

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from bench import run, wire, reply, pss, cpu

r = Path(os.environ["OUT"])
disk = os.environ["DB_ROOT"]


def fairness(exe):
    with tempfile.TemporaryDirectory(dir=disk) as d:
        with socket.socket() as c:
            c.bind(("127.0.0.1", 0))
            port = c.getsockname()[1]
        p = subprocess.Popen(
            [
                "taskset",
                "-c",
                os.environ["CPU"],
                str(exe),
                f"127.0.0.1:{port}",
                "6",
                d,
                "sync-group",
            ],
            stdout=subprocess.DEVNULL,
            stderr=subprocess.PIPE,
        )
        try:
            for _ in range(300):
                try:
                    heavy = socket.create_connection(("127.0.0.1", port), 1)
                    break
                except OSError:
                    assert p.poll() is None
                    time.sleep(0.01)
            with heavy, socket.create_connection(
                ("127.0.0.1", port), 5
            ) as light, heavy.makefile("rb") as h, light.makefile("rb") as l:
                for s in (heavy, light):
                    s.settimeout(15)
                    s.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
                payloads = []
                for g in range(32):
                    group = []
                    for k in range(16):
                        v = bytes([(g * 16 + k) % 251]) * 16384
                        group.append(wire("MSET", "a", v, "b", v))
                    payloads.append(b"".join(group))
                start = time.perf_counter() + 0.04

                def at(target):
                    wait = target - time.perf_counter()
                    if wait > 0:
                        time.sleep(wait)

                def writer():
                    lat = []
                    at(start)
                    for packet in payloads:
                        now = time.perf_counter()
                        heavy.sendall(packet)
                        for _ in range(16):
                            assert reply(h) == b"OK"
                        lat.append((time.perf_counter() - now) * 1e6)
                    return lat

                request = wire("PING")

                def send_ping():
                    for n in range(256):
                        at(start + n * 0.0004)
                        light.sendall(request)

                def receive_ping():
                    lat = []
                    for n in range(256):
                        assert reply(l) == b"PONG"
                        lat.append((time.perf_counter() - start - n * 0.0004) * 1e6)
                    return lat

                cp = cpu(p.pid)
                mem = pss(p.pid)
                with cf.ThreadPoolExecutor(3) as pool:
                    a = pool.submit(writer)
                    b = pool.submit(send_ping)
                    c = pool.submit(receive_ping)
                    waits = a.result()
                    b.result()
                    q = c.result()
                peak = int(
                    next(
                        x.split()[1]
                        for x in Path("/proc", str(p.pid), "status")
                        .read_text()
                        .splitlines()
                        if x.startswith("VmHWM:")
                    )
                )
                return (
                    round(512 / (sum(waits) / 1e6), 1),
                    round(sorted(q)[253], 1),
                    round((cpu(p.pid) - cp) / 768 / 1000, 2),
                    mem,
                    pss(p.pid),
                    Path(d, "state.wal").stat().st_size - 8,
                    peak,
                )
        finally:
            p.kill()
            p.wait()


cells = [
    ("sync", "group", "SET_NX", 16, 24),
    ("sync", "group", "SET_XX", 16, 24),
    ("sync", "group", "MSET", 16, 24),
    ("sync", "group", "SET_NX", 1, 192),
    ("sync", "group", "INCR", 16, 96),
    ("write", "group", "SET_NX", 16, 48),
    ("sync", "published", "MSET", 16, 24),
    ("sync", "group", "fair_ping", 16, 32),
]
arm = sys.argv[1]
assert arm in ("trial", "limited", "exclusive", "recheck")
recheck = arm == "recheck"
if recheck:
    cells = [
        ("sync", "group", "SET_NX", 1, 768),
        ("sync", "group", "INCR", 16, 256),
        ("sync", "group", "fair_ping", 16, 32),
    ]
with (r / f"rx-{arm}.csv").open("w") as f:
    w = csv.writer(f)
    w.writerow(
        [
            "mode",
            "policy",
            "op",
            "depth",
            "batches",
            "pair",
            "arm",
            "ops_s",
            "p99_us",
            "cpu_us_op",
            "pss_start",
            "pss_end",
            "log_bytes",
            "vmhwm",
        ]
    )
    with (r / "bench.lock").open("a+") as lock:
        for n in range(6 if recheck else 4):
            for mode, policy, op, depth, batches in (
                cells if n % 2 == 0 else cells[::-1]
            ):
                fcntl.flock(lock, fcntl.LOCK_EX)
                try:
                    for which in (
                        ["base", "exclusive" if recheck else arm]
                        if n % 2 == 0
                        else ["exclusive" if recheck else arm, "base"]
                    ):
                        exe = str(os.environ["RX_" + which.upper()])
                        data = (
                            fairness(exe)
                            if op == "fair_ping"
                            else run(
                                exe, False, mode, op, depth, 1, batches, disk, policy
                            )
                        )
                        w.writerow([mode, policy, op, depth, batches, n, which, *data])
                        f.flush()
                finally:
                    fcntl.flock(lock, fcntl.LOCK_UN)
