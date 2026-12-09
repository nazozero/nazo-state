"""Collection SORT, external weights, hash dereferences and atomic STORE."""


def cases(version):
    prefix = f'p{version}:sort:'
    source, target, missing, wrong = (prefix + name for name in ('source', 'target', 'missing', 'wrong'))
    label = 'collection sort and dynamic-key storage'
    def row(command):
        return label, command
    for command in (['DEL', source, target, missing, wrong], ['SET', wrong, 'wrong']):
        yield row(command)
    for key in (missing, wrong):
        for options in ([], ['ALPHA'], ['BY', 'nosort'], ['LIMIT', 1], ['LIMIT', 'bad', 1],
                        ['STORE', target], ['BAD'], ['BY'], ['GET'], ['ASC', 'DESC', 'ASC']):
            for verb in ('SORT', 'SORT_RO'):
                yield row([verb, key, *options])
    for kind in ('list', 'set', 'zset'):
        yield row(['DEL', source, target])
        values = ['10', '-2', '2', '0', '2.0', '+2', '01', '1', '-0', '1e2']
        command = {'list': ['RPUSH', source, *values], 'set': ['SADD', source, *values],
                   'zset': ['ZADD', source, *[value for pair in enumerate(values) for value in pair]]}[kind]
        yield row(command)
        for options in ([], ['DESC'], ['ALPHA'], ['ALPHA', 'DESC'], ['LIMIT', 1, 3],
                        ['LIMIT', -1, -2], ['LIMIT', 0, 0], ['LIMIT', 99, 2],
                        ['LIMIT', 2, '9223372036854775807'], ['LIMIT', 0, 2, 'LIMIT', 3, 1],
                        ['GET', '#'], ['BY', '*no-weight*'], ['BY', 'nosort', 'BY', '*no-weight*']):
            for verb in ('SORT', 'SORT_RO'):
                command = [verb, source, *options]
                if kind == 'set' and options == ['BY', 'nosort', 'BY', '*no-weight*']:
                    yield 'collection sort unordered set output', command
                else:
                    yield row(command)
        # Sets have unspecified iteration order for a plain BY constant.
        if kind != 'set':
            for options in (['BY', 'nosort'], ['BY', 'nosort', 'DESC'],
                            ['BY', 'nosort', 'LIMIT', 2, 3], ['BY', 'nosort', 'DESC', 'LIMIT', 2, 3]):
                yield row(['SORT', source, *options])
        yield row(['EVAL', "return redis.call('SORT',KEYS[1],'BY','nosort')", 1, source])
        yield row(['SET', target, 'before', 'PXAT', 4102444800000])
        yield row(['WATCH', target])
        yield row(['SORT', source, 'BY', 'nosort', 'STORE', target])
        yield row(['MULTI'])
        yield row(['PING'])
        yield row(['EXEC'])
        yield row(['LRANGE', target, 0, -1])
        yield row(['PEXPIRETIME', target])
        yield row(['SORT', source, 'LIMIT', 0, 0, 'STORE', target])
        yield row(['EXISTS', target])
    yield row(['DEL', source])
    yield row(['RPUSH', source, 'c', 'a', 'b', 'missing'])
    for member, weight in (('a', '20'), ('b', '-2'), ('c', '1')):
        yield row(['SET', prefix + 'weight:' + member, weight])
        yield row(['HSET', prefix + 'hash:' + member, 'weight', weight, 'text', 'value-' + member])
    for options in (
        ['BY', prefix + 'weight:*'], ['BY', prefix + 'weight:*', 'DESC'],
        ['BY', prefix + 'hash:*->weight'], ['BY', prefix + 'hash:*->weight', 'ALPHA'],
        ['BY', prefix + 'weight:*', 'GET', '#', 'GET', prefix + 'hash:*->text'],
        ['BY', prefix + 'hash:*->weight', 'GET', prefix + 'weight:*'],
        ['BY', 'nosort', 'GET', prefix + 'hash:*->text', 'GET', 'constant'],
        ['BY', 'nosort', 'GET', '#\x00ignored'], ['BY', 'nosort', 'GET', '*\x00suffix'],
    ):
        yield row(['SORT', source, *options])
        yield row(['SORT', source, *options, 'STORE', target])
        yield row(['LRANGE', target, 0, -1])
    yield row(['SET', prefix + 'weight:b', 'invalid'])
    yield row(['SET', target, 'must survive', 'PXAT', 4102444800000])
    yield row(['SORT', source, 'BY', prefix + 'weight:*', 'STORE', target])
    yield row(['GET', target])
    yield row(['PEXPIRETIME', target])
    for value in ('nan', 'NaN', 'inf', '-inf', '1e309', '1e-325', '5e-324',
                  '1e-342', '1e-343', '9e308', '90e307', '9.0e308',
                  '1000000000000000000e-342', '10000000000000000000e-343',
                  '00001e-325', '0e-999999999999999999999999', '-1e-325',
                  '1.2e', '0x1.8p1', '0x1.8', '0X1.8P1', '1 ', ' 1', '1\x00tail', ''):
        yield row(['DEL', source])
        yield row(['RPUSH', source, value, '2', '1'])
        yield row(['SORT', source])
        yield row(['SORT', source, 'ALPHA'])
    for command in (
        ['DEL', source, target], ['RPUSH', source, b'a\x00z', b'a\x00a', b'b', b'a'],
        ['SORT', source, 'ALPHA'], ['SORT', source, 'ALPHA', 'STORE', target],
        ['LRANGE', target, 0, -1], ['DEL', source], ['RPUSH', source, 3, 1, 2],
        ['MULTI'], ['SORT', source, 'STORE', source], ['LRANGE', source, 0, -1], ['EXEC'],
        ['EVAL', "return redis.call('SORT',KEYS[1],'DESC','STORE',KEYS[1])", 1, source],
        ['LRANGE', source, 0, -1],
        ['EVAL_RO', "return redis.call('SORT_RO',KEYS[1])", 1, source],
        ['DEL', source, target, wrong],
    ):
        yield row(command)
