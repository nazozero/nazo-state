"""Linux. taskset -c CLIENT python3 tcp_lifecycle.py BASE CANDIDATE VALKEY SERVER_CPU.
Use BASE_REPLICA in place of VALKEY and append --replica for the 256-batch repeat.
"""
import csv
import math
import socket
import sys
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "full-path-after-139"))
import mget_peer as peer

BATCH = 8
ROUNDS = 128


def workload(sock, shape, pid):
    key_width, value_width, verb = shape
    sock.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
    keys = [bytes([13, i]) + bytes([48 + i]) * (key_width - 2) for i in range(BATCH)]
    values = [bytes([160 + i]) * value_width for i in range(BATCH)]
    put = b"".join(peer.frame([b"SET", key, value]) for key, value in zip(keys, values))
    delete = b"".join(peer.frame([verb.encode(), key]) for key in keys)
    expected = b":1\r\n" * BATCH
    if verb == "GETDEL":
        expected = b"".join(b"$%d\r\n" % len(v) + v + b"\r\n" for v in values)
    # Linux process CPU clock, as used by the #139–140 consumer.
    clock_id = (~pid << 3) | 2
    with sock.makefile("rb", buffering=65536) as stream:
        def cycle():
            sock.sendall(put)
            assert stream.read(5 * BATCH) == b"+OK\r\n" * BATCH
            start = time.monotonic_ns()
            sock.sendall(delete)
            assert stream.read(len(expected)) == expected
            return time.monotonic_ns() - start

        for _ in range(8):
            cycle()
        before = time.clock_gettime_ns(clock_id)
        start = time.monotonic_ns()
        samples = [cycle() for _ in range(ROUNDS)]
        elapsed = time.monotonic_ns() - start
        cpu = time.clock_gettime_ns(clock_id) - before
        sock.sendall(b"".join(peer.frame([b"GET", key]) for key in keys))
        assert stream.read(5 * BATCH) == b"$-1\r\n" * BATCH
    count = BATCH * ROUNDS
    return count * 1e9 / elapsed, cpu / count, sorted(samples)[math.ceil(.99 * ROUNDS) - 1] / 1000


if __name__ == "__main__":
    replica = sys.argv[5:] == ["--replica"]
    peers = {name: str(Path(path).resolve()) for name, path in zip("ABX" if replica else "ABV", sys.argv[1:4])}
    peer.workload = workload
    writer = csv.writer(sys.stdout)
    writer.writerow(["round", "arm", "key_bytes", "value_bytes", "delete",
                     "cycles_s", "server_cpu_ns_cycle", "deletion_batch_p99_us"])
    shapes = [(131071, 1, "GETDEL"), (8, 524288, "GETDEL"),
              (8, 524288, "DEL"), (8, 65536, "GETDEL")]
    orders = ["ABV", "BVA", "VAB", "VBA", "BAV", "AVB"]
    if replica:
        ROUNDS = 256
        shapes = [(8, 524288, "DEL"), (8, 524288, "GETDEL")]
        orders = ["AXB", "XBA", "BAX", "BXA", "XAB", "ABX"]
    for i, order in enumerate(orders):
        for shape in shapes[::1 if i % 2 == 0 else -1]:
            for name in order:
                values = peer.run(name, peers[name], sys.argv[4], shape)
                writer.writerow([i, name, *shape, *values])
                sys.stdout.flush()
