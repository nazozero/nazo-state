"""Search reads and writes inside one EXEC or Lua publication boundary."""


def cases(protocol):
    index = f"compat:scoped-search:{protocol}"
    prefix = index + ":d:"
    key = prefix + "one"
    for request in (
        ["FT.CREATE", index, "PREFIX", 1, prefix, "SCHEMA", "body", "TEXT"],
        ["HSET", key, "body", "before"],
        ["MULTI"], ["HSET", key, "body", "after"],
        ["FT.SEARCH", index, "before", "NOCONTENT"],
        ["FT.SEARCH", index, "after", "NOCONTENT"],
        ["FT.GET", index, key], ["EXEC"],
        ["EVAL", "redis.call('HSET',KEYS[1],'body','lua'); return redis.call('FT.GET',ARGV[1],KEYS[1])", 1, key, index],
        ["EVAL_RO", "return redis.call('FT.SEARCH',ARGV[1],'lua','NOCONTENT')", 0, index],
        ["MULTI"], ["FT.GET"], ["FT.MGET", index], ["FT.SYNADD"], ["EXEC"],
        ["SELECT", 2], ["FT.SEARCH", index, "*"], ["SELECT", 0],
        ["EVAL_RO", "return redis.call('FT.GET',ARGV[1],KEYS[1])", 1, key, index],
        ["EVAL_RO", "return redis.call('FT.SEARCH',ARGV[1],'*')", 0, index],
        ["EVAL", "redis.call('HSET',KEYS[1],'unindexed','content'); return redis.call('FT.SEARCH',ARGV[1],'*')", 1, key, index],
        ["EVAL", "redis.call('HSET',KEYS[1],'body','lua'); return redis.call('FT.SEARCH',ARGV[1],'*','NOCONTENT')", 1, key, index],
        ["MULTI"], ["FT.DEL", index, key], ["FT.SEARCH", index, "*", "NOCONTENT"], ["EXEC"],
        ["EXISTS", key], ["FT.GET", index, key],
    ):
        yield "scoped search publication", request

    # Preexisting source documents are not visible to block-local queries until
    # the asynchronous initial scan can run after the whole block has returned.
    pending = index + ":pending"
    pending_prefix = pending + ":d:"
    for request in (
        ["HSET", pending_prefix + "old", "body", "old"],
        ["MULTI"],
        ["FT.CREATE", pending, "PREFIX", 1, pending_prefix, "SCHEMA", "body", "TEXT"],
        ["FT.SEARCH", pending, "*", "NOCONTENT"],
        ["HSET", pending_prefix + "new", "body", "new"],
        ["FT.SEARCH", pending, "*", "NOCONTENT"], ["EXEC"],
    ):
        yield "scoped search publication", request
