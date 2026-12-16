"""Geometry index admission: first insert failure, missing fields and partial postings."""
import json
import struct
from search_info import main

BOX = 'POLYGON((-1 -1,-1 1,1 1,1 -1,-1 -1))'
VECTOR = struct.pack('<2f', 0, 1)


def cases():
    for source in ['HASH', 'JSON']:
        for coordinates in ['FLAT', 'SPHERICAL']:
            yield ['FLUSHALL']
            fields = []
            for name, kind in [('n0', ['NUMERIC']), ('tag0', ['TAG']),
                               ('v0', ['VECTOR', 'FLAT', 6, 'TYPE', 'FLOAT32', 'DIM', 2, 'DISTANCE_METRIC', 'L2']),
                               ('g1', ['GEOSHAPE', coordinates]),
                               ('n1', ['NUMERIC', 'SORTABLE']), ('tag1', ['TAG']),
                               ('v1', ['VECTOR', 'FLAT', 6, 'TYPE', 'FLOAT32', 'DIM', 2, 'DISTANCE_METRIC', 'L2']),
                               ('g2', ['GEOSHAPE', coordinates]), ('n2', ['NUMERIC']),
                               ('t', ['TEXT']), ('absent', ['TAG', 'INDEXMISSING'])]:
                path = '$.' + name if source == 'JSON' else name
                fields.extend([path, 'AS', name, *kind])
            yield ['FT.CREATE', 'i', 'ON', source, 'PREFIX', 1, 'd:', 'SCHEMA', *fields]
            variants = [
                {},
                {'g1': 'bad', 'g2': 'bad'},
                {'g1': 'bad', 'g2': 'POINT(0 0)'},
                {'g1': 'POINT(0 0)', 'g2': 'bad'},
                {'g1': 'POINT(0 0)', 'g2': 'POINT(0 0)'},
                {'g1': 'bad', 'n2': 'invalid'},
            ]
            if source == 'JSON':
                variants += [{'g1': None}, {'g1': 'bad', 'g2': []}]
            for variant in variants:
                yield ['DEL', 'd:1']
                value = dict(n0=1, tag0='alpha', v0=[0, 1], n1=1, tag1='alpha', v1=[0, 1],
                             n2=1, t='hello')
                value.update(variant)
                if source == 'JSON':
                    yield ['JSON.SET', 'd:1', '$', json.dumps(value)]
                else:
                    value.update(v0=VECTOR, v1=VECTOR)
                    yield ['HSET', 'd:1', *(part for pair in value.items() for part in pair)]
                yield ['FT.INFO', 'i']
                for query in ['*', 'hello', '@n0:[1 1]', '@n1:[1 1]', '@n2:[1 1]',
                              '@tag0:{alpha}', '@tag1:{alpha}', 'ismissing(@absent)']:
                    yield ['FT.SEARCH', 'i', query, 'NOCONTENT', 'DIALECT', 3]
                for field in ['g1', 'g2']:
                    yield ['FT.SEARCH', 'i', f'@{field}:[WITHIN $shape]', 'PARAMS', 2,
                           'shape', BOX, 'NOCONTENT', 'DIALECT', 3]
                for field in ['v0', 'v1']:
                    yield ['FT.SEARCH', 'i', f'*=>[KNN 1 @{field} $q]', 'PARAMS', 2,
                           'q', VECTOR, 'NOCONTENT', 'DIALECT', 3]
                yield ['FT.AGGREGATE', 'i', '*', 'LOAD', 1, '@n1']
                yield ['FT.INFO', 'i']


if __name__ == '__main__':
    main(cases)
