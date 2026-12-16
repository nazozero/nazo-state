#!/usr/bin/env python3
"""Compare ordered query and score expansions against Redis 8.12, including filtered KNN."""
import argparse
from contextlib import closing
import json
from pathlib import Path
import struct
from tempfile import TemporaryDirectory

from persistence import plain, redis_server
from streams import server
from topology import wait_for
from wire import Connection


def exercise(args, implementation, mode, protocol):
    with TemporaryDirectory(prefix='nazo-word-expansion-') as temporary:
        root = Path(temporary)
        process = redis_server(args, root) if implementation == 'redis' else server(args.nazo_server, root, mode)
        with process as port, closing(Connection(port, protocol)) as client:
            vector = struct.pack('<2f', 0, 0)
            for name, field_options in [('stem', []), ('literal', ['NOSTEM']),
                                        ('expanded', ['PHONETIC', 'dm:en'])]:
                assert client.request('FT.CREATE', name, 'PREFIX', 1, name + ':', 'SKIPINITIALSCAN', 'SCHEMA',
                                      'body', 'TEXT', *field_options, 'vec', 'VECTOR', 'FLAT', 6,
                                      'TYPE', 'FLOAT32', 'DIM', 2, 'DISTANCE_METRIC', 'L2') == ['+', 'OK']
                if name == 'expanded':
                    for group in ('z', 'a'):
                        assert client.request('FT.SYNUPDATE', name, group, 'SKIPINITIALSCAN', 'apple', 'fruit') == ['+', 'OK']
                assert client.request('HSET', name + ':1', 'body', 'apple appl', 'vec', vector)[0] == ':'

                def ready():
                    value = plain(client.request('FT.SEARCH', name, '*', 'NOCONTENT', 'LIMIT', 0, 0))
                    return (value[0] if isinstance(value, list) else value.get('total_results')) == 1

                wait_for(ready)
                for expression in ('apple', '@body:apple'):
                    command = ['FT.EXPLAIN', name, expression, 'DIALECT', 2]
                    yield dict(protocol=protocol, command=command, response=client.request(*command))
                    for suffix, params in [('', []), ('=>[KNN 1 @vec $q AS d]', ['PARAMS', 2, 'q', vector])]:
                        for scorer in ('BM25STD', 'BM25STD.NORM', 'BM25STD.TANH'):
                            for flags in ([], ['EXPLAINSCORE'], ['VERBATIM', 'EXPLAINSCORE']):
                                command = ['FT.SEARCH', name, expression + suffix, 'NOCONTENT', 'WITHSCORES',
                                           *flags, 'SCORER', scorer, 'LIMIT', 0, 1, 'DIALECT', 2, *params]
                                yield dict(protocol=protocol, response=client.request(*command),
                                           command=[{'hex': x.hex()} if isinstance(x, bytes) else x for x in command])


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--redis-server', type=Path, required=True)
    parser.add_argument('--modules', type=Path, required=True)
    parser.add_argument('--nazo-server', type=Path, required=True)
    parser.add_argument('--reference-cache', type=Path, required=True)
    parser.add_argument('--output', type=Path, required=True)
    parser.add_argument('--modes', nargs='+', default=['memory', 'write-group', 'sync-group'])
    args = parser.parse_args()
    for name in ('redis_server', 'modules', 'nazo_server', 'reference_cache', 'output'):
        setattr(args, name, getattr(args, name).resolve())
    if args.reference_cache.exists():
        reference = json.loads(args.reference_cache.read_text())
    else:
        reference = [row for protocol in (2, 3) for row in exercise(args, 'redis', None, protocol)]
        repeated = (row for protocol in (2, 3) for row in exercise(args, 'redis', None, protocol))
        for first, second in zip(reference, repeated, strict=True):
            assert first == second, first['command']
        args.reference_cache.write_text(json.dumps(reference, indent=2) + '\n')
    checks = differences = 0
    with args.output.open('w') as output:
        for mode in args.modes:
            actual = (row for protocol in (2, 3) for row in exercise(args, 'nazo', None if mode == 'memory' else mode, protocol))
            for expected, observed in zip(reference, actual, strict=True):
                assert all(expected[key] == observed[key] for key in ('protocol', 'command'))
                equal = expected['response'] == observed['response']
                checks += 1
                differences += not equal
                output.write(json.dumps(dict(mode=mode, equal=equal, expected=expected, actual=observed)) + '\n')
                output.flush()
    print(json.dumps(dict(checks=checks, differences=differences, output=str(args.output))))
    raise SystemExit(bool(differences))


if __name__ == '__main__':
    main()
