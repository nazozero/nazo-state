import os
from pathlib import Path
import csv, fcntl, subprocess, sys, tempfile, socket, time

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from bench import wire, reply, pss

r = Path(os.environ["OUT"])
disk = os.environ["DB_ROOT"]


def run(exe, count):
    with tempfile.TemporaryDirectory(dir=disk) as d:
        with socket.socket() as l:
            l.bind(("127.0.0.1", 0))
            port = l.getsockname()[1]
        p = subprocess.Popen(
            [
                "taskset",
                "-c",
                os.environ["CPU"],
                str(exe),
                f"127.0.0.1:{port}",
                str(count + 4),
                d,
                "write-group",
            ],
            stdout=subprocess.DEVNULL,
            stderr=subprocess.PIPE,
        )
        conns = []
        files = []
        try:
            for _ in range(300):
                try:
                    s = socket.create_connection(("127.0.0.1", port), 1)
                    break
                except OSError:
                    assert p.poll() is None
                    time.sleep(0.01)
            conns = [s] + [
                socket.create_connection(("127.0.0.1", port), 5)
                for _ in range(count - 1)
            ]
            files = [s.makefile("rb") for s in conns]
            for s, f in zip(conns, files):
                s.sendall(wire("PING"))
                assert reply(f) == b"PONG"
            before = pss(p.pid)
            for c, (s, f) in enumerate(zip(conns, files)):
                v = lambda i: bytes([(c * 16 + i) % 251]) * 16384
                s.sendall(
                    b"".join(wire("MSET", "a", v(i), "b", v(i)) for i in range(16))
                )
                for i in range(16):
                    assert reply(f) == b"OK"
            time.sleep(0.08)
            idle = pss(p.pid)
            size = Path(d, "state.wal").stat().st_size
            return before, idle, idle - before, size
        finally:
            for f in files:
                f.close()
            for s in conns:
                s.close()
            p.kill()
            p.wait()


with (r / "rx-idle.csv").open("w") as f, (r / "bench.lock").open("a+") as lock:
    w = csv.writer(f)
    w.writerow(
        [
            "pair",
            "arm",
            "n",
            "baseline_pss_kib",
            "drained_pss_kib",
            "growth_kib",
            "wal_bytes",
        ]
    )
    for k in range(4):
        fcntl.flock(lock, fcntl.LOCK_EX)
        try:
            for arm in (["base", "trial"] if k % 2 == 0 else ["trial", "base"]):
                w.writerow([k, arm, 32, *run(os.environ["RX_" + arm.upper()], 32)])
                f.flush()
        finally:
            fcntl.flock(lock, fcntl.LOCK_UN)
