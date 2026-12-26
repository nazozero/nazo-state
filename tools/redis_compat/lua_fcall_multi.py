"""Compare Redis 8.12 queued functions."""
from contextlib import closing

from compat_support import compare_modes
from lua_boundary import server
from matrix import reference
from wire import Connection


SOURCE = """#!lua name=queued
redis.register_function{function_name='q_read', flags={'no-writes'},
callback=function(keys,args) return redis.call('GET',keys[1]) end}
redis.register_function('q_write', function(keys,args)
    if #keys == 2 and redis.call('GET',keys[1]) ~= 'before' then
        return redis.error_reply('TEST missing staged input')
    end
    redis.call('SET',keys[#keys],args[1])
    return redis.error_reply('TEST queued function error')
end)
redis.register_function('q_order', function(keys,args) return keys end)
redis.register_function{function_name='q_acl', flags={'no-writes'},
callback=function(keys,args)
    return {redis.acl_check_cmd('GET',args[1]) and 1 or 0,
            redis.acl_check_cmd('SET',args[1],'bad') and 1 or 0}
end}
"""


def exercise(port, version, *, whole=False):
    rows = []
    with closing(Connection(port, version)) as client, closing(Connection(port, version)) as peer:
        def row(label, *args):
            result = client.request(*args)
            rows.append((label, result))
            return result

        def begin(label):
            row(label, "MULTI")
            if whole:
                row("force whole-store scope", "DBSIZE")

        row("load function library", "FUNCTION", "LOAD", SOURCE)
        begin("begin transaction")
        row("queue ordinary SET", "SET", "f:input", "before")
        row("queue read of staged value", "FCALL_RO", "q_read", 1, "f:input")
        row("queue function that writes before error", "FCALL", "q_write", 2, "f:input", "f:out", "after")
        row("queue read of function write prefix", "GET", "f:out")
        rows.append(("peer cannot see staged writes", peer.request("MGET", "f:input", "f:out")))
        row("EXEC reads staged values and survives function error", "EXEC")
        row("committed value", "GET", "f:out")

        begin("begin with malformed calls")
        row("queue missing function", "FCALL", "not_a_function", 0)
        row("queue too few keys", "FCALL", "q_read", 2, "f:out")
        row("queue read-only misuse", "FCALL_RO", "q_write", 1, "f:out", "no")
        row("queue valid read after errors", "GET", "f:out")
        row("all three errors remain individual EXEC items", "EXEC")

        begin("begin with malformed arity")
        row("missing numkeys is queue-time error", "FCALL", "q_read")
        row("malformed arity aborts transaction", "EXEC")

        row("watch untouched key", "WATCH", "f:watched")
        begin("begin watched transaction")
        row("queue write", "FCALL", "q_write", 1, "f:never", "not written")
        rows.append(("invalidate watch", peer.request("SET", "f:watched", "peer")))
        row("WATCH prevents queued functions", "EXEC")
        row("function did not write", "GET", "f:never")

        begin("begin SELECT transaction")
        row("queue store in db0", "SET", "f:db", "zero")
        row("queue SELECT", "SELECT", 1)
        row("queue store in db1", "SET", "f:db", "one")
        row("queue function in db1", "FCALL_RO", "q_read", 1, "f:db")
        row("queue three keys including duplicate", "FCALL", "q_order", 3, "z", "a", "z")
        row("qualified keys and original order", "EXEC")
        row("return to db0", "SELECT", 0)
        row("other DB remains distinct", "GET", "f:db")

        row("configure limited caller", "ACL", "SETUSER", "queued-acl", "on",
            ">fixture", "~f:*", "-@all", "+multi", "+exec", "+fcall_ro", "+get", "+auth")
        if whole:
            row("configure second caller", "ACL", "SETUSER", "queued-swap", "on",
                ">fixture", "~f:*", "-@all", "+fcall_ro", "+set")
        cases = (
            ("authenticate caller", ("AUTH", "queued-acl", "fixture")),
            ("begin with caller ACL", ("MULTI",)),
            *([("switch callers with queued AUTH", ("AUTH", "queued-swap", "fixture"))] if whole else []),
            ("queue function checking caller identity", ("FCALL_RO", "q_acl", 0, "f:out")),
            ("run checks as caller, not library loader", ("EXEC",)),
        )
        rows.extend((label, peer.request(*args)) for label, args in cases)
        if whole:
            row("begin clear", "MULTI")
            row("queue database clear", "FLUSHDB")
            row("queue function after clear", "FCALL_RO", "q_read", 1, "f:out")
            row("clear removes user data but not the function library", "EXEC")
        else:
            row("ACL checks did not mutate key", "GET", "f:out")
    return rows


if __name__ == "__main__":
    import sys

    whole = "--whole" in sys.argv
    if whole:
        sys.argv.remove("--whole")
    compare_modes(__doc__, reference, server, lambda port, version: exercise(port, version, whole=whole))
