"""Flat/geographic shapes: geometry predicates, boundaries, parsing and updates."""
import json
from search_numeric_multivalue import main

SHAPES = [
    'POINT(0 0)', 'POINT(1 1)', 'POINT(1 0)', 'POINT(2 2)', 'POINT(3 3)',
    'POINT(-0 -0)', 'POINT(180 0)', 'POINT(-180 0)', 'POINT(179.5 0)', 'POINT(-179.5 0)',
    'POINT(0 90)', 'POINT(90 90)', 'POINT(0 -90)', 'POINT(0 80)', 'POINT(90 80)',
    'POINT(360 0)', 'POINT(0 91)', 'POINT(0 -91)',
    'POLYGON((0 0,0 1,1 1,1 0,0 0))',
    'POLYGON((0 0,1 0,1 1,0 1,0 0))',
    'POLYGON((0 0,0 1,1 1,1 0))',
    'POLYGON((-1 -1,-1 2,2 2,2 -1,-1 -1))',
    'POLYGON((1 0,1 1,2 1,2 0,1 0))',
    'POLYGON((-2 -2,-2 2,2 2,2 -2,-2 -2),(-1 -1,1 -1,1 1,-1 1,-1 -1))',
    'POLYGON((0 0,0 4,1 4,1 1,4 1,4 0,0 0))',
    'POLYGON((0 0,1 1,0 1,1 0,0 0))',
    'POLYGON((0 0,1 0,2 0,0 0))',
    'POLYGON((0 0,0 0,1 0,0 1,0 0))',
    'POLYGON((179 -1,179 1,-179 1,-179 -1,179 -1))',
    'POLYGON((-60 70,60 70,60 80,-60 80,-60 70))',
    'POLYGON((0 80,120 80,-120 80,0 80))',
    'POLYGON((0 -80,-120 -80,120 -80,0 -80))',
    'POLYGON((0 0,179 1,0 2,0 0))',
    'LINESTRING(0 0,1 1)', 'MULTIPOINT((0 0),(1 1))',
    'POLYGON EMPTY', 'POINT EMPTY', 'point(0 0)', ' POINT(0 0)',
    'POINT(1)', 'POINT(1 2 3)', 'POINT Z (1 2 3)', 'POINT(nan 0)', 'POINT(inf 0)',
    'POLYGON((0 0,1 1))', '', 'invalid',
]
QUERIES = [SHAPES[index] for index in [0,1,2,3,6,7,8,10,12,13,14,18,21,22,23,24,28,29,30,31,32]]


def cases():
    for coordinates in [[], ['FLAT'], ['SPHERICAL']]:
        yield ['FLUSHALL']
        yield ['FT.CREATE', 'i', 'SCHEMA', 'g', 'GEOSHAPE', *coordinates,
               'id', 'NUMERIC', 'SORTABLE', 't', 'TEXT']
        for index, shape in enumerate(SHAPES):
            yield ['HSET', f'd:{index:02}', 'g', shape, 'id', index, 't', 'alpha']
        yield ['FT.SEARCH', 'i', '*', 'NOCONTENT', 'SORTBY', 'id', 'ASC', 'LIMIT', 0, 100]
        for shape in QUERIES:
            for operation in ['WITHIN', 'CONTAINS', 'INTERSECTS', 'DISJOINT']:
                query = f'@g:[{operation} $shape]'
                yield ['FT.SEARCH', 'i', query, 'PARAMS', 2, 'shape', shape, 'NOCONTENT',
                       'SORTBY', 'id', 'ASC', 'LIMIT', 0, 100, 'DIALECT', 3]
                yield ['FT.EXPLAIN', 'i', query, 'PARAMS', 2, 'shape', shape, 'DIALECT', 3]
        for query in ['@g:[within $shape]', '@g:[CONTAIN $shape]', '@g:[WITHIN]',
                      '@g:[WITHIN POINT(0 0)]', '@g:[WITHIN "POINT(0 0)"]',
                      '@g:[WITHIN \'POINT(0 0)\']', '@id:[WITHIN $shape]',
                      '@missing:[WITHIN $shape]', '@g:[0 1]',
                      'alpha @g:[WITHIN $shape]', '@g:[WITHIN $shape]=>{$weight:2;}']:
            for dialect in [1,2,3,4]:
                yield ['FT.SEARCH', 'i', query, 'PARAMS', 2, 'shape', QUERIES[12],
                       'NOCONTENT', 'SORTBY', 'id', 'ASC', 'LIMIT', 0, 100, 'DIALECT', dialect]
        for shape in SHAPES[-14:]:
            yield ['FT.SEARCH', 'i', '@g:[INTERSECTS $shape]', 'PARAMS', 2, 'shape', shape,
                   'NOCONTENT', 'DIALECT', 3]
        for scorer in ['BM25STD', 'TFIDF', 'BM25', 'DISMAX', 'DOCSCORE']:
            yield ['FT.SEARCH', 'i', '@g:[WITHIN $shape]', 'PARAMS', 2, 'shape', QUERIES[12],
                   'SCORER', scorer, 'WITHSCORES', 'EXPLAINSCORE', 'NOCONTENT',
                   'SORTBY', 'id', 'ASC', 'LIMIT', 0, 100, 'DIALECT', 3]
        for change in [['HSET', 'd:00', 'g', 'POINT(9 9)'], ['HSET', 'd:01', 'g', 'bad'],
                       ['HDEL', 'd:02', 'g'], ['RENAME', 'd:03', 'renamed'], ['DEL', 'd:18']]:
            yield change
            yield ['FT.SEARCH', 'i', '@g:[WITHIN $shape]', 'PARAMS', 2, 'shape', QUERIES[12],
                   'NOCONTENT', 'SORTBY', 'id', 'ASC', 'LIMIT', 0, 100, 'DIALECT', 3]
        yield ['FT.AGGREGATE', 'i', '@g:[WITHIN $shape]', 'PARAMS', 2, 'shape', QUERIES[12],
               'LOAD', 2, '@g', '@__key', 'SORTBY', 2, '@__key', 'ASC', 'DIALECT', 3]
    for path in ['$.g', '$.g[*]', '$..g']:
        yield ['FLUSHALL']
        yield ['FT.CREATE', 'i', 'ON', 'JSON', 'SCHEMA', path, 'AS', 'g', 'GEOSHAPE', 'FLAT',
               '$.id', 'AS', 'id', 'NUMERIC', 'SORTABLE']
        for index, value in enumerate(['POINT(0 0)', ['POINT(0 0)'], [], None,
                                      ['POINT(0 0)', 'POINT(1 1)'], 'bad', 1, True,
                                      {'type':'Point','coordinates':[0,0]}, {'x':1}]):
            yield ['JSON.SET', f'd:{index:02}', '$', json.dumps(dict(g=value, id=index))]
        yield ['JSON.SET', 'nested', '$', json.dumps(dict(g='POINT(0 0)',child={'g':'POINT(1 1)'},id=99))]
        for query in ['*', '@g:[WITHIN $shape]', '@g:[DISJOINT $shape]']:
            yield ['FT.SEARCH', 'i', query, 'PARAMS', 2, 'shape', QUERIES[12],
                   'NOCONTENT', 'SORTBY', 'id', 'ASC', 'LIMIT', 0, 100, 'DIALECT', 3]


if __name__ == '__main__':
    main(cases)
