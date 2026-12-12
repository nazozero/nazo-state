"""Deterministic database exchange and RESTORE-ASKING behavior probes."""

FUTURE = 4102444800000
# Redis RDB string object, version 17, explicitly omitted checksum (valid Redis
# DUMP footer). The same bytes reach both servers; no candidate DUMP encoding is
# treated as an oracle for the candidate's own decoder.
PAYLOAD = b'\x00\x03new\x11\x00' + bytes(8)


def key(protocol, name):
    return f'dbswap{protocol}/{name}'.encode()


def seed(protocol, database):
    k = lambda name: key(protocol, name)
    value = str(database)
    yield ('SELECT', database)
    yield ('DEL', *(k(name) for name in ('str', 'list', 'hash', 'set', 'zset', 'array',
                                       'stream', 'vector', 'json', 'suggest', 'bloom',
                                       'source', 'compact')),
           b'\xff' + k('binary'), b'\xff' + bytes(8) + k('escaped'))
    yield ('SET', k('str'), b'\x00' + value.encode() + b'\xff', 'PXAT', FUTURE + database)
    yield ('SET', b'\xff' + k('binary'), value)
    yield ('SET', b'\xff' + bytes(8) + k('escaped'), 'literal-prefix-' + value)
    yield ('RPUSH', k('list'), value, 'tail')
    yield ('HSET', k('hash'), 'one', value, 'two', 'persistent')
    yield ('HPEXPIREAT', k('hash'), FUTURE + database, 'FIELDS', 1, 'one')
    yield ('SADD', k('set'), value, 'persistent')
    yield ('SPEXPIREAT', k('set'), FUTURE + database, 'MEMBERS', 1, value)
    yield ('ZADD', k('zset'), database, 'member')
    yield ('ARSET', k('array'), 2, value, 'next')
    yield ('ARSEEK', k('array'), 2)
    # The IDMP retention clock is the entry ID. Future IDs isolate database
    # movement from Redis's independent cron-based cleanup of old IDMP records.
    yield ('XADD', k('stream'), f'{FUTURE}-0', 'field', value)
    yield ('XADD', k('stream'), f'{FUTURE}-1', 'field', 'second')
    yield ('XGROUP', 'CREATE', k('stream'), 'group', 0)
    yield ('XREADGROUP', 'GROUP', 'group', 'consumer', 'COUNT', 1,
           'STREAMS', k('stream'), '>')
    yield ('XCFGSET', k('stream'), 'IDMP-DURATION', 600, 'IDMP-MAXSIZE', 8)
    yield ('XIDMPRECORD', k('stream'), 'producer', 'chosen', f'{FUTURE}-0')
    yield ('VADD', k('vector'), 'VALUES', 2, 1, 0, value, 'NOQUANT',
           'SETATTR', '{"database":' + value + '}')
    yield ('JSON.SET', k('json'), '$', '{"database":' + value + '}')
    yield ('FT.SUGADD', k('suggest'), 'word-' + value, database,
           'PAYLOAD', 'payload-' + value)
    yield ('BF.ADD', k('bloom'), value)
    yield ('TS.CREATE', k('source'), 'LABELS', 'database', value)
    yield ('TS.CREATE', k('compact'))
    yield ('TS.CREATERULE', k('source'), k('compact'), 'AGGREGATION', 'sum', 10)
    yield ('TS.ADD', k('source'), 1, database)
    yield ('TS.ADD', k('source'), 11, database + 1)


def snapshot(protocol):
    k = lambda name: key(protocol, name)
    yield ('GET', k('str'))
    yield ('PEXPIRETIME', k('str'))
    yield ('GET', b'\xff' + k('binary'))
    yield ('GET', b'\xff' + bytes(8) + k('escaped'))
    yield ('LRANGE', k('list'), 0, -1)
    yield ('HMGET', k('hash'), 'one', 'two')
    yield ('HPEXPIRETIME', k('hash'), 'FIELDS', 2, 'one', 'two')
    yield ('SMISMEMBER', k('set'), '2', '3', 'persistent')
    yield ('SPEXPIRETIME', k('set'), 'MEMBERS', 3, '2', '3', 'persistent')
    yield ('ZRANGE', k('zset'), 0, -1, 'WITHSCORES')
    yield ('ARGETRANGE', k('array'), 0, 4)
    yield ('ARNEXT', k('array'))
    yield ('XRANGE', k('stream'), '-', '+')
    yield ('XPENDING', k('stream'), 'group')
    yield ('XADD', k('stream'), 'IDMP', 'producer', 'chosen', '*', 'field', 'ignored')
    yield ('VCARD', k('vector'))
    yield ('VDIM', k('vector'))
    yield ('VGETATTR', k('vector'), '2')
    yield ('VGETATTR', k('vector'), '3')
    yield ('JSON.GET', k('json'))
    yield ('FT.SUGGET', k('suggest'), 'word', 'WITHSCORES', 'WITHPAYLOADS')
    yield ('BF.MEXISTS', k('bloom'), '2', '3')
    yield ('TS.RANGE', k('source'), '-', '+')
    yield ('TS.RANGE', k('compact'), '-', '+')


