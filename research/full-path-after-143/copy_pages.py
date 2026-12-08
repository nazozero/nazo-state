"""Usage: python3 copy_pages.py BASE_SERVER CAND_SERVER CAND_EXAMPLE [rounds]. Linux."""
import csv
import math
import os
import socket
import subprocess
import sys
import time
from pathlib import Path

def frame(*parts):
    return (b'*%d\r\n' % len(parts) +
            b''.join(b'$%d\r\n' % len(p) + p + b'\r\n' for p in parts))

def allocator(kind):
    env = os.environ.copy()
    if kind == 'hot':
        env.update(MALLOC_MMAP_THRESHOLD_=str(32 << 20), MALLOC_TRIM_THRESHOLD_=str(128 << 20))
    elif kind == 'cold':
        env.update(MALLOC_MMAP_THRESHOLD_=str(128 << 10))
    return env

def connect(proc, port):
    deadline = time.monotonic() + 10
    while True:
        try:
            return socket.create_connection(('127.0.0.1', port), 10)
        except ConnectionRefusedError:
            if proc.poll() is not None or time.monotonic() > deadline:
                raise
            time.sleep(.01)

def tcp(binary, core, size, depth, kind, count):
    with socket.socket() as probe:
        probe.bind(('127.0.0.1', 0))
        port = probe.getsockname()[1]
    cmd = ['taskset', '-c', str(core), binary, f'127.0.0.1:{port}', '2']
    with subprocess.Popen(cmd, stdout=subprocess.DEVNULL, env=allocator(kind)) as proc:
        try:
            with connect(proc, port) as sock, sock.makefile('rb', buffering=65536) as reader:
                sock.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
                keys = [f'key:{k}'.encode() for k in range(depth)]
                request = b''.join(frame(b'GETDEL', k) for k in keys) + frame(b'PING')
                miss = b''.join(frame(b'GET', k) for k in keys)
                payloads = []
                for epoch in range(2):
                    vs = [bytes([epoch * 32 + k + 1]) * size for k in range(depth)]
                    put = b''.join(frame(b'SET', k, v) for k, v in zip(keys, vs))
                    expect = b''.join(b'$%d\r\n' % size + v + b'\r\n' for v in vs) + b'+PONG\r\n'
                    payloads.append((put, expect))
                cpu_clock = (~proc.pid << 3) | 2
                stat = Path(f'/proc/{proc.pid}/stat')
                minor = lambda: int(stat.read_text().rsplit(')', 1)[1].split()[7])
                wall, cpu, faults, phases = [], 0, 0, 0
                for i in range(count + 8):
                    put, expected = payloads[i % 2]
                    f0 = minor()
                    c0 = time.clock_gettime_ns(cpu_clock)
                    start = time.monotonic_ns()
                    sock.sendall(put)
                    assert reader.read(depth * 5) == b'+OK\r\n' * depth
                    c1 = time.clock_gettime_ns(cpu_clock)
                    sock.sendall(request)
                    assert reader.read(len(expected)) == expected
                    end = time.monotonic_ns()
                    c2 = time.clock_gettime_ns(cpu_clock)
                    f1 = minor()
                    if i >= 8:
                        wall.append(end - start)
                        cpu += c2 - c0
                        phases += c2 - c1
                        faults += f1 - f0
                sock.sendall(miss)
                assert reader.read(depth * 5) == b'$-1\r\n' * depth
                pss = next(line for line in Path(f'/proc/{proc.pid}/smaps_rollup').read_text().splitlines()
                           if line.startswith('Pss:')).split()[1]
                ops = count * depth
                return (ops * 1e9 / sum(wall), cpu / ops,
                        sorted(wall)[math.ceil(count * .99) - 1] / 1000, faults / ops, pss, phases / ops)
        finally:
            proc.terminate()
            proc.wait(timeout=5)

def main():
    base, cand, consumer = (str(Path(p).resolve()) for p in sys.argv[1:4])
    rounds = int(sys.argv[4]) if len(sys.argv) > 4 else 6
    cpus = sorted(os.sched_getaffinity(0))
    server, client = cpus[0], cpus[-1]
    os.sched_setaffinity(0, {client})
    out = csv.writer(sys.stdout)
    out.writerow('round entry bytes depth allocator arm keys_s cpu_ns_key batch_p99_us faults_key end_pss_kib getdel_cpu_ns_key'.split())
    for r in range(rounds):
        order = ('AXB', 'XBA', 'BAX', 'BXA', 'XAB', 'ABX')[r % 6]
        for size, depth, kind in [(64, 8, 'default'), (524288, 8, 'default'),
                                   (524288, 8, 'cold'), (524288, 8, 'hot'),
                                   (2097152, 4, 'default'), (3250177, 2, 'default')]:
            for arm in order:
                raw = subprocess.check_output(['taskset', '-c', str(server), consumer, str(size), str(depth),
                    '160', 'owned' if arm == 'B' else 'borrow'], env=allocator(kind), text=True)
                out.writerow([r, 'native', size, depth, kind, arm, *raw.strip().split(','), ''])
                sys.stdout.flush()
        for size, depth, kind in [(64, 4, 'default'), (524288, 4, 'default'),
                                   (2097152, 4, 'default'), (3250177, 2, 'hot')]:
            for arm in order:
                out.writerow([r, 'tcp', size, depth, kind, arm,
                    *tcp(cand if arm == 'B' else base, server, size, depth, kind, 128)])
                sys.stdout.flush()

if __name__ == '__main__':
    main()
