"""Measure persistent TCP connections through a bulk burst, quiet interval and reuse."""
import argparse
import csv
import math
from pathlib import Path
import socket
import subprocess
import sys
import time

sys.path.insert(0, str(Path("research/path-decoupling/getex").resolve()))
from bench import request


class Pool:
    def __init__(self, binary, clients, cpu):
        self.process = subprocess.Popen(["taskset", "-c", str(cpu), binary, "127.0.0.1:0",
                                         str(clients + 1)], stdout=subprocess.PIPE)
        port = int(self.process.stdout.readline().rsplit(b":", 1)[1])
        self.peers = []
        for _ in range(clients + 1):
            sock = socket.create_connection(("127.0.0.1", port), timeout=5)
            sock.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
            self.peers.append((sock, sock.makefile("rb")))

    def roundtrip(self, index, packet, expected):
        sock, reader = self.peers[index]
        sock.sendall(packet)
        assert reader.read(len(expected)) == expected

    def cpu(self):
        return time.clock_gettime_ns((~self.process.pid << 3) | 2)

    def pss(self):
        return int(next(line.split()[1] for line in
                        Path(f"/proc/{self.process.pid}/smaps_rollup").read_text().splitlines()
                        if line.startswith("Pss:")))

    def close(self):
        self.process.kill()
        self.process.wait()
        self.process.stdout.close()
        for sock, reader in self.peers:
            reader.close()
            sock.close()


def burst(pool, n, width):
    data = b"v" * width
    packet = request(b"SET", b"k", data)
    take = request(b"GETDEL", b"k") + request(b"PING")
    answer = b"$%d\r\n" % width + data + b"\r\n+PONG\r\n"
    delays = []
    for i in range(n):
        t = time.monotonic_ns()
        pool.roundtrip(i, packet, b"+OK\r\n")
        pool.roundtrip(i, take, answer)
        delays.append(time.monotonic_ns()-t)
    return sum(delays) / len(delays) / 1e6


if __name__ == "__main__":
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("baseline")
    ap.add_argument("candidate")
    ap.add_argument("--clients", type=int, default=32)
    ap.add_argument("--cpu", type=int, default=6)
    ap.add_argument("--rounds", type=int, default=4)
    args = ap.parse_args()
    w = csv.writer(sys.stdout)
    w.writerow(["round", "arm", "clients", "value_bytes", "burst_pss_kib", "quiet_pss_kib",
                "resume_mean_ms", "active_ping_p99_us", "resume_cpu_us_per_peer", "cycle_cpu_ms"])
    for r in range(args.rounds):
        pools = {}
        try:
            order = "AB" if r % 2 == 0 else "BA"
            initial = {}
            cpu_start = {}
            width = 524288
            for arm in order:
                pools[arm] = Pool(args.baseline if arm == "A" else args.candidate, args.clients, args.cpu)
                cpu_start[arm] = pools[arm].cpu()
                burst(pools[arm], args.clients, width)
                initial[arm] = pools[arm].pss()
            delays = {arm: [] for arm in order}
            end = time.monotonic() + 10.5 + .05 * (args.clients + 1)
            while time.monotonic() < end:
                for arm in order:
                    start = time.monotonic_ns()
                    pools[arm].roundtrip(-1, request(b"PING"), b"+PONG\r\n")
                    delays[arm].append(time.monotonic_ns() - start)
                time.sleep(.01)
            for arm in order:
                quiet = pools[arm].pss()
                before = pools[arm].cpu()
                cost = burst(pools[arm], args.clients, width)
                after = pools[arm].cpu()
                samples = sorted(delays[arm])
                w.writerow([r, arm, args.clients, width, initial[arm], quiet, round(cost, 3),
                            round(samples[math.ceil(.99*len(samples))-1]/1000, 1),
                            round((after-before)/1000/args.clients, 1),
                            round((after-cpu_start[arm])/1e6, 2)])
                sys.stdout.flush()
        finally:
            for pool in pools.values():
                pool.close()
