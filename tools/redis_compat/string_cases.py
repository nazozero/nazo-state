"""Extended-precision increments, bounded counters, LCS, and atomic database flushes."""
import random


def cases(version):
    key, other, wrong = (f'p{version}:string:{name}' for name in ('a', 'b', 'wrong'))
    label = 'extended precision and bounded increments'
    yield label, ['DEL', key, other, wrong]
    yield label, ['LPUSH', wrong, 'not a string']
    for initial, amount in (
        ('1.1', '2.2'), ('0.1', '0.2'), ('9007199254740992', '1'),
        ('9223372036854775807', '1'), ('1e40', '-1e40'), ('-0', '-0.0'),
        ('0', '1e-17'), ('0', '1e-18'), ('1', '.5'), ('1', '+0.5'),
        ('0x1.8p0', '0x1p-1'), ('1e4932', '1e4932'), ('0', '1e4932'),
        ('1e-4950', '1e-4950'), ('1e-5000', '1'), ('nan', '1'),
        ('inf', '1'), ('-inf', 'inf'), ('1', 'inf'), ('invalid', 'invalid'),
        ('1 ', '0'), (' 1', '0'), ('1\x00tail', '1'), ('0', '1.2e'),
        ('0', '1e+'), ('0', '1e-'), ('0', '0x1.8'), ('0', '0X1.8P1'), ('0', '0x1p'),
    ):
        for command in (['SET', key, initial], ['INCRBYFLOAT', key, amount], ['GET', key],
                        ['HSET', other, 'n', initial], ['HINCRBYFLOAT', other, 'n', amount], ['HGET', other, 'n']):
            yield label, command
    randomizer = random.Random(81200)
    for _ in range(32):
        first = f'{randomizer.randrange(-10**18, 10**18)}e{randomizer.randrange(-20, 20)}'
        second = f'{randomizer.randrange(-10**18, 10**18)}e{randomizer.randrange(-20, 20)}'
        yield label, ['SET', key, first]
        yield label, ['INCRBYFLOAT', key, second]
    for initial, tail in (
        (None, []), ('10', []), ('10', ['BYINT', -4]), ('10', ['BYINT', 0]),
        ('10', ['UBOUND', 10]), ('10', ['UBOUND', 10, 'SATURATE']),
        ('10', ['LBOUND', 20]), ('10', ['LBOUND', 20, 'SATURATE']),
        ('10', ['LBOUND', -20, 'UBOUND', -10, 'SATURATE']),
        ('9223372036854775807', []), ('9223372036854775807', ['SATURATE']),
        ('-9223372036854775808', ['BYINT', -1]), ('-9223372036854775808', ['BYINT', -1, 'SATURATE']),
        ('-9223372036854775808', ['LBOUND', '9223372036854775807', 'SATURATE']),
        ('10', ['BYFLOAT', '.5']), ('1.1', ['BYFLOAT', '2.2']),
        ('100.5', ['BYFLOAT', '100', 'UBOUND', '200.1', 'SATURATE']),
        ('100.5', ['BYFLOAT', '100', 'UBOUND', '200.1']),
        ('-100.5', ['BYFLOAT', '-100', 'LBOUND', '-200.1', 'SATURATE']),
        ('1e4932', ['BYFLOAT', '1e4932']), ('1e4932', ['BYFLOAT', '1e4932', 'SATURATE']),
        ('-1e4932', ['BYFLOAT', '1', 'LBOUND', '1e4932', 'SATURATE']),
        ('inf', ['BYFLOAT', 1]), ('-inf', ['BYFLOAT', 1]), ('1.5', []),
        ('bad', ['BYFLOAT', 1]), ('1', ['BYFLOAT', 'inf']), ('1', ['BYFLOAT', 'NaN']),
        ('1', ['BYINT', '1.1']), ('1', ['BYINT', '01']), ('1', ['BYFLOAT', 1, 'BYINT', 1]),
        ('1', ['LBOUND', 2, 'UBOUND', 1]), ('1', ['LBOUND', 'bad', 'BYFLOAT', 1]),
        ('1', ['UBOUND', 'bad']), ('1', ['ENX']), ('1', ['ENX', 'PERSIST']),
        ('1', ['EX', 0]), ('1', ['PX', -1]), ('1', ['PXAT', 1]),
        ('1', ['EX', 'bad']), ('1', ['EX', 1, 'EX', 2]),
        ('1', ['LBOUND', 0, 'LBOUND', 1]), ('1', ['SATURATE', 'SATURATE']),
        ('1', ['BYINT']), ('1', ['BAD']),
    ):
        yield label, ['DEL', key]
        if initial is not None:
            yield label, ['SET', key, initial, 'PXAT', 4102444800000]
        yield label, ['INCREX', key, *tail]
        yield label, ['GET', key]
        yield label, ['PEXPIRETIME', key]
    for command in (
        ['INCRBYFLOAT', wrong, 'invalid'], ['INCREX', wrong], ['INCREX', wrong, 'BYFLOAT', 'bad'],
        ['SET', key, 1, 'PXAT', 4102444800000], ['INCREX', key, 'PXAT', 4202444800000, 'ENX'],
        ['PEXPIRETIME', key], ['INCREX', key, 'PERSIST'], ['PEXPIRETIME', key],
        ['INCREX', key, 'ENX', 'PXAT', 4102444800000], ['PEXPIRETIME', key],
        ['WATCH', key], ['INCREX', key, 'BYINT', 0], ['MULTI'], ['PING'], ['EXEC'],
        ['WATCH', key], ['INCREX', key, 'UBOUND', -1], ['MULTI'], ['PING'], ['EXEC'],
        ['DEL', key], ['WATCH', key], ['INCREX', key, 'PXAT', 1], ['MULTI'], ['PING'], ['EXEC'],
        ['MULTI'], ['INCREX', key], ['INCREX', key, 'BYFLOAT', '.5'], ['GET', key], ['EXEC'],
        ['EVAL', "return redis.call('INCREX',KEYS[1],'BYFLOAT','2.2')", 1, key],
        ['DEL', key, other, wrong],
    ):
        yield label, command

    label = 'binary longest common subsequence'
    for first, second in (('ohmytext', 'mynewtext'), ('abcbdab', 'bdcaba'), ('', 'a'),
                          ('same', 'same'), (b'a\x00bc\xffd', b'\x00ab\xffd'), ('abc', 'xyz')):
        yield label, ['MSET', key, first, other, second]
        for tail in ([], ['LEN'], ['IDX'], ['IDX', 'WITHMATCHLEN'],
                     ['IDX', 'MINMATCHLEN', 2], ['WITHMATCHLEN'], ['MINMATCHLEN', -3],
                     ['IDX', 'MINMATCHLEN', 99], ['LEN', 'IDX'], ['LEN', 'LEN'],
                     ['MINMATCHLEN', '01'], ['MINMATCHLEN'], ['BAD']):
            yield label, ['LCS', key, other, *tail]
    for command in (
        ['DEL', key], ['LCS', key, other, 'IDX'], ['LPUSH', key, 'wrong'],
        ['LCS', key, other, 'BAD'], ['DEL', key], ['MULTI'],
        ['MSET', key, 'abc', other, 'axc'], ['LCS', key, other, 'IDX', 'WITHMATCHLEN'], ['EXEC'],
        ['SET', key, 'z'*12000], ['SET', other, 'z'*12000], ['LCS', key, other, 'LEN'],
        ['SET', key, b'a\x00b\xffc'], ['SUBSTR', key, -4, -1], ['SUBSTR', key, -99, -90],
        ['SUBSTR', key, 'bad', 3], ['DEL', key, other],
    ):
        yield label, command

    label = 'atomic database flush and transaction visibility'
    for command in (
        ['SELECT', 0], ['FLUSHALL'], ['SET', key, 'zero'], ['SELECT', 1], ['SET', key, 'one'],
        ['FLUSHDB', 'ASYNC'], ['GET', key], ['SELECT', 0], ['GET', key],
        ['WATCH', key], ['FLUSHDB', 'SYNC'], ['MULTI'], ['PING'], ['EXEC'],
        ['WATCH', key], ['FLUSHDB'], ['MULTI'], ['PING'], ['EXEC'],
        ['MULTI'], ['SET', key, 'before'], ['SELECT', 1], ['SET', key, 'other'],
        ['FLUSHDB'], ['GET', key], ['SELECT', 0], ['GET', key], ['FLUSHALL'],
        ['GET', key], ['SET', other, 'after'], ['GET', other], ['EXEC'], ['GET', other],
        ['EVAL', "redis.call('SET',KEYS[1],'lua');redis.call('FLUSHDB');return redis.call('GET',KEYS[1])", 1, key],
        ['FLUSHDB', 'BAD'], ['FLUSHALL', 'SYNC', 'EXTRA'], ['SELECT', 0], ['FLUSHALL'],
    ):
        yield label, command
