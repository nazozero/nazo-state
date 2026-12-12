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


    mixed = [1, 1.0, 2, -0.0, [1], [1.0], [1, 2], [], {'x': 1}, {'x': 1.0}, {},
             True, False, None, 'é', '', 'alpha']
    document = {'items': mixed, 'root': 1.0, 'nested': {'x': [{'n': 1}, {'n': 3}], 'y': {'n': 7}}}
    yield 'JSON filter comparison setup', ('JSON.SET', key, '$', json.dumps(document, ensure_ascii=False))
    for operator in ('==', '!=', '<', '<=', '>', '>=', 'in', 'nin', 'subsetof', 'anyof', 'noneof', 'sizeof', 'empty'):
        for right in ('1', '1.0', '[1]', '[[1]]', '[1.0]', '{"x":1}', '{"x":1.0}', '[]', 'true', 'false', 'null', '"é"'):
            query = '$.items[?@ ' + operator + ' ' + right + ']'
            yield 'JSON filter mixed comparison', ('JSON.GET', key, query)
    for query in ['$.items[?@ == $.root]', '$.items[?@ != $.root]',
                  '$.items[ ? @ == $.root ]', '$..[?@.n >= 3]', '$..[?@ > 2]',
                  '$.nested.x[?(@.n == 1 || @.n == 3) && !(@.n > 1)]',
                  '$.nested.x[?@.n == 1 || @.n == 3 && @.n == 7]',
                  '$.nested.x[?!(@.n == 1 && @.n == 3)]',
                  '$.items[?count(@[*]) > 1]', '$.items[?@.keys() == "x"]']:
        yield 'JSON filter context and order', ('JSON.GET', key, query)
    for hint in ('FP16', 'BF16', 'FP32', 'FP64'):
        yield 'JSON filter precision setup', ('JSON.SET', key, '$', '{"limit":0.3,"rows":[{"n":1,"a":[0.3,0.1]},{"n":2,"a":[0.1,0.3]}]}', 'FPHA', hint)
        for predicate in ('@.a.first() > $.limit', '@.a.append(0).first() > $.limit',
                          '@.a.value() == [0.3,0.1]', '@.a.append(@.a).last() == [0.3,0.1]',
                          '@.a.append(@.a).last() == [0.300048828125,0.0999755859375]'):
            yield 'JSON filter precision read', ('JSON.GET', key, '$.rows[?' + predicate + '].n')
        yield 'JSON filter precision set', ('JSON.SET', key, '$.rows[?@.a.first() > $.limit].n', '9')
        yield 'JSON filter precision contents', ('JSON.GET', key)
    for source, query in [('[1,2,3,4,5]', '$[?@ > 2]'), ('{"x":1,"y":3}', '$.*[?@ > 0]'),
                          ('[1,2,3]', '$[?@ > 0]'), ('{"x":1}', '$.x')]:
        yield 'JSON filter deletion setup', ('JSON.SET', key, '$', source)
        yield 'JSON filter deletion order', ('JSON.DEL', key, query)
        yield 'JSON filter deletion retained root', ('JSON.GET', key)
    yield 'JSON filter synthesized category setup', ('JSON.SET', key, '$', '{"n":1,"s":"x","v":[{"a":[1,2],"o":{"x":1}},{"a":[1.0,2.0],"o":{"x":1}},{"a":[false],"o":{}},{"a":[],"o":{}}]}')
    for left in ('@.a.append(0).first()', '@.a.append(0).first() + 0', 'value(@.a.append(0))',
                 '@.o.keys()', '@.o.keys().first()', '@.a[*]'):
        for operator, right in [('==', '1'), ('==', '1.0'), ('==', '$.n'), ('==', '"x"'), ('==', '$.s'),
                                ('>', '0'), ('in', '[1.0,"x",false]'), ('nin', '[1.0,"x",false]')]:
            yield 'JSON filter synthesized category', ('JSON.GET', key, '$.v[?' + left + ' ' + operator + ' ' + right + '].a')
    yield 'JSON filter physical equality setup', ('JSON.SET', key, '$', '{"n":1.0,"obj":{"x":1},"other":{"x":1.0},"rows":[{"a":[1],"b":[1.0]}]}')
    for predicate in ('@.a == @.b', '@.a[0] == @.b[0]', '$.obj == $.other', '@.a[0] == $.n'):
        yield 'JSON filter physical equality', ('JSON.GET', key, '$.rows[?' + predicate + ']')
    key = 'json:filters:scope'
    label = 'JSON filter scoped command'
    yield label, ('JSON.SET', key, '$', encoded)
    yield label, ('MULTI',)
    yield label, ('JSON.NUMINCRBY', key, '$.rows[?@.n + 1 >= 4].n', 2)
    yield label, ('JSON.GET', key, '$.rows[?@.a anyof [2]].n')
    yield label, ('EXEC',)
    yield label, ('EVAL', "return redis.call('JSON.GET',KEYS[1],ARGV[1])", 1, key, '$.rows[?@.n > $.limit].n')


if __name__ == '__main__':
    from json_projection import main
    main(cases, recovery_queries=[('JSON filter recovery', ('JSON.GET', 'json:filters:scope', '$.rows[?@.n > $.limit].n'))])
