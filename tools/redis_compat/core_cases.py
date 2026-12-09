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
