"""Compare bounded scalar collection reads from Lua scripts and functions."""
from contextlib import closing

from compat_support import compare_modes
from lua_boundary import server
from matrix import reference
from wire import Connection


def exercise(port, version):
    sequence, members, scores, stream, absent = (
        "lua:list", "lua:set", "lua:zset", "lua:stream", "lua:absent"
    )
    with closing(Connection(port, version)) as client:
        assert client.request("RPUSH", sequence, "first", b"b\x00\xff") == [":", "2"]
        assert client.request("SADD", members, "first", "second") == [":", "2"]
        assert client.request("ZADD", scores, 1, "first", 2, "second") == [":", "2"]
        assert client.request("XADD", stream, "1-0", "field", "value") == ["$", "312d30"]
        return [
            ("list length, byte value, negative index and misses",
             client.request("EVAL_RO", """
                local l,missing=KEYS[1],KEYS[2]
                return {redis.call('LLEN',l),redis.call('LINDEX',l,-1),
                        redis.call('LINDEX',l,99)==false and 1 or 0,
                        redis.call('LLEN',missing)}
             """, 2, sequence, absent)),
            ("sorted set rank and absence, set member and stream length",
             client.request("EVAL_RO", """
                local s,z,x=KEYS[1],KEYS[2],KEYS[3]
                return {redis.call('SCARD',s),redis.call('SISMEMBER',s,'first'),
                        redis.call('SISMEMBER',s,'missing'),redis.call('ZCARD',z),
                        redis.call('ZRANK',z,'first'),redis.call('ZREVRANK',z,'first'),
                        redis.call('ZRANK',z,'missing')==false and 1 or 0,
                        redis.call('XLEN',x)}
             """, 3, members, scores, stream)),
            ("RESP3 null and WRONGTYPE stay distinct",
             client.request("EVAL_RO", """
                redis.setresp(3)
                local l,s=KEYS[1],KEYS[2]
                local wrong=redis.pcall('LLEN',s)
                return {redis.call('LINDEX',l,100)==nil and 1 or 0,
                        string.sub(wrong.err,1,9),
                        redis.pcall('LINDEX',l,'invalid').err and 1 or 0}
             """, 2, sequence, members)),
            ("load read-only rank and index function",
             client.request("FUNCTION", "LOAD", "#!lua name=collection_lua\n"
                "redis.register_function{function_name='lua_collection_read',"
                "callback=function(keys,args) "
                "return {redis.call('ZRANK',keys[1],args[1]),"
                "redis.call('LINDEX',keys[2],0)} end,flags={'no-writes'}}")),
            ("function observes rank and list index",
             client.request("FCALL_RO", "lua_collection_read", 2, scores, sequence, "second")),
        ]


if __name__ == "__main__":
    compare_modes(__doc__, reference, server, exercise)
