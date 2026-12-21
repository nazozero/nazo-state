"""Compare queued SCRIPT LOAD and SCRIPT FLUSH with Redis 8.12."""

from contextlib import closing
from hashlib import sha1

from compat_support import compare_modes
from lua_boundary import server
from matrix import reference
from wire import Connection


def exercise(port, version):
    rows = []
    with closing(Connection(port, version)) as client, closing(Connection(port, version)) as peer:
        def row(label, *args, conn=client):
            result = conn.request(*args)
            rows.append((label, result))
            return result

        warm, fresh = b"return 41", b"return 42"
        warm_id, fresh_id = (sha1(source).hexdigest() for source in (warm, fresh))
        row("initial cache entry", "SCRIPT", "LOAD", warm)
        for mode, scope in (("SYNC", False), ("ASYNC", True)):
            row("begin transaction", "MULTI")
            if scope:
                row("force whole-store transaction", "DBSIZE")
            row("queue initial digest query", "SCRIPT", "EXISTS", warm_id, fresh_id)
            row("queue flush", "sCrIpT", "fLuSh", mode)
            row("queue old digest", "EVALSHA", warm_id, 0)
            row("queue new source", "sCrIpT", "lOaD", fresh)
            row("queue new digest", "EVALSHA_RO", fresh_id, 0)
            row("queue new digest query", "SCRIPT", "EXISTS", warm_id, fresh_id)
            row("another connection sees only pre-EXEC cache", "SCRIPT", "EXISTS",
                warm_id, fresh_id, conn=peer)
            row("execute in cache mutation order", "EXEC")
            row("peer observes published cache", "SCRIPT", "EXISTS", warm_id, fresh_id, conn=peer)
            row("restore initial condition", "SCRIPT", "FLUSH")
            row("restore old source", "SCRIPT", "LOAD", warm)

        row("watch key", "WATCH", "cache-control:watched")
        row("begin watched transaction", "MULTI")
        row("queue watched flush", "SCRIPT", "FLUSH")
        row("queue watched load", "SCRIPT", "LOAD", fresh)
        row("invalidate watch", "SET", "cache-control:watched", "1", conn=peer)
        row("watch discards queued cache operations", "EXEC")
        row("cache was untouched", "SCRIPT", "EXISTS", warm_id, fresh_id, conn=peer)

        row("begin malformed LOAD", "MULTI")
        row("LOAD arity fails at queue time", "SCRIPT", "LOAD")
        row("queue read after arity error", "SCRIPT", "EXISTS", warm_id)
        row("bad arity aborts EXEC", "EXEC")
        row("begin malformed FLUSH option", "MULTI")
        row("invalid mode is deferred", "SCRIPT", "FLUSH", "wrong")
        row("queue old digest", "EVALSHA", warm_id, 0)
        row("bad mode does not flush cache", "EXEC")

        row("set live CJSON precision", "EVAL", "return cjson.encode_number_precision(2)", 0)
        row("verify old CJSON precision", "EVAL", "return cjson.encode(1.234567)", 0)
        row("begin CJSON reset transaction", "MULTI")
        row("queue reset", "SCRIPT", "FLUSH", "ASYNC")
        row("queue CJSON after reset", "EVAL", "return cjson.encode(1.234567)", 0)
        row("cache reset visible to next child", "EXEC")
        row("peer sees committed CJSON config", "EVAL", "return cjson.encode(1.234567)", 0, conn=peer)
        row("restore known source for permission case", "SCRIPT", "LOAD", warm)

        row("configure limited caller", "ACL", "SETUSER", "script-loader", "on",
            ">fixture", "-@all", "+multi", "+exec", "+script|load")
        row("authenticate limited caller", "AUTH", "script-loader", "fixture", conn=peer)
        row("begin limited transaction", "MULTI", conn=peer)
        row("queue formerly authorized load", "SCRIPT", "LOAD", fresh, conn=peer)
        row("revoke load after queueing", "ACL", "SETUSER", "script-loader", "-script|load")
        result = peer.request("EXEC")
        if (result[0] == "*" and len(result[1]) == 1 and result[1][0][0] == "-"
                and result[1][0][1].startswith("NOPERM ")):
            result[1][0][1] = "NOPERM"
        rows.append(("permissions rechecked at EXEC", result))
        row("revoked load never changed cache", "SCRIPT", "EXISTS", warm_id, fresh_id)
    return rows


if __name__ == "__main__":
    compare_modes(__doc__, reference, server, exercise)
