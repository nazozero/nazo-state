"""Force a failing/short WAL append after GETEX has staged its predecessor reply."""
import argparse
import csv
from pathlib import Path
import resource
import signal
import sys
import tempfile
import time
from bench import Server, request


if __name__ == '__main__':
    p = argparse.ArgumentParser()
    for name in ('baseline', 'candidate', 'disk'):
        p.add_argument(name)
    p.add_argument('--server-cpu', type=int, default=0)
    args = p.parse_args()
    signal.signal(signal.SIGXFSZ, signal.SIG_IGN)
    writer = csv.writer(sys.stdout)
    writer.writerow(('variant', 'mode', 'partial_bytes', 'reply', 'reopened_value', 'reopened_ttl'))
    for mode in ('write', 'sync'):
        for variant in ('baseline', 'candidate'):
            binary = getattr(args, variant)
            for extra in (0, 7):
                with tempfile.TemporaryDirectory(dir=args.disk) as path:
                    far = time.time_ns() // 1_000_000 + 3_600_000
                    value = bytes(range(251)) * 18
                    db = Server(binary, mode, path, args.server_cpu, restore_signals=False)
                    try:
                        assert db.call(b'SET', b'k', value, b'PXAT', str(far).encode()) == b'+OK'
                        cap = (Path(path) / 'state.wal').stat().st_size + extra
                        resource.prlimit(db.process.pid, resource.RLIMIT_FSIZE, (cap, cap))
                        db.sock.sendall(request(b'PING') + request(b'GETEX', b'k', b'PERSIST'))
                        assert db.reply() == b'+PONG'
                        failure = db.reply()
                        assert failure == b'-MISCONF storage operation failed', failure
                        assert db.src.read(1) == b''
                    finally:
                        db.crash()
                    db = Server(binary, mode, path, args.server_cpu)
                    try:
                        assert db.call(b'GET', b'k') == value
                        before = time.time_ns() // 1_000_000
                        ttl = int(db.call(b'PTTL', b'k')[1:])
                        after = time.time_ns() // 1_000_000
                        assert before - 2 <= far - ttl <= after + 2
                    finally:
                        db.crash()
                    writer.writerow((variant, mode, extra, 'MISCONF', 'original', 'original'))
