#!/usr/bin/env python3
"""Redis 8.12 pure vector scores/explanations versus real native TCP servers."""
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
    with TemporaryDirectory(prefix='nazo-vector-score-') as temporary:
        root = Path(temporary)
        process = redis_server(args, root) if implementation == 'redis' else server(args.nazo_server, root, mode)
        with process as port, closing(Connection(port, protocol)) as client:
            assert client.request('FT.CREATE', 'vec', 'SCHEMA', 'body', 'TEXT', 'num', 'NUMERIC', 'SORTABLE',
                                  'shape', 'GEOSHAPE', 'FLAT', 'vec', 'VECTOR', 'FLAT', 6,
                                  'TYPE', 'FLOAT32', 'DIM', 2, 'DISTANCE_METRIC', 'L2') == ['+', 'OK']
            for i in range(3):
                assert client.request('HSET', f'doc:{i}', 'body', 'apple ' + 'banana ' * i, 'num', i,
                                      'shape', 'POINT(0 0)', 'vec', struct.pack('<2f', i, 0))[0] == ':'

            def ready():
                value = plain(client.request('FT.SEARCH', 'vec', '*', 'NOCONTENT', 'LIMIT', 0, 0))
                return (value[0] if isinstance(value, list) else value.get('total_results')) == 3

            wait_for(ready)
            vector = struct.pack('<2f', 0, 0)
            for case, expression, params in [
                ('plain wildcard', '*', []),
                ('pure KNN', '*=>[KNN 3 @vec $q AS d]', ['q', vector]),
                ('parenthesized KNN', '(*)=>[KNN 3 @vec $q AS d]', ['q', vector]),
                ('parameterized range', '@vec:[VECTOR_RANGE $radius $q]=>{$YIELD_DISTANCE_AS:d}', ['radius', 4, 'q', vector]),
                ('text-filtered KNN', '@body:apple=>[KNN 3 @vec $q AS d]', ['q', vector]),
                ('geometry weight control', '@shape:[WITHIN $polygon]', ['polygon', 'POLYGON((-2 -2,2 -2,2 2,-2 2,-2 -2))']),
            ]:
                for scorer in ('BM25STD', 'BM25STD.NORM', 'BM25STD.TANH', 'BM25', 'TFIDF',
                               'TFIDF.DOCNORM', 'DISMAX', 'DOCSCORE', 'HAMMING'):
                    for explain in (False, True):
                        options = ['EXPLAINSCORE'] if explain else []
                        command = ['FT.SEARCH', 'vec', expression, 'NOCONTENT', 'WITHSCORES', *options,
                                   'SCORER', scorer, 'LIMIT', 0, 3, 'DIALECT', 2]
                        if params:
                            command.extend(['PARAMS', len(params), *params])
                        reply = client.request(*command)
                        yield dict(case=case, protocol=protocol, scorer=scorer, explain=explain,
                                   command=[{'hex': x.hex()} if isinstance(x, bytes) else x for x in command],
                                   response=reply)


if __name__ == '__main__':
    cached(__doc__, exercise, ('case', 'protocol', 'scorer', 'explain', 'command'))
