"""Large atomic requests and connection state at former implementation boundaries."""


def cases(version):
    keys = [f"p{version}:wide:{i}" for i in range(129)]
    pairs = [part for i, key in enumerate(keys) for part in (key, bytes([255, i]))]
    label = "large atomic read write and transaction"
    for cmd in (["DEL", *keys], ["MSET", *pairs], ["MGET", *reversed(keys)],
                ["EXISTS", *keys, *keys], ["MSETNX", *pairs], ["WATCH", *keys], ["MULTI"]):
        yield label, cmd
    for i, key in enumerate(keys):
        yield label, ["SET", key, i]
    for cmd in (["MGET", *keys], ["EXEC"], ["WATCH", *keys], ["SET", keys[-1], "changed"],
                ["MULTI"], ["MGET", *keys], ["EXEC"],
                ["EVAL", "for i,k in ipairs(KEYS) do redis.call('SET',k,ARGV[1]) end return #KEYS", len(keys), *keys, "lua"],
                ["MGET", *keys], ["DEL", *keys], ["EXISTS", *keys]):
        yield label, cmd
    long_key = (f"p{version}:" + "k" * 8192).encode()
    for cmd in (["SET", long_key, "v"], ["WATCH", long_key], ["SET", long_key, "changed"],
                ["MULTI"], ["GET", long_key], ["EXEC"], ["DEL", long_key]):
        yield "long binary key WATCH", cmd
    yield from typed_mutations(version)


def typed_mutations(version):
    """Exercise state changes and exact wire types even for older spellings."""
    a, b = (f'p{version}:mutation:{k}' for k in ('a', 'b'))
    binary = b'a\x00\xff'
    for command in (
        ['DEL', a, b], ['TTL', a], ['SETNX', a, binary], ['SETNX', a, 'other'],
        ['STRLEN', a], ['SETRANGE', a, 5, binary], ['GET', a], ['SETRANGE', a, -1, 'x'],
        ['SETRANGE', a, 'bad', 'x'], ['SETRANGE', a, '9223372036854775807', 'x'],
        ['GETSET', a, '10'], ['TTL', a], ['DECR', a], ['DECRBY', a, -2], ['INCR', a],
        ['DECRBY', a, '-9223372036854775808'], ['GET', a],
        ['SETEX', a, 600, binary], ['PERSIST', a], ['TTL', a],
        ['PSETEX', a, 600000, '012'], ['GETSET', a, '01'], ['TTL', a],
        ['INCR', a], ['GET', a], ['SETEX', a, 0, 'x'], ['PSETEX', a, -1, 'x'], ['GET', a],
        ['MULTI'], ['SETEX', a, 0, 'a'], ['DECRBY', a, '-9223372036854775808'],
        ['SETRANGE', a, -1, binary], ['GET', a], ['EXEC'],
        ['DEL', a], ['SETRANGE', a, 8, ''], ['EXISTS', a],
    ):
        yield 'binary strings, integer bounds and expiration replacement', command

    # Use singleton collections for exact random selections and cursor replies.
    for command in (
        ['HMSET', a, 'k', 'first', 'k', binary], ['HRANDFIELD', a],
        ['HRANDFIELD', a, -2, 'WITHVALUES'], ['HSCAN', a, 0, 'MATCH', 'k'],
        ['HSCAN', a, 0, 'NOVALUES'], ['DEL', a],
        ['SADD', a, binary], ['SSCAN', a, 0], ['SRANDMEMBER', a, -2],
        ['SREM', a, 'absent'], ['SPOP', a, 2], ['SPOP', a], ['SADD', a, 'x'],
        ['SREM', a, 'x', 'x'], ['EXISTS', a],
        ['ZADD', a, 2, 'b'], ['ZSCAN', a, 0], ['ZRANDMEMBER', a, -2, 'WITHSCORES'],
        ['ZADD', a, 2, 'a', 2, 'c'], ['ZCARD', a], ['ZRANGEBYLEX', a, '[a', '(c'],
        ['ZREVRANGEBYLEX', a, '+', '-', 'LIMIT', 1, 2], ['ZREVRANGE', a, 0, 1, 'WITHSCORES'],
        ['ZREVRANGEBYSCORE', a, 2, '(0', 'WITHSCORES', 'LIMIT', 0, 2],
        ['ZREM', a, 'a', 'a', 'b'], ['ZCARD', a], ['DEL', a],
    ):
        yield 'singleton selection, scans and reverse ranges', command

    for command in (
        ['LPUSH', a, 'x', binary, 'y', 'z'], ['LINDEX', a, -2], ['LINDEX', a, 4],
        ['LMOVE', a, b, 'LEFT', 'RIGHT'], ['LMOVEM', a, b, 'RIGHT', 'LEFT', 'EXACTLY', 4],
        ['LRANGE', a, 0, -1], ['LMOVEM', a, b, 'LEFT', 'RIGHT', 'COUNT', 2],
        ['BLMOVEM', b, a, 'RIGHT', 'LEFT', 1, 'COUNT', 2], ['RPOPLPUSH', a, a],
        ['BRPOP', b, a, 1], ['LRANGE', a, 0, -1], ['LRANGE', b, 0, -1], ['DEL', a, b],
    ):
        yield 'binary list moves and immediate blocking replies', command
