"""JSON vector paths select points, while KNN and ranges rank documents."""
import json
import struct

from search_info import main


def create(algorithm, path):
    # Compare rankings and FT.INFO under the same search window. The two
    # servers have different defaults, covered by the native protocol tests.
    params = ['TYPE', 'FLOAT32', 'DIM', 2, 'DISTANCE_METRIC', 'L2']
    if algorithm == 'HNSW':
        params.extend(['EF_RUNTIME', 10])
    return ['FT.CREATE', 'i', 'ON', 'JSON', 'PREFIX', 1, 'd:', 'SCHEMA',
            '$.group', 'AS', 'group', 'TAG', path, 'AS', 'v', 'VECTOR',
            algorithm, len(params), *params]


def write(name, points, group='yes'):
    return ['JSON.SET', 'd:' + name, '$',
            json.dumps({'group': group, 'points': points}, separators=(',', ':'))]


def query(expression, dialect=2):
    return ['FT.SEARCH', 'i', expression, 'PARAMS', 2, 'q', struct.pack('<ff', 0, 0),
            'RETURN', 1, 'dist', 'SORTBY', 'dist', 'DIALECT', dialect]


def cases():
    for algorithm in ('FLAT', 'HNSW'):
        yield ['FLUSHALL']
        yield create(algorithm, '$.points[*]')
        # More nearest points in the same document than the requested HNSW EF.
        # A point-level top-k followed by deduplication would lose the other hits.
        yield write('a', [[20, 0], *([[1, 0]] * 12)], 'no')
        yield write('b', [None, [4, 0], [2, 0], None])
        yield write('c', [[3, 0]])
        yield write('none', [None])
        for dialect in (2, 3):
            for expr in ('*=>[KNN 1 @v $q AS dist]', '*=>[KNN 3 @v $q AS dist]',
                         '(@group:{yes})=>[KNN 2 @v $q AS dist]',
                         '@v:[VECTOR_RANGE 4 $q]=>{$YIELD_DISTANCE_AS:dist}'):
                yield query(expr, dialect)
        for change in (write('a', [[5, 0], [6, 0]]),
                       ['JSON.ARRAPPEND', 'd:b', '$.points', '[0,0]'],
                       ['DEL', 'd:b'], write('c', [[7, 0], [1]]),
                       write('c', [[7, 0], [1, 0]]), write('a', [None, None])):
            yield change
            yield query('*=>[KNN 8 @v $q AS dist]')
            yield query('@v:[VECTOR_RANGE 4 $q]=>{$YIELD_DISTANCE_AS:dist}')
            yield ['FT.INFO', 'i']
        for path in ('$.points', '$.points[*]'):
            yield ['FLUSHALL']
            yield create(algorithm, path)
            for points in ([], [None], [1, 0], [1], ['x', 1], [1, 'x'], [[1, 0]],
                           [[1, 0], [2, 0]], [[1, 0], [1]], [[1, 0], [2, 'x']],
                           [None, [2, 0]], [[1, 0], {}], [[1, 0], []], [[0, 0]]):
                yield write('a', points)
                yield ['FT.SEARCH', 'i', '*', 'NOCONTENT']
                yield query('*=>[KNN 1 @v $q AS dist]')
                yield ['FT.INFO', 'i']


if __name__ == '__main__':
    main(cases)
