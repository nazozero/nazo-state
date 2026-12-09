"""Computed JSON paths: arithmetic, functions, result lists and read-only boundaries."""
import json


DOCUMENT = dict(a=2, b=4, n=-5, f=-2.25, big=1e308,
                arr=[1, 2, 3], nums=[3, 1, 2], matrix=[[1, 2], [3]],
                s='héllo', empty=[], obj={'id': 1, 'name': 'a'},
                nested=[{'x': 1, 'y': 2}, 5, {'z': 3}],
                mixed=[1, 'x'], zero={}, **{'a+1': 7, '$a': 11})


def expressions():
    yield from ['$.a + 1', '$.a * $.b', '$.a - $.b', '($.a + $.b) / 2',
                '-$.a', '+ $.a', '$.a + $.b * 2', '$.b % $.a', '$.a / 0',
                '$.a % 0', '$.s * 2', '$.missing + 1', '$.big * $.big',
                'a + 1', '.a + 1', '$.a+1', '$a', '($.a)', '(($.a))',
                '($..x)', '$.missing.length()', '$.a.bogus()', '$.a.length()',
                '$.s.min()', 'length ( $.s )', 'concat("a", $.s)',
                'concat("a", 1)', 'concat()', 'length($.arr, 4)',
                '$.arr.index(1.9)', '$.arr.index(-1)', '$.arr.index(9)',
                '$.arr.index("bad")', '$.matrix.first().length()',
                '$.arr.first().length()', '$.arr.first().count()',
                '$.obj.keys().first()', '$.obj.keys().last()',
                '$.obj.keys().index(1)', '$.obj.keys().count()',
                '$.obj.keys().length()', '$.obj.keys().value()',
                '$.obj.keys().sum()', '$.zero.keys().count()',
                '$.nested[*].keys()', '$.nested[*]~', '$~', '$.obj~',
                '$.arr~', '$.missing~', '$.arr.append(9)',
                '$.arr[*].append(9)', '$.missing.append(9)',
                '$.a.append(9)', '$.arr.append($.matrix)',
                '$.arr.append($.obj.keys())', '$.arr.append($.missing)',
                '$.arr.append(9).sum()', '$.arr.append(9).count()',
                '$.obj.keys().append("other")',
                '$.arr.append({"new":[1,2]})', 'abs($.n)',
                'sum($.arr)', 'count($.arr[*])', 'count($.missing)',
                'value($.a)', 'value($.arr[*])', 'value(3)',
                'match($.s, "h.*")', 'search($.s, "él")',
                'match($.s, "[")', 'match(3, "3")',
                'subsetof($.arr, [1,2,3,4])', 'anyof($.arr, [2])',
                'noneof($.arr, [4])', 'noneof(1, [1])',
                '$.arr.subsetof([1,2,3])', '$.arr.anyof([1.0])',
                'subsetof([1],[1.0])', 'subsetof([[1]],[[1.0]])',
                'anyof([[1]],[[1.0]])', 'noneof([[1]],[[1.0]])',
                'subsetof([{"a":1}],[{"a":1.0}])']
    for name in ('length', 'count', 'value', 'ceiling', 'floor', 'abs',
                 'sum', 'min', 'max', 'avg', 'stddev', 'first', 'last', 'keys'):
        for receiver in ('$.arr', '$.empty', '$.f', '$.s', '$.obj', '$.mixed', '$.missing'):
            yield receiver + '.' + name + '()'


def cases(protocol):
    key = 'json:projection'
    encoded = json.dumps(DOCUMENT, ensure_ascii=False, separators=(',', ':'))
    yield 'JSON projection setup', ('DEL', key, key + ':missing', key + ':wrong')
    yield 'JSON projection setup', ('JSON.SET', key, '$', encoded)
    yield 'JSON projection setup', ('SET', key + ':wrong', 'string')
    for path in expressions():
        yield 'JSON computed result', ('JSON.GET', key, path)
        yield 'JSON computed RESP', ('JSON.RESP', key, path)
        yield 'JSON computed MGET', ('JSON.MGET', key, key + ':missing', key + ':wrong', path)
        if protocol == 3:
            yield 'JSON computed expanded result', ('JSON.GET', key, 'FORMAT', 'EXPAND', path)
    for hint in ('default', 'FP16', 'BF16', 'FP32', 'FP64'):
        options = [] if hint == 'default' else ['FPHA', hint]
        yield 'JSON computed precision setup', ('JSON.SET', key, '$', '{"a":[0.3,0.1]}', *options)
        for path in ('$.a.first()', '$.a.sum()', '$.a.append(0)', '$.a.value()',
                     '$.a[0] + 1', '$.a.index(0)', '$.a.append($.a)'):
            yield 'JSON computed typed precision', ('JSON.GET', key, path)
            if protocol == 3:
                yield 'JSON computed expanded precision', ('JSON.GET', key, 'FORMAT', 'EXPAND', path)
    for numbers in ('[-0.0]', '[-0.0,-0.0]', '[0.0,-0.0]', '[-0.0,0.0]',
                    '[1e16,1.0,-1e16]', '[9223372036854775807,1]'):
        yield 'JSON computed numeric edge setup', ('JSON.SET', key, '$', '{"a":' + numbers + '}')
        for function in ('sum', 'avg', 'min', 'max', 'stddev'):
            yield 'JSON computed numeric edge', ('JSON.GET', key, '$.a.' + function + '()')
    yield 'JSON projection setup', ('JSON.SET', key, '$', encoded)
    for path in ('$.a + 1', 'a + 1', '$.obj~', '$.arr.first()'):
        for command, suffix in [('JSON.TYPE', []), ('JSON.OBJLEN', []), ('JSON.STRLEN', []),
                                ('JSON.ARRLEN', []), ('JSON.OBJKEYS', []), ('JSON.CLEAR', []),
                                ('JSON.DEL', []), ('JSON.SET', ['1']), ('JSON.MERGE', ['1']),
                                ('JSON.NUMINCRBY', ['1']), ('JSON.ARRAPPEND', ['1']),
                                ('JSON.STRAPPEND', ['"x"']), ('JSON.ARRPOP', [])]:
            yield 'JSON projection addressability', (command, key, path, *suffix)
    yield 'JSON projection did not mutate source', ('JSON.GET', key)
    for path in ('$.a +', '$.a *', '$.obj~~', '$.obj~.x', '$.obj~.length()',
                 '$.obj.keys()~', '$.obj.keys().x', 'length($.a + 1)',
                 '($.a', '$.arr.index(', '$.arr.index(1,)', 'foo('):
        yield 'JSON projection syntax', ('JSON.GET', key, path)
        yield 'JSON projection missing key', ('JSON.GET', key + ':missing', path)
    for command in [('MULTI',), ('JSON.GET', key, '$.arr.sum()'),
                    ('JSON.NUMINCRBY', key, '$.arr[0]', 5),
                    ('JSON.GET', key, '$.arr.sum()'), ('EXEC',),
                    ('EVAL', "return redis.call('JSON.GET',KEYS[1],'$.arr.sum()')", 1, key)]:
        yield 'JSON projection scoped read', command
