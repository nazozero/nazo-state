"""JSON input formats, numeric array representations, and ordinary command paths."""
import math
import random
import struct


def bson_document(*items):
    data = b''.join(bytes([tag]) + name.encode() + b'\0' + value
                    for tag, name, value in items) + b'\0'
    return struct.pack('<i', len(data) + 4) + data


def bson_string(value):
    data = value.encode() + b'\0'
    return struct.pack('<i', len(data)) + data


def bson_inputs():
    doc, string = bson_document, bson_string
    return [
        ('empty', doc()), ('null', doc((10, 'a', b''))),
        ('integer', doc((16, 'a', struct.pack('<i', 7)))),
        ('negative integer', doc((16, 'a', struct.pack('<i', -1)))),
        ('double', doc((1, 'a', struct.pack('<d', 2.0)))),
        ('i64', doc((18, 'a', struct.pack('<q', 72)))),
        ('string', doc((2, 'a', string('some text')))),
        ('bool', doc((8, 'a', b'\1'))),
        ('object', doc((3, 'a', doc((16, 'x', struct.pack('<i', 7)))))),
        ('array', doc((4, 'a', doc((16, '0', struct.pack('<i', 7)),
                                  (16, '1', struct.pack('<i', 12)))))),
        ('first field', doc((16, 'a', struct.pack('<i', 7)), (2, 'b', string('ignored')))),
        ('binary', doc((5, 'a', struct.pack('<i', 4) + b'\0abcd'))),
        ('undefined', doc((6, 'a', b''))),
        ('objectid', doc((7, 'a', b'abcdefghijkl'))),
        ('datetime', doc((9, 'a', struct.pack('<q', 64)))),
        ('regex', doc((11, 'a', b'abc\0im\0'))),
        ('javascript', doc((13, 'a', string('x')))),
        ('symbol', doc((14, 'a', string('x')))),
        ('timestamp', doc((17, 'a', struct.pack('<II', 3, 4)))),
        ('maxkey', doc((127, 'a', b''))),
        ('invalid UTF8', b'\xff'), ('short', b'ab'), ('small', b'\x04\0\0\0'),
        ('missing data', b'\x0c\0\0\0\x10x\0'), ('trailing', doc() + b'ignored'),
    ]


