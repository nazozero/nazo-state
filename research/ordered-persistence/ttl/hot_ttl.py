"""Four closed-loop TCP clients renew or clear deadlines on 64 fixed keys."""
import argparse
from concurrent.futures import ThreadPoolExecutor
import csv
import math
from pathlib import Path
import socket
import subprocess
import sys
import tempfile
import threading
import time

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from bench import cpu, pss, reply, wire


def measure(exe, mode, work, root, server_cpus, batches):
    with tempfile.TemporaryDirectory(dir=root) as directory:
        server = subprocess.Popen(
            ["taskset", "-c", server_cpus, exe, "127.0.0.1:0", "4", directory, mode + "-group"],
            stdout=subprocess.PIPE,
        )
        peers = []
        try:
            host, port = server.stdout.readline().decode().strip().split(":")
            value = b"k" * 16384
            for client in range(4):
                sock = socket.create_connection((host, int(port)), 3)
                sock.settimeout(15)
                sock.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
                stream = sock.makefile("rb")
                keys = [f"c{client:02}k{i:02}" for i in range(16)]
                sock.sendall(b"".join(wire("SET", key, value) for key in keys))
                assert [reply(stream) for key in keys] == [b"OK"] * len(keys)
                packets = []
                for batch in range(batches):
                    if work == "cycle" and batch % 2:
                        packets.append(b"".join(wire("PERSIST", key) for key in keys))
                    else:
                        packets.append(b"".join(wire("PEXPIREAT", key, 2000000000000 + batch) for key in keys))
                peers.append((sock, stream, keys, packets))

            start = threading.Barrier(5)
            def client_run(peer):
                sock, stream, keys, packets = peer
                intervals = []
                start.wait()
                for packet in packets:
                    t = time.perf_counter_ns()
                    sock.sendall(packet)
                    assert [reply(stream) for key in keys] == [b"1"] * len(keys)
                    intervals.append((time.perf_counter_ns() - t) / 1000)
                return intervals

            wal = Path(directory, "state.wal")
            initial_bytes = wal.stat().st_size
            with ThreadPoolExecutor(4) as pool:
                futures = [pool.submit(client_run, peer) for peer in peers]
                initial_cpu = cpu(server.pid)
                t = time.perf_counter()
                start.wait()
                latencies = sorted(lat for f in futures for lat in f.result())
                elapsed = time.perf_counter() - t
                used = cpu(server.pid) - initial_cpu

            for sock, stream, keys, _ in peers:
                for key in keys:
                    sock.sendall(wire("GET", key) + wire("PTTL", key))
                    assert reply(stream) == value
                    ttl = int(reply(stream))
                    assert ttl == -1 if work == "cycle" and batches % 2 == 0 else ttl > 0
            hwm = next(line.split()[1] for line in Path("/proc", str(server.pid), "status").read_text().splitlines()
                       if line.startswith("VmHWM:"))
            n = batches * 64
            return (n, n / elapsed, latencies[math.ceil(.99 * len(latencies)) - 1],
                    used / 1000 / n, pss(server.pid), int(hwm), wal.stat().st_size - initial_bytes)
        finally:
            for sock, stream, *unused in peers:
                stream.close()
                sock.close()
            server.kill()
            server.wait()


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("base")
    parser.add_argument("candidate")
    parser.add_argument("root")
    parser.add_argument("--server-cpus", default="2-5")
    parser.add_argument("--rounds", type=int, default=6)
    parser.add_argument("--batches", type=int, default=64)
    args = parser.parse_args()
    arms = [("base", args.base), ("meta", args.candidate)]
    output = csv.writer(sys.stdout)
    output.writerow("arm round mode work n qps p99_us cpu_us_op pss_kib peak_kib wal_bytes".split())
    for r in range(args.rounds):
        for mode in ("write", "sync"):
            for work in ("renew", "cycle"):
                sizes = []
                for arm, exe in (reversed(arms) if r % 2 else arms):
                    result = measure(exe, mode, work, args.root, args.server_cpus, args.batches)
                    sizes.append(result[-1])
                    output.writerow([arm, r + 1, mode, work, *result])
                    sys.stdout.flush()
                assert sizes[0] == sizes[1]
