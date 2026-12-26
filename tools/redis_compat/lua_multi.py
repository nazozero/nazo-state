"""Compare Redis 8.12 EVAL and EVALSHA inside queued transactions."""
from contextlib import closing

from compat_support import compare_modes
from lua_boundary import server
from matrix import reference
from wire import Connection

PREFIX = """local before=redis.call('GET',KEYS[1])
if before~='before' then error('missing queued value') end
redis.call('SET',KEYS[2],'after')
error('bounded oracle exception')"""


def exercise(port, version):
    cases = []
    with closing(Connection(port, version)) as client, closing(Connection(port, version)) as other:
        def row(label, *args):
            result = client.request(*args)
            cases.append((label, result))
            return result

        row("begin transaction", "MULTI")
        row("queue ordinary SET", "SET", "multi:input", "before")
        row("queue script writing before error", "EVAL", PREFIX, 2, "multi:input", "multi:output")
        row("queue read of script result", "GET", "multi:output")
        cases.append(("other client cannot see queued writes", other.request(
            "MGET", "multi:input", "multi:output")))
        result = client.request("EXEC")
        if result[0] == "*" and result[1]:
            for reply in result[1]:
                if reply[0] == "-" and "bounded oracle exception" in reply[1]:
                    reply[1] = "bounded oracle exception"
        cases.append(("runtime exception is one reply and preserves write prefix", result))
        row("committed script value", "GET", "multi:output")

        row("begin transaction with invalid key count", "MULTI")
        row("insufficient numkeys still queues", "EVAL", "return 1", 2, "multi:output")
        row("queue read after malformed script keys", "GET", "multi:output")
        row("invalid numkeys produces an EXEC element", "EXEC")

        row("begin cold cache transaction", "MULTI")
        row("queue cold digest", "EVALSHA", "0" * 40, 0)
        row("cache miss is not an EXEC abort", "EXEC")

        digest = client.request("SCRIPT", "LOAD", "return redis.call('GET',KEYS[1])")
        assert digest[0] == "$", digest
        row("begin warm cache read transaction", "MULTI")
        row("queue cached read-only evaluation", "EVALSHA_RO", bytes.fromhex(digest[1]),
            1, "multi:output")
        row("cached readonly reply", "EXEC")

        row("begin malformed arity transaction", "MULTI")
        row("wrong arity fails at queue submission", "EVAL", "return 1")
        row("malformed queue arity produces EXECABORT", "EXEC")

        row("register watch before Lua", "WATCH", "multi:watch")
        row("begin watched transaction", "MULTI")
        row("queue write to different key", "EVAL", "return redis.call('SET',KEYS[1],'bad')",
            1, "multi:unwritten")
        cases.append(("competing writer invalidates WATCH", other.request(
            "SET", "multi:watch", "external")))
        row("WATCH invalidation prevents the script", "EXEC")
        row("aborted script never wrote", "GET", "multi:unwritten")

        row("begin database selection transaction", "MULTI")
        row("queue a value in database zero", "SET", "multi:db", "zero")
        row("queue SELECT before script", "SELECT", 1)
        row("queue local write after SELECT", "EVAL", "return redis.call('SET',KEYS[1],'one')",
            1, "multi:db")
        row("queue read of selected database", "GET", "multi:db")
        row("SELECT and script share qualified keys", "EXEC")
        row("return to database zero", "SELECT", 0)
        row("database zero was independent", "GET", "multi:db")

        row("begin mixed hash transaction", "MULTI")
        row("queue native hash update", "HSET", "multi:hash", "earlier", "first")
        row("queue Lua hash read and write", "EVAL", """
            local first=redis.call('HGET',KEYS[1],'earlier')
            redis.call('HSET',KEYS[1],'later','second')
            return first
        """, 1, "multi:hash")
        row("queue following hash field read", "HGET", "multi:hash", "later")
        row("native hash and Lua agree on a single staged domain", "EXEC")
    return cases


if __name__ == "__main__":
    compare_modes(__doc__, reference, server, exercise)
