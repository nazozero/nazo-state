#!/usr/bin/env python3
"""Compare ordered query and score expansions against Redis 8.12, including filtered KNN."""
from search_diff import cached
from contextlib import closing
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


if __name__ == '__main__':
    cached(__doc__, exercise, ('protocol', 'command'), verify=True)
