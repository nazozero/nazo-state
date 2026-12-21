"""Compare EVAL in whole-store transaction paths with Redis 8.12."""
from contextlib import closing

from compat_support import compare_modes
from lua_boundary import server
from matrix import reference
from wire import Connection

READ = "return redis.call('GET',KEYS[1])"
WRITE_PREFIX = """local v=redis.call('GET',KEYS[1])
redis.call('SET',KEYS[2],v)
return redis.error_reply('TEST whole-store script error')"""


def exercise(port, version):
    rows = []
    with closing(Connection(port, version)) as client, closing(Connection(port, version)) as peer:
        def row(label, *args):
            result = client.request(*args)
            rows.append((label, result))
            return result

        row("begin whole-store transaction", "MULTI")
        row("queue source", "SET", "whole:in", "before")
        row("ensure whole-store execution", "DBSIZE")
        row("queue script that writes before error", "EVAL", WRITE_PREFIX, 2, "whole:in", "whole:out")
        row("queue read of staged result", "GET", "whole:out")
        rows.append(("peer cannot see pending writes", peer.request("MGET", "whole:in", "whole:out")))
        row("script error is one reply and stages its write prefix", "EXEC")
        row("completed write prefix is visible", "GET", "whole:out")

        row("begin with FLUSHDB", "MULTI")
        row("queue database clear", "FLUSHDB")
        row("queue read of now-absent key", "EVAL_RO", READ, 1, "whole:out")
        row("queue DBSIZE", "DBSIZE")
        row("EVAL resolves deleted rows", "EXEC")

        digest = row("preload digest", "SCRIPT", "LOAD", READ)
        sha = bytes.fromhex(digest[1]) if digest[0] == "$" else b"0" * 40
        row("begin cross-database scope", "MULTI")
        row("queue DBSIZE", "DBSIZE")
        row("queue db0 write", "SET", "whole:same", "zero")
        row("queue SELECT", "SELECT", 1)
        row("queue db1 write", "SET", "whole:same", "one")
        row("queue cached readonly script", "EVALSHA_RO", sha, 1, "whole:same")
        row("queue cached writable-class script", "EVALSHA", sha, 1, "whole:same")
        row("missing cache entry still queues", "EVALSHA", "0" * 40, 0)
        row("queue read after NOSCRIPT", "GET", "whole:same")
        row("qualified declared keys and per-child errors", "EXEC")
        row("return to db0", "SELECT", 0)
        row("verify different db0 value", "GET", "whole:same")

        row("begin native hash scope", "MULTI")
        row("queue DBSIZE", "DBSIZE")
        row("queue native hash write", "HSET", "whole:hash", "field", "native")
        row("queue script mutating native hash", "EVAL", """
            local v=redis.call('HGET',KEYS[1],'field')
            redis.call('HSET',KEYS[1],'later','second')
            return v
        """, 1, "whole:hash")
        row("queue read of Lua field", "HGET", "whole:hash", "later")
        row("hash update shares the scoped row", "EXEC")

        row("watch a different key", "WATCH", "whole:watched")
        row("begin watched transaction", "MULTI")
        row("queue DBSIZE", "DBSIZE")
        row("queue write that must not run", "EVAL", "return redis.call('SET',KEYS[1],'no')",
            1, "whole:never")
        rows.append(("peer invalidates WATCH", peer.request("SET", "whole:watched", "peer")))
        row("WATCH prevents whole-store script", "EXEC")
        row("aborted script never wrote", "GET", "whole:never")
    return rows


if __name__ == "__main__":
    compare_modes(__doc__, reference, server, exercise)
