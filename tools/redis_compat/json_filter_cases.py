"""Redis JSONPath expression filters beyond ordinary path selection."""
import json


DOCUMENT = {
    'limit': 2,
    'obj': {'id': 1, 'name': 'a'},
    'rows': [
        {'n': 1, 's': 'alpha', 'a': [1, 2], 'o': {'x': 1}, 'f': False},
        {'n': 3, 's': 'beta', 'a': [2, 3], 'o': {'x': 2, 'y': 1}, 'f': None},
        {'n': 5, 's': 'héllo', 'a': [], 'o': {}, 'f': []},
        {'n': 7, 's': '', 'a': [4, 'x'], 'o': {'z': 3}},
        {'s': 'z', 'o': {}},
    ],
}


def predicates():
    yield from ['@.n + 1 >= 4', '@.n * 2 < 9', '(@.n + 1) / 2 == 2',
                '-@.n == -3', '@.n % 2 == 1', '@.n / 0 > 1', '@.s * 2 == 0',
                'length(@.s) >= 4', '@.s.length() >= 4', '@.a.sum() > 3',
                '@.a.min() == 1', '@.a.max() == 3', '@.a.avg() >= 2',
                '@.a.stddev() == 0.5', '@.a.first() == 2', '@.a.last() == 3',
                '@.a.index(-1) == 3', '@.a.index(1.9) == 2',
                '@.a.append(9).sum() == 12', '@.o.keys().length() == 2',
                '@.o.keys() == "x"', '@.o.keys() != "x"', '@.o.keys() > "m"',
                '@.o.keys()', '@.o.keys() anyof ["x"]',
                '@.o.keys() subsetof ["x","y"]', '@.o.keys() noneof ["x"]',
                '@.a anyof [2]', '@.a noneof [2]', '@.a subsetof [1,2,3]',
                '@.n in [1,3.0]', '@.n nin [1,3.0]', '@.s in ["alpha","z"]',
                '@.a sizeof 2', '@.a size 2', '@.a empty true', '@.s empty false',
                '@.o sizeof 2', '@.o empty true', '@.o.keys() sizeof 2',
                'anyof(@.a, [2])', 'subsetof(@.a,[1,2,3])', 'noneof(@.a,[2])',
                'match(@.s,"a.*")', 'search(@.s,"a")', '@.s =~ "a"',
                '!( @.n < 3 )', '!@.f', '@.f', '@.n > $.limit',
                '@.n > $.limit && @.s != ""', '@.n == 1 || @.n == 7',
                '@.missing == null', '@.missing != null', 'count(@.a[*]) == 0',
                'value(@.a[*]) == 2', '@.a[?@ > 1]', '@.a[?@ > $.limit]',
                '@.o.keys().append("new") in [["x","new"]]',
                '@.n.bogus()', 'true', 'false', 'null', '0', '1', '[]', '{}']


def cases(protocol):
    key = 'json:filters'
    encoded = json.dumps(DOCUMENT, ensure_ascii=False, separators=(',', ':'))
    yield 'JSON filter setup', ('JSON.SET', key, '$', encoded)
    for predicate in predicates():
        path = '$.rows[?' + predicate + '].n'
        yield 'JSON expression filter read', ('JSON.GET', key, path)
        yield 'JSON expression filter RESP', ('JSON.RESP', key, path)
    for predicate in ('@.n + 1 >= 4', '@.a anyof [2]', '@.o.keys().length() == 2',
                      '!@.f', '@.n > $.limit', '@.a[?@ > 1]'):
        yield 'JSON filter mutation setup', ('JSON.SET', key, '$', encoded)
        path = '$.rows[?' + predicate + '].n'
        yield 'JSON filter mutation', ('JSON.NUMINCRBY', key, path, 10)
        yield 'JSON filter mutation contents', ('JSON.GET', key)

