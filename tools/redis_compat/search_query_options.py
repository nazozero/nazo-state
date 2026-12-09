"""Legacy numeric/geo predicates and query-language selection over live indexes."""
from search_numeric_multivalue import main


def cases():
    yield ['FLUSHALL']
    yield ['FT.CREATE', 'i', 'STOPWORDS', 0, 'SCHEMA', 't', 'TEXT', 'n', 'NUMERIC',
           'g', 'GEO', 'other', 'GEO', 'strange field', 'NUMERIC']
    for key, text, number, point in [('a', 'running', -1, '0,0'), ('b', 'runs', 0, '0.001,0'),
                                     ('c', 'run', 5, '1,1'), ('d', 'runner', 10, '10,10')]:
        yield ['HSET', key, 't', text, 'n', number, 'strange field', number, 'g', point, 'other', '0,0']
    for dialect in [1, 2, 4]:
        for expr in ['*', 'running', 'absent', '', '@n:[0 10]']:
            for tail in [['FILTER', 'n', 0, 5], ['FILTER', 'n', '(0', '(10'],
                         ['FILTER', 'n', '-inf', '+inf'], ['FILTER', 'strange field', -1, 0],
                         ['GEOFILTER', 'g', 0, 0, 1, 'km'],
                         ['FILTER', 'n', 0, 5, 'GEOFILTER', 'g', 0, 0, 1, 'km'],
                         ['GEOFILTER', 'g', 0, 0, 1, 'km', 'GEOFILTER', 'other', 10, 10, 1, 'km']]:
                yield ['FT.SEARCH', 'i', expr, *tail, 'NOCONTENT', 'WITHSCORES', 'DIALECT', dialect]
        for tail in [['FILTER'], ['FILTER', 'n'], ['FILTER', 'n', 0], ['FILTER', 'n', 5, 0],
                     ['FILTER', 'absent', 0, 1], ['FILTER', 't', 0, 1], ['FILTER', 'g', 0, 1],
                     ['FILTER', 'n', 'bad', 1], ['FILTER', 'n', 0, 'bad'],
                     ['FILTER', 'n', '+inf', 'inf'], ['FILTER', 'n', '-inf', '-inf'],
                     ['FILTER', 'n', 'nan', 1], ['FILTER', 'n', '', ''], ['FILTER', 'n', '(', '1'],
                     ['FILTER', 'n', ' 0', '5'], ['FILTER', 'n', '0 ', '5'],
                     ['FILTER', 'n', '0x0', '0x1p+2'], ['FILTER', 'n', '$lo', '$hi'],
                     ['GEOFILTER'], ['GEOFILTER', 'g', 0, 0, 1],
                     ['GEOFILTER', 'absent', 0, 0, 1, 'km'], ['GEOFILTER', 't', 0, 0, 1, 'km'],
                     ['GEOFILTER', 'g', 'x', 0, 1, 'km'], ['GEOFILTER', 'g', 0, 'x', 1, 'km'],
                     ['GEOFILTER', 'g', 0, 0, 'x', 'km'], ['GEOFILTER', 'g', 0, 0, 1, 'bad'],
                     ['GEOFILTER', 'g', 0, 0, 1, 'KM'], ['GEOFILTER', 'g', 0, 0, 0, 'm'],
                     ['GEOFILTER', 'g', 0, 0, -1, 'km'], ['GEOFILTER', 'g', 181, 0, 1, 'km'],
                     ['GEOFILTER', 'g', 0, 91, 1, 'km'], ['GEOFILTER', 'g', 0, 0, 'inf', 'km'],
                     ['GEOFILTER', 'g', '', 0, 1, 'km'], ['GEOFILTER', 'g', 0, 0, 'nan', 'km']]:
            yield ['FT.SEARCH', 'i', '*', *tail, 'DIALECT', dialect, 'NOCONTENT']
    for tail in [[], ['LANGUAGE'], ['LANGUAGE', 'unknown'], ['LANGUAGE', ' English'],
                 ['LANGUAGE', 'ENGLISH'], ['LANGUAGE', 'spanish'], ['LANGUAGE', 'tagalog'],
                 ['LANGUAGE', 'english', 'LANGUAGE', 'spanish'], ['SLOP', -1], ['SLOP', -2]]:
        yield ['FT.SEARCH', 'i', 'running', 'NOCONTENT', *tail]
        yield ['FT.EXPLAIN', 'i', 'running', *tail]
        yield ['FT.AGGREGATE', 'i', 'running', 'LOAD', 1, '@__key', *tail]


if __name__ == '__main__':
    main(cases)