def floats(samples=256):
    yield from (-0.0, 1e-7, 1e-6, 1e-5, 1e15, 1e16, 1e17, 1e30, 1e100, 1e308,
                5e-324, 2.2250738585072014e-308, 0.30000000000000004,
                9.576147187782598e-197)
    rng = random.Random(8122026)
    for index in range(samples):
        bits = 64 if index % 2 else 32
        value = struct.unpack('<d' if bits == 64 else '<f',
                              rng.getrandbits(bits).to_bytes(bits // 8, 'little'))[0]
        if math.isfinite(value):
            yield value


def cases(protocol):
    key = 'json:typed'
    payloads = ('[0.3,0.1,0.7,1.0,2.5,100.0]',
                '[0.3333333333333333,1.0001,-0.00000001,65504.0]',
                '{"array":[0.1,0.3,1.0],"integer":[1,2,3],"nested":[[0.1,0.2]]}')
    queries = [('JSON.GET', key), ('JSON.GET', key, '$'),
               ('JSON.GET', key, '$[0]'), ('JSON.GET', key, '$[*]'),
               ('JSON.GET', key, '$.array'), ('JSON.GET', key, '$.array[0]'),
               ('JSON.TYPE', key, '$[*]'), ('JSON.RESP', key, '$'),
               ('JSON.GET', key, 'INDENT', ' ', 'NEWLINE', '\n', 'SPACE', ' ', '$')]
    if protocol == 3:
        queries.append(('JSON.GET', key, 'FORMAT', 'EXPAND', '$'))
    for hint in ('default', 'FP64', 'FP32', 'FP16', 'BF16'):
        options = [] if hint == 'default' else ['FPHA', hint]
        for payload in payloads:
            yield 'typed JSON setup', ('DEL', key)
            yield 'typed JSON setup', ('JSON.SET', key, '$', payload, *options)
            for command in queries:
                yield 'typed JSON selected precision', command
    for hint in ('FP16', 'BF16', 'FP32'):
        yield 'typed JSON range rejection', ('JSON.SET', key, '$', '[0.1,1e100]', 'FPHA', hint)
        yield 'typed JSON range rejection keeps value', ('JSON.GET', key)

    transitions = [
        ('JSON.NUMINCRBY', '$[0]', '0.0001'), ('JSON.NUMINCRBY', '$[0]', '70000.0'),
        ('JSON.NUMINCRBY', '$[0]', '0.0'), ('JSON.NUMINCRBY', '$[0]', '300'),
        ('JSON.NUMMULTBY', '$[0]', '1e10'), ('JSON.NUMPOWBY', '$[0]', '2.0'),
        ('JSON.SET', '$[0]', '2.5'), ('JSON.SET', '$[0]', '2'),
        ('JSON.ARRAPPEND', '$', '2.5'), ('JSON.ARRAPPEND', '$', '0.3'),
        ('JSON.ARRAPPEND', '$', '2'), ('JSON.ARRINSERT', '$', 1, '0.3'),
        ('JSON.ARRPOP', '$', '0'), ('JSON.ARRTRIM', '$', 1, 4),
        ('JSON.CLEAR', '$[0]'), ('JSON.CLEAR', '$'),
        ('JSON.MERGE', '$[0]', '5'), ('JSON.DEL', '$[0]'),
    ]
    for hint, payload in [('default', '[1.5,2.5]'), ('default', '[1,2]'),
                          ('default', '[1.5]'), ('FP16', '[0.3,0.1]'),
                          ('FP32', '[0.3,0.1]'), ('BF16', '[0.3,0.1]')]:
        options = [] if hint == 'default' else ['FPHA', hint]
        for command, *args in transitions:
            yield 'typed JSON transition setup', ('JSON.SET', key, '$', payload, *options)
            yield 'typed JSON transition', (command, key, *args)
            yield 'typed JSON transition root', ('JSON.GET', key)
            yield 'typed JSON transition scalar', ('JSON.GET', key, '$[*]')

    for index, value in enumerate(floats()):
        yield 'JSON numeric input', ('JSON.SET', key, '$', repr(value))
        yield 'JSON numeric spelling', ('JSON.GET', key)
        yield 'JSON numeric repeated parsing', ('JSON.GET', key, '$')
        yield 'JSON numeric RESP spelling', ('JSON.RESP', key, '$')
        if index % 17 == 0:
            yield 'JSON formatted numeric spelling', ('JSON.GET', key, 'INDENT', ' ', '$')
            yield 'JSON arithmetic numeric spelling', ('JSON.NUMINCRBY', key, '$', '0.0')
            yield 'JSON arithmetic retained precision', ('JSON.GET', key, '$')

    for _, raw in bson_inputs():
        for hint in ('default', 'FP16'):
            options = [] if hint == 'default' else ['FPHA', hint]
            yield 'BSON JSON setup', ('JSON.SET', key, '$', '{"retained":true}')
            yield 'BSON JSON first field', ('JSON.SET', key, '$', raw, 'FORMAT', 'BSON', *options)
            yield 'BSON JSON result', ('JSON.GET', key)
    merge = bson_document((3, 'first', bson_document((16, 'merged', struct.pack('<i', 7)))))
    yield 'BSON JSON merge setup', ('JSON.SET', key, '$', '{"retained":true}')
    yield 'BSON JSON merge', ('JSON.MERGE', key, '$', merge, 'FORMAT', 'BSON')
    yield 'BSON JSON binary merge', ('JSON.MERGE', key, '$', bson_document((16, 'n', struct.pack('<i', -1))), 'FORMAT', 'BSON')
    yield 'BSON JSON merge result', ('JSON.GET', key)
    for command in ('JSON.SET', 'JSON.MERGE'):
        for options in [('FORMAT', 'STRING'), ('FORMAT', 'JSON'), ('FORMAT', 'json'),
                        ('FORMAT',), ('FORMAT', 'unknown'), ('FORMAT', 'BSON', 'FORMAT', 'JSON'),
                        ('FORMAT', 'JSON', 'FORMAT', 'BSON'), (b'\xff',), ('FORMAT', b'\xff')]:
            yield 'JSON format options', (command, key, '$', '{"value":1}', *options)
        yield 'JSON invalid input encoding', (command, key, '$', b'"\xff"', 'FORMAT', 'JSON')
    for options in [('FPHA', 'fp16'), ('fpha', 'bF16'), ('FPHA', 'FP32', 'FPHA', 'FP16'),
                    ('FPHA',), ('FPHA', 'invalid'), ('NX', 'XX'), ('NX', 'NX')]:
        yield 'JSON float hint options', ('JSON.SET', key, '$', '[0.3]', *options)

    nested = '{"a/b":[[0.3,0.1],[0.7,0.2]],"keep":[0.1],"tail":0}'
    operations = [
        ('JSON.SET', key, '$', nested, 'FPHA', 'FP16'),
        ('JSON.DEL', key, "$['a/b'][0]"),
        ('JSON.ARRINSERT', key, "$['a/b']", 0, '[1.5,2.5]'),
        ('JSON.MSET', key, '$.tail', '4', key, '$.keep[0]', '1.5'),
        ('JSON.MSET', key, '$.tail', '5', key, '$.keep[99]', '6'),
        ('JSON.ARRPOP', key, "$['a/b']", 0),
        ('JSON.ARRAPPEND', key, "$['a/b']", '[2.5,3.5]'),
        ('JSON.ARRTRIM', key, "$['a/b']", 1, 1),
        ('JSON.NUMINCRBY', key, "$['a/b'][0][0]", '0.0001'),
    ]
    for command in operations:
        yield 'typed JSON nested metadata mutation', command
        yield 'typed JSON nested metadata root', ('JSON.GET', key)
        yield 'typed JSON nested metadata element', ('JSON.GET', key, "$['a/b'][0][0]")

    yield 'typed JSON transfer setup', ('JSON.SET', key, '$', '[0.3,0.1]', 'FPHA', 'FP16')
    for command in [('DEL', key + ':copy', key + ':renamed'),
                    ('COPY', key, key + ':copy'), ('RENAME', key + ':copy', key + ':renamed'),
                    ('JSON.GET', key + ':renamed', '$[0]'),
                    ('JSON.MGET', key, key + ':renamed', '$[0]'),
                    ('MULTI',), ('JSON.NUMINCRBY', key, '$[0]', '0.0001'),
                    ('JSON.GET', key, '$[0]'), ('JSON.ARRAPPEND', key, '$', '0.3'), ('EXEC',),
                    ('JSON.GET', key), ('JSON.GET', key, '$[*]')]:
        yield 'typed JSON transfer and transaction', command
    yield 'typed JSON storage', ('JSON.SET', key, '$', '[0.3,0.1]', 'FPHA', 'FP16')
    yield 'typed JSON retained precision', ('JSON.GET', key, '$[0]')
    for value in ('1', '"a"', '[1,"a"]'):
        for command, operand in [('JSON.NUMINCRBY', 'bad'), ('JSON.NUMINCRBY', '"a"'),
                                 ('JSON.NUMINCRBY', 'true'), ('JSON.STRAPPEND', 'bad'),
                                 ('JSON.STRAPPEND', '3')]:
            yield 'JSON deferred operand setup', ('JSON.SET', key, '$', value)
            yield 'JSON deferred operand validation', (command, key, '$', operand)
    yield 'JSON ignored optional index setup', ('JSON.SET', key, '$', '[1,2]')
    yield 'JSON ignored optional index', ('JSON.ARRPOP', key, '$', 'bad')
    yield 'JSON ignored optional index root', ('JSON.GET', key)
    yield 'JSON required append operand', ('JSON.ARRAPPEND', key, '$')
    yield 'JSON append extra args setup', ('JSON.SET', key, '$', '"a"')
    yield 'JSON append extra args', ('JSON.STRAPPEND', key, '$', '"b"', 'ignored')
    yield 'JSON append extra args root', ('JSON.GET', key)
