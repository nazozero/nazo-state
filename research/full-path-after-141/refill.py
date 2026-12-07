"""From the research directory, taskset -c CLIENT python3 refill.py NAZO VALKEY SERVER_CPU."""
import csv
import os
import socket
import statistics
import sys
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / 'full-path-after-139'))
import mget_peer as peer

PAGE_KIB = os.sysconf('SC_PAGE_SIZE') // 1024
WINDOW = 96


def workload(sock, verb, pid):
    keys = [bytes([13, i]) + bytes([48+i]) * 6 for i in range(8)]
    vals = [bytes([160+i]) * (512 * 1024) for i in range(8)]
    put = b''.join(peer.frame([b'SET', k, v]) for k, v in zip(keys, vals))
    take = b''.join(peer.frame([verb.encode(), k]) for k in keys)
    want = b':1\r\n' * 8 if verb == 'DEL' else b''.join(
        b'$%d\r\n' % len(v) + v + b'\r\n' for v in vals)
    sock.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
    stat = Path('/proc') / str(pid) / 'stat'
    clock = (~pid << 3) | 2

    def pages():
        fields = stat.read_text().rsplit(') ', 1)[1].split()
        # Linux /proc/[pid]/stat fields 10 (minor faults) and 24 (resident pages).
        return int(fields[7]), int(fields[21]) * PAGE_KIB

    with sock.makefile('rb', buffering=65536) as stream:
        def cycle():
            f0, _ = pages()
            c0 = time.clock_gettime_ns(clock)
            sock.sendall(put)
            assert stream.read(40) == b'+OK\r\n' * 8
            c1 = time.clock_gettime_ns(clock)
            f1, r1 = pages()
            sock.sendall(take)
            assert stream.read(len(want)) == want
            c2 = time.clock_gettime_ns(clock)
            f2, r2 = pages()
            return (c1-c0)/8, (c2-c1)/8, (f1-f0)/8, (f2-f1)/8, r1, r2

        for _ in range(8):
            cycle()
        rows = [cycle() for _ in range(WINDOW)]
        sock.sendall(b''.join(peer.frame([b'GET', k]) for k in keys))
        assert stream.read(40) == b'$-1\r\n' * 8
    return [statistics.mean(column) for column in zip(*rows)]


if __name__ == '__main__':
    binary, valkey, cpu = sys.argv[1:4]
    peer.workload = workload
    writer = csv.writer(sys.stdout)
    writer.writerow(('round', 'arm', 'verb', 'set_cpu_ns_key', 'del_cpu_ns_key',
                     'set_minflt_key', 'del_minflt_key', 'set_rss_kib', 'del_rss_kib'))
    for i, order in enumerate(('AHV', 'HVA', 'VAH', 'VHA', 'HAV', 'AVH')):
        for verb in ('DEL', 'GETDEL')[::1 if i % 2 == 0 else -1]:
            for arm in order:
                # H is the same Nazo binary with glibc's mmap + trim cutoffs fixed at
                # 16 MiB. This is a process-local diagnostic, never a product setting.
                for key in ('MALLOC_MMAP_THRESHOLD_', 'MALLOC_TRIM_THRESHOLD_'):
                    if arm == 'H':
                        os.environ[key] = str(16 << 20)
                    else:
                        os.environ.pop(key, None)
                row = peer.run(arm, str(Path(valkey if arm == 'V' else binary).resolve()), cpu, verb)
                writer.writerow((i, arm, verb, *row))
                sys.stdout.flush()
