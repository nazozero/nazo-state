"""Wire commands with and without a deadline change, counting server-side allocations."""
import argparse
import csv
import os
import struct
import sys
import tempfile
from pathlib import Path
from bench import Server


def run(binary, mode, size, measured, cpu, disk, lib):
    n = 16
    payload = b'\x00' * size
    with tempfile.TemporaryDirectory(dir=disk) as root:
        counter = Path(root) / 'counter'
        counter.write_bytes(b'\x00' * 16)
        env = dict(os.environ, LD_PRELOAD=lib, GETEX_COUNT_SIZE=str(size), GETEX_COUNT_FILE=str(counter))
        db = Server(binary, mode, Path(root) / 'db', cpu, env)
        try:
            def issue(i):
                if measured == 'change':
                    args = [b'PERSIST'] if i % 2 else [b'PX', b'3600000']
                    result = db.call(b'GETEX', b'k', *args)
                elif measured == 'noop':
                    result = db.call(b'GETEX', b'k', b'PERSIST')
                else:
                    result = db.call(b'GET', b'k')
                assert result == payload
            assert db.call(b'SET', b'k', payload) == b'+OK'
            for i in range(4):
                issue(i)
            initial = struct.unpack('=QQ', counter.read_bytes())
            for i in range(n):
                issue(i)
            final = struct.unpack('=QQ', counter.read_bytes())
            return (n, *(b - a for a, b in zip(initial, final)))
        finally:
            db.crash()


if __name__ == '__main__':
    p = argparse.ArgumentParser()
    for name in ('baseline', 'candidate', 'disk', 'library'):
        p.add_argument(name)
    p.add_argument('--server-cpu', type=int, default=0)
    args = p.parse_args()
    writer = csv.writer(sys.stdout)
    writer.writerow(('variant', 'mode', 'value_bytes', 'case', 'commands', 'matching_malloc', 'matching_realloc'))
    for mode in ('write', 'sync'):
        for size in (32, 262144):
            for case in ('change', 'noop', 'get'):
                for tag in ('baseline', 'candidate'):
                    result = run(getattr(args, tag), mode, size, case, args.server_cpu, args.disk, args.library)
                    writer.writerow((tag, mode, size, case, *result))