def cases(protocol):
    label = 'database exchange values metadata and absolute expiry'
    for arguments in ((), (0,), (0, 1, 2), ('bad', 0), (0, 'bad'),
                      (-1, 0), (0, 16), (2147483648, 0), (0, -2147483649),
                      ('01', 0), (0, '+1'), (-1, 'bad')):
        yield label, ('SWAPDB', *arguments)
    for database in (2, 3):
        for request in seed(protocol, database):
            yield label, request
    yield label, ('SELECT', 4)
    yield label, ('SWAPDB', 2, 3)
    for database in (2, 3):
        yield label, ('SELECT', database)
        for request in snapshot(protocol):
            yield label, request
        # Compaction dependencies must still refer to keys in their new DB.
        yield label, ('TS.ADD', key(protocol, 'source'), 21, 9)
        yield label, ('TS.RANGE', key(protocol, 'compact'), '-', '+')
    yield label, ('SWAPDB', 2, 2)
    yield label, ('SELECT', 2)
    yield label, ('MULTI',)
    yield label, ('SET', key(protocol, 'transaction'), 'before-swap')
    yield label, ('SWAPDB', 2, 3)
    yield label, ('GET', key(protocol, 'transaction'))
    yield label, ('SELECT', 3)
    yield label, ('GET', key(protocol, 'transaction'))
    yield label, ('RESTORE-ASKING', key(protocol, 'restored'), FUTURE, PAYLOAD, 'ABSTTL', 'REPLACE')
    yield label, ('PEXPIRETIME', key(protocol, 'restored'))
    yield label, ('EXEC',)
    yield label, ('GET', key(protocol, 'transaction'))
    yield label, ('GET', key(protocol, 'restored'))
    yield label, ('SELECT', 0)

    label = 'restore variants validation precedence and omitted checksum'
    for verb in ('RESTORE', 'RESTORE-ASKING'):
        target = key(protocol, verb)
        for arguments in ((), (target,), (target, 0)):
            yield label, (verb, *arguments)
        yield label, ('DEL', target)
        for ttl, payload, options in (
                (0, b'bad', ()), ('bad', b'bad', ()),
                (-1, PAYLOAD, ()), ('01', PAYLOAD, ()),
                ('bad', b'bad', ('FREQ', 256)),
                ('bad', b'bad', ('IDLETIME', -1)),
                (0, PAYLOAD, ('FREQ', -1)), (0, PAYLOAD, ('FREQ', 256)),
                (0, PAYLOAD, ('IDLETIME', -1)), (0, PAYLOAD, ('IDLETIME',)),
                (0, PAYLOAD, ('FREQ', 'bad')), (0, PAYLOAD, ('unknown',)),
                (0, PAYLOAD, ('FREQ', 1, 'IDLETIME', 1)),
                (0, PAYLOAD, ('IDLETIME', 1, 'FREQ', 1)),
                (9223372036854775807, PAYLOAD, ()),
                (0, PAYLOAD, ('IDLETIME', 0, 'IDLETIME', 2)),
                ('bad', b'bad', ()), (0, b'bad', ()),
                ('bad', b'bad', ('FREQ', 999)),
                (0, b'bad', ('REPLACE',)),
                (FUTURE, PAYLOAD, ('REPLACE', 'ABSTTL')),
                (0, PAYLOAD, ('REPLACE', 'FREQ', 0, 'FREQ', 255)),
                (1, PAYLOAD, ('REPLACE', 'ABSTTL'))):
            yield label, (verb, target, ttl, payload, *options)
        yield label, ('EXISTS', target)
    yield label, ('SELECT', 0)
