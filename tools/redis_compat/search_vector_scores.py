#!/usr/bin/env python3
"""Redis 8.12 pure vector scores/explanations versus real native TCP servers."""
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
        args.reference_cache.write_text(json.dumps(reference, indent=2) + '\n')
    checks = differences = 0
    with args.output.open('w') as output:
        for mode in args.modes:
            actual = (row for protocol in (2, 3) for row in exercise(args, 'nazo', None if mode == 'memory' else mode, protocol))
            for expected, observed in zip(reference, actual, strict=True):
                assert all(expected[key] == observed[key] for key in ('case', 'protocol', 'scorer', 'explain', 'command'))
                equal = expected['response'] == observed['response']
                checks += 1
                differences += not equal
                output.write(json.dumps(dict(mode=mode, equal=equal, expected=expected, actual=observed)) + '\n')
                output.flush()
    print(json.dumps(dict(checks=checks, differences=differences, output=str(args.output))))
    raise SystemExit(bool(differences))


if __name__ == '__main__':
    main()
