"""Observe actual module read tracking, including aggregate key discovery."""
import argparse
from contextlib import closing
import json
from pathlib import Path
from tempfile import TemporaryDirectory

from client_tracking import barrier
from persistence import redis_server
from streams import server
from wire import Connection


def scenario(port, version):
    rows = []
    with closing(Connection(port, version)) as reader, closing(Connection(port, 3)) as receiver, closing(Connection(port)) as writer:
        recipient = receiver.request('CLIENT', 'ID')[1]
        target = receiver if version == 2 else reader
        commands = [
            ('TS.GET', 'series'),
            ('TS.RANGE', 'series', '-', '+'),
            ('TS.QUERYINDEX', 'site=one'),
            ('TS.QUERYLABELS', 'VALUES', 'site', 'FILTER', 'site=one'),
            ('TS.MGET', 'WITHLABELS', 'FILTER', 'site=one'),
            ('TS.MRANGE', '-', '+', 'WITHLABELS', 'FILTER', 'site=one'),
            ('TS.MREVRANGE', '-', '+', 'FILTER', 'site=one'),
            ('TS.MRANGE', '-', '+', 'FILTER', 'site=one', 'GROUPBY', 'site', 'REDUCE', 'sum'),
            ('TS.MGET', 'FILTER', 'site=absent'),
        ]
        for command in commands:
            writer.request('FLUSHDB')
            assert writer.request('TS.ADD', 'series', 1, 2, 'LABELS', 'site', 'one')[0] == ':'
            options = ('REDIRECT', recipient) if version == 2 else ()
            assert reader.request('CLIENT', 'TRACKING', 'ON', *options) == ['+', 'OK']
            reply = reader.request(*command)
            assert reply[0] != '-', (command, reply)
            assert writer.request('TS.ADD', 'series', 2, 3)[0] == ':'
            rows.append((command, barrier(target)))
            assert reader.request('CLIENT', 'TRACKING', 'OFF') == ['+', 'OK']
            barrier(target)
    return rows


def run(args, output):
    checks = differences = 0
    for version in (2, 3):
        with TemporaryDirectory() as temporary:
            root = Path(temporary)
            reference = root/'redis'; reference.mkdir()
            with redis_server(args, reference) as port:
                expected = scenario(port, version)
            actual = expected
            if args.nazo_server:
                candidate = root/'nazo'; candidate.mkdir()
                with server(args.nazo_server, candidate) as port:
                    actual = scenario(port, version)
            for (command, e), (other, a) in zip(expected, actual, strict=True):
                assert command == other
                checks += 1
                differences += e != a
                output.write(json.dumps(dict(protocol=version, command=command, expected=e, actual=a, equal=e == a))+'\n')
            output.flush()
    return dict(checks=checks, differences=differences)


if __name__ == '__main__':
    parser = argparse.ArgumentParser()
    parser.add_argument('--redis-server', required=True, type=Path)
    parser.add_argument('--modules', required=True, type=Path)
    parser.add_argument('--nazo-server', type=Path)
    parser.add_argument('--output', required=True, type=Path)
    args = parser.parse_args()
    with args.output.open('w') as output:
        result = run(args, output)
    print(json.dumps(result, sort_keys=True))
    if result['differences']: raise SystemExit(1)
