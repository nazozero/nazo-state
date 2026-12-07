"""Paired TCP GETEX/GET timings and acknowledged state recovery on one filesystem."""
import argparse
import csv
import hashlib
import os
from pathlib import Path
import random
import socket
import subprocess
import tempfile
import time


def request(*args):
    chunks = [b'*%d\r\n' % len(args)]
    for arg in args:
        chunks.extend((b'$%d\r\n' % len(arg), arg, b'\r\n'))
    return b''.join(chunks)


class Server:
    def __init__(self, binary, mode, root, cpu, env=None, restore_signals=True):
        self.process = subprocess.Popen(['taskset', '-c', str(cpu), binary, '127.0.0.1:0', '1', root, mode], stdout=subprocess.PIPE, env=env, restore_signals=restore_signals)
        endpoint = self.process.stdout.readline().decode().strip()
        self.sock = socket.create_connection(('127.0.0.1', int(endpoint.rsplit(':', 1)[1])), timeout=20)
        self.sock.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
        self.src = self.sock.makefile('rb')

    def reply(self):
        header = self.src.readline()
        assert header.endswith(b'\r\n'), header
        if header[:1] == b'$':
            size = int(header[1:])
            if size == -1:
                return None
            value = self.src.read(size)
            assert len(value) == size and self.src.read(2) == b'\r\n'
            return value
        return header.rstrip(b'\r\n')

    def call(self, *args):
        self.sock.sendall(request(*args))
        return self.reply()

    def crash(self):
        self.process.kill()
        assert self.process.wait(timeout=20) == -9
        self.src.close()
        self.sock.close()
        self.process.stdout.close()

    def cpu(self):
        return sum(int(p.read_text().split()[0]) for p in Path(f'/proc/{self.process.pid}/task').glob('*/schedstat'))

    def pss(self):
        lines = Path(f'/proc/{self.process.pid}/smaps_rollup').read_text().splitlines()
        return int(next(line for line in lines if line.startswith('Pss:')).split()[1])


def wal_bytes(root):
    return sum(p.stat().st_size for p in Path(root).rglob('*') if p.is_file())


def run(binary, mode, root, cpu, operation, size, n, depth, windows):
    data = (bytes(range(256)) * ((size + 255) // 256))[:size]
    key = b'k\x00ey'
    far = str(int(time.time() * 1000) + 3_600_000).encode()
    with tempfile.TemporaryDirectory(dir=root) as directory:
        db = Server(binary, mode, directory, cpu)
        try:
            assert db.call(b'SET', key, data) == b'+OK'
            if operation == 'GETEX':
                cmds = [request(b'GETEX', key, b'PXAT', far), request(b'GETEX', key, b'PERSIST')]
            else:
                cmds = [request(b'GET', key)] * 2
            # Even depth leaves the target key permanent after every batch.
            batch = (cmds[0] + cmds[1]) * (depth // 2)

            def one_batch():
                db.sock.sendall(batch)
                for _ in range(depth):
                    assert db.reply() == data

            for _ in range(4):
                one_batch()
            latencies = []
            cpu_used = elapsed = growth = 0
            for window in range(windows):
                if window:
                    assert db.call(b'NZCHECKPOINT') == b'+OK'
                initial_size = wal_bytes(directory)
                initial_cpu = db.cpu()
                start = time.perf_counter_ns()
                for _ in range(n // depth):
                    before = time.perf_counter_ns()
                    one_batch()
                    latencies.append(time.perf_counter_ns() - before)
                elapsed += time.perf_counter_ns() - start
                cpu_used += db.cpu() - initial_cpu
                final_size = wal_bytes(directory)
                growth += final_size - initial_size
            pss = db.pss()
            assert (growth > 0) == (operation == 'GETEX')
            assert db.call(b'PTTL', key) == b':-1'
            assert db.call(b'GETEX', key, b'PERSIST') == data
            assert db.call(b'GETEX', b'missing', b'PX', b'123') is None
            assert wal_bytes(directory) == final_size
            for other, item in [(b'past', b'remove'), (b'future', b'retain')]:
                assert db.call(b'SET', other, item) == b'+OK'
            assert db.call(b'GETEX', b'past', b'PXAT', b'1') == b'remove'
            assert db.call(b'GETEX', b'future', b'PXAT', far) == b'retain'
        finally:
            db.crash()
        db = Server(binary, mode, directory, cpu)
        try:
            assert db.call(b'GET', key) == data and db.call(b'PTTL', key) == b':-1'
            assert db.call(b'GET', b'past') is None and db.call(b'GET', b'future') == b'retain'
            before = time.time_ns() // 1_000_000
            ttl = int(db.call(b'PTTL', b'future')[1:])
            after = time.time_ns() // 1_000_000
            assert before - 2 <= int(far) - ttl <= after + 2
        finally:
            db.crash()
        latencies.sort()
        quantile = lambda q: latencies[(len(latencies) * q + 999) // 1000 - 1] / 1000
        n *= windows
        return dict(windows=windows, ops=n, depth=depth, elapsed_ns=elapsed, throughput=1e9*n/elapsed, cpu_ns_per_op=cpu_used/n, p99_batch_us=quantile(990), p999_batch_us=quantile(999), pss_kib=pss, wal_bytes=growth, reopened='ok')


if __name__ == '__main__':
    p = argparse.ArgumentParser()
    p.add_argument('baseline')
    p.add_argument('candidate')
    p.add_argument('disk')
    p.add_argument('output')
    p.add_argument('--server-cpu', type=int, default=0)
    p.add_argument('--client-cpu', type=int, default=1)
    p.add_argument('--rounds', type=int, default=6)
    p.add_argument('--windows', type=int, default=1)
    args = p.parse_args()
    os.sched_setaffinity(0, {args.client_cpu})
    cases = [(mode, op, size) for mode in ('write', 'sync') for op, size in [('GETEX',32), ('GETEX',262144), ('GET',262144)]]
    digests = {b:hashlib.sha256(Path(b).read_bytes()).hexdigest() for b in (args.baseline,args.candidate)}
    with open(args.output, 'w') as out:
        writer = None
        for repeat in range(args.rounds):
            order = cases.copy()
            random.Random(81 + repeat).shuffle(order)
            for case in order:
                mode, op, size = case
                variants = [('baseline', args.baseline), ('candidate', args.candidate)]
                if (repeat + cases.index(case)) % 2:
                    variants.reverse()
                for position, (tag, binary) in enumerate(variants):
                    n = 96 if size > 32 else (8192 if mode == 'write' else 512)
                    result = run(binary, mode, args.disk, args.server_cpu, op, size, n, 2 if mode == 'sync' else 8, args.windows)
                    row = dict(round=repeat+1, mode=mode, op=op, size=size, position=position+1, variant=tag, elf_sha256=digests[binary], **result)
                    if writer is None:
                        writer = csv.DictWriter(out, fieldnames=row)
                        writer.writeheader()
                    writer.writerow(row)
                    out.flush()
