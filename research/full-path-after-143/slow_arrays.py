"""Linux loopback. Usage: python3 slow_arrays.py BASE_SERVER CAND_SERVER [rounds]."""
import csv
import math
import os
import select
import socket
import subprocess
import sys
import threading
import time
from contextlib import ExitStack
from pathlib import Path

def frame(*parts):
    return b'*%d\r\n' % len(parts) + b''.join(b'$%d\r\n' % len(v) + v + b'\r\n' for v in parts)

def pss(pid):
    return int(next(line for line in Path(f'/proc/{pid}/smaps_rollup').read_text().splitlines()
                    if line.startswith('Pss:')).split()[1])

def queued(port, peers):
    total = 0
    for line in Path('/proc/net/tcp').read_text().splitlines()[1:]:
        f = line.split()
        if int(f[1].split(':')[1], 16) == port and int(f[2].split(':')[1], 16) in peers:
            total += int(f[4].split(':')[0], 16)
    return total

def run(binary, cores, width, clients):
    with subprocess.Popen(['taskset', '-c', cores, binary, '127.0.0.1:0', '16'],
                          stdout=subprocess.PIPE) as server:
        try:
            port = int(server.stdout.readline().strip().split(b':')[-1])
            addr = ('127.0.0.1', port)
            with ExitStack() as all_sockets, ExitStack() as slow:
                ctrl = all_sockets.enter_context(socket.create_connection(addr, 8))
                ctrl.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
                read = all_sockets.enter_context(ctrl.makefile('rb'))
                value = (bytes(range(251)) * (width // 251 + 1))[:width]
                ctrl.sendall(frame(b'SET', b'v', value) + frame(b'SET', b'm', b'0'))
                assert read.read(10) == b'+OK\r\n' * 2
                lag = []
                for _ in range(clients):
                    sock = slow.enter_context(socket.socket())
                    sock.settimeout(8)
                    sock.setsockopt(socket.SOL_SOCKET, socket.SO_RCVBUF, 64 << 10)
                    sock.connect(addr)
                    f = slow.enter_context(sock.makefile('rb', buffering=65536))
                    sock.sendall(frame(b'PING'))
                    assert f.readline() == b'+PONG\r\n'
                    lag.append((sock, f))
                start_pss = pss(server.pid)
                req = frame(b'MGET', b'm', b'v', b'absent', b'v', b'm')
                gate = threading.Barrier(2)
                def send_group():
                    gate.wait()
                    for conn, _ in lag:
                        conn.sendall(req)
                t = threading.Thread(target=send_group)
                t.start()
                gate.wait()
                sets, pings = [], []
                for i in range(256):
                    now = time.monotonic_ns()
                    ctrl.sendall(frame(b'SET', b'm', bytes([48 + i % 2])))
                    assert read.readline() == b'+OK\r\n'
                    end = time.monotonic_ns()
                    ctrl.sendall(frame(b'PING'))
                    assert read.readline() == b'+PONG\r\n'
                    sets.append((end - now) / 1000)
                    pings.append((time.monotonic_ns() - end) / 1000)
                t.join()
                peers = {conn.getsockname()[1] for conn, _ in lag}
                # Every slow peer has reply data before sampling and remains open through drain.
                for conn, _ in lag:
                    assert select.select([conn], [], [], 4)[0]
                blocked = pss(server.pid)
                kernel_q = queued(port, peers)
                for conn, f in lag:
                    assert f.readline() == b'*5\r\n' and f.readline() == b'$1\r\n'
                    marker = f.read(3)
                    assert marker in (b'0\r\n', b'1\r\n')
                    for i in range(2):
                        if i:
                            assert f.readline() == b'$-1\r\n'
                        assert f.readline() == b'$%d\r\n' % width
                        assert f.read(width) == value and f.read(2) == b'\r\n'
                    assert f.readline() == b'$1\r\n' and f.read(3) == marker
                    conn.sendall(frame(b'PING'))
                    assert f.readline() == b'+PONG\r\n'
                drained = pss(server.pid)
                slow.close()
                ctrl.sendall(frame(b'PING'))
                assert read.readline() == b'+PONG\r\n'
                cutoff = time.monotonic() + 1
                while time.monotonic() < cutoff:
                    if not any((l.split()[3] == '01' and int(l.split()[1].split(':')[1], 16) == port
                                and int(l.split()[2].split(':')[1], 16) in peers)
                               for l in Path('/proc/net/tcp').read_text().splitlines()[1:]):
                        break
                    time.sleep(.005)
                closed = pss(server.pid)
                quant = lambda v: sorted(v)[math.ceil(.99 * len(v)) - 1]
                return start_pss, blocked, drained, closed, kernel_q, quant(sets), max(sets), quant(pings), max(pings)
        finally:
            server.kill()
            server.wait()

if __name__ == '__main__':
    base, cand = (str(Path(s).resolve()) for s in sys.argv[1:3])
    rounds = int(sys.argv[3]) if len(sys.argv) > 3 else 6
    cpu = sorted(os.sched_getaffinity(0))
    server_cpu = ','.join(map(str, cpu[:2]))
    os.sched_setaffinity(0, {cpu[-1]})
    out = csv.writer(sys.stdout)
    out.writerow('r arm width slow start_pss blocked_pss drained_pss closed_pss tcp_queued_B set_p99_us set_max_us ping_p99_us ping_max_us'.split())
    for r in range(rounds):
        for n in (1179648, 1703939, 4194304):
            for arm in ('AXB', 'BXA', 'XAB', 'ABX', 'XBA', 'BAX')[r % 6]:
                out.writerow((r, arm, n, 6, *run(cand if arm == 'B' else base, server_cpu, n, 6)))
                sys.stdout.flush()
