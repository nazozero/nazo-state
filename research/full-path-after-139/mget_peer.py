"""Usage: taskset -c CLIENT python3 mget_peer.py BASE FINAL VALKEY SERVER_CPU > rounds.csv"""
import csv
import os
import socket
import subprocess
import sys
import tempfile
import time

PIPELINE = 32
WINDOW = 8192

def frame(parts):
    return b"*%d\r\n" % len(parts) + b"".join(
        b"$%d\r\n" % len(p) + p + b"\r\n" for p in parts
    )

def workload(sock, width, pid):
    sock.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
    with sock.makefile("rb", buffering=65536) as stream:
        keys = [f"k-{i:03}".encode() for i in range(256)]
        values = [bytes([i]) * 16 for i in range(256)]
        sock.sendall(b"".join(frame([b"SET", k, v]) for k, v in zip(keys, values)))
        assert stream.read(5 * len(keys)) == b"+OK\r\n" * len(keys)
        batches = []
        for b in range(16):
            queries, expected = [], []
            for i in range(PIPELINE):
                ids = [(b * 17 + i * 7 + j * 39) & 255 for j in range(width)]
                queries.append(frame([b"MGET", *(keys[k] for k in ids)]))
                expected.append(frame([values[k] for k in ids]))
            batches.append((b"".join(queries), b"".join(expected)))
        def exchange(i):
            query, expected = batches[i % len(batches)]
            sock.sendall(query)
            assert stream.read(len(expected)) == expected
        for i in range(256):
            exchange(i)
        clock = (~pid << 3) | 2  # Linux process CPU clock
        cpu = time.clock_gettime_ns(clock)
        start = time.monotonic_ns()
        samples = []
        for i in range(WINDOW):
            t = time.monotonic_ns()
            exchange(i)
            samples.append(time.monotonic_ns() - t)
        wall = time.monotonic_ns() - start
        cpu = time.clock_gettime_ns(clock) - cpu
        samples.sort()
        ops = PIPELINE * WINDOW
        return ops * 1e9 / wall, cpu / ops, samples[(99 * WINDOW + 99) // 100 - 1] / 1000

def run(arm, binary, cpu, width):
    with tempfile.TemporaryDirectory() as tmp, socket.socket() as port_probe:
        port_probe.bind(("127.0.0.1", 0))
        port = port_probe.getsockname()[1]
        port_probe.close()
        if arm == "V":
            args = [binary, "--bind", "127.0.0.1", "--port", str(port), "--save", "",
                    "--appendonly", "no", "--dir", tmp, "--daemonize", "no"]
        else:
            args = [binary, f"127.0.0.1:{port}", "8"]
        process = subprocess.Popen(["taskset", "-c", cpu, *args], cwd=tmp,
                                   stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        try:
            deadline = time.monotonic() + 10
            while True:
                try:
                    sock = socket.create_connection(("127.0.0.1", port), timeout=5)
                    break
                except ConnectionRefusedError:
                    if process.poll() is not None or time.monotonic() >= deadline:
                        raise
                    time.sleep(.015)
            with sock:
                return workload(sock, width, process.pid)
        finally:
            process.kill()
            process.wait()

if __name__ == "__main__":
    arms = dict(zip("ABV", map(os.path.abspath, sys.argv[1:4])))
    output = csv.writer(sys.stdout)
    output.writerow(["round", "keys", "arm", "commands_s", "server_cpu_ns_command", "batch_p99_us"])
    orders = ["ABV", "BVA", "VAB", "VBA", "BAV", "AVB"]
    for i, order in enumerate(orders):
        for width in ([2, 8] if i % 2 == 0 else [8, 2]):
            for arm in order:
                output.writerow([i, width, arm, *run(arm, arms[arm], sys.argv[4], width)])
                sys.stdout.flush()
