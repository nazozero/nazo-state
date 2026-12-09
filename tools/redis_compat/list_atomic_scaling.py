"""Measure Lua/EXEC deque cost by live value size and edit count, with/without a document prefix."""
import argparse
from contextlib import closing
import json
from pathlib import Path
import statistics
from tempfile import TemporaryDirectory
import time

from streams import server
from wire import Connection


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('--server', required=True)
    p.add_argument('--mode', choices=('memory', 'write-group', 'sync-group'), default='memory')
    p.add_argument('--output', type=Path, required=True)
    p.add_argument('--sizes', default='256,8192,65536')
    p.add_argument('--edits', default='1,32,256')
    args = p.parse_args()
    with args.output.open('w') as output:
        for schema in (False, True):
            with TemporaryDirectory() as directory, server(args.server, Path(directory), None if args.mode == 'memory' else args.mode) as port, closing(Connection(port)) as c:
                if schema:
                    assert c.request('FT.CREATE', 'idx', 'ON', 'HASH', 'PREFIX', 1, 'list:', 'SCHEMA', 'title', 'TEXT') == ['+', 'OK']
                for size in map(int, args.sizes.split(',')):
                    c.request('DEL', 'list:test')
                    for i in range(0, size, 512):
                        assert c.request('RPUSH', 'list:test', *([b'x' * 32] * min(512, size - i)))[0] == ':'
                    for scope in ('lua', 'exec'):
                        for edits in map(int, args.edits.split(',')):
                            samples = []
                            wal_bytes = []
                            for trial in range(4):
                                # Inspect acknowledged journal growth outside
                                # the timed region. Keep first capacity growth
                                # and steady edits as separate raw samples.
                                before = sum(path.stat().st_size for path in Path(directory).rglob('*.wal'))
                                if scope == 'lua':
                                    start = time.perf_counter_ns()
                                    reply = c.request('EVAL', "for i=1,tonumber(ARGV[2]) do redis.call('LPUSH',KEYS[1],ARGV[1]);redis.call('RPOP',KEYS[1]);end;return redis.call('LLEN',KEYS[1])", 1, 'list:test', b'x' * 32, edits)
                                    elapsed = time.perf_counter_ns() - start
                                    assert reply == [':', str(size)], reply
                                else:
                                    c.request('MULTI')
                                    for _ in range(edits):
                                        c.request('LPUSH', 'list:test', b'x' * 32)
                                        c.request('RPOP', 'list:test')
                                    start = time.perf_counter_ns()
                                    reply = c.request('EXEC')
                                    elapsed = time.perf_counter_ns() - start
                                    assert reply[0] == '*' and len(reply[1]) == 2 * edits
                                # Keep the actual first sample separately: it
                                # may include the ring's next capacity growth.
                                samples.append(elapsed / 1e6)
                                after = sum(path.stat().st_size for path in Path(directory).rglob('*.wal'))
                                wal_bytes.append(after - before)
                            assert c.request('LLEN', 'list:test') == [':', str(size)]
                            row = dict(schema=schema, size=size, mode=scope, storage=args.mode, edits=edits, first_ms=samples[0], samples_ms=samples[1:], median_ms=statistics.median(samples[1:]), wal_bytes=wal_bytes)
                            print(json.dumps(row), file=output, flush=True)
                            print(json.dumps({key: row[key] for key in ('schema', 'size', 'mode', 'storage', 'edits', 'median_ms')}), flush=True)


if __name__ == '__main__':
    main()
