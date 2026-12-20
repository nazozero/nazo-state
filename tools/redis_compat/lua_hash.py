#!/usr/bin/env python3
"""Check staged Lua hash reads and removal against Redis."""
from compat_support import compare_modes
from lua_boundary import server
from matrix import reference
from wire import Connection


def exercise(port, version):
    client = Connection(port, version)
    key = "lua:hash"
    try:
        rows = [
            ("seed hash", client.request("HSET", key, b"a\xff", b"v\x00\xff", "b", "plain")),
            ("read hash through EVAL_RO", client.request("EVAL_RO", """
                return {redis.call('HGET',KEYS[1],ARGV[1]),
                        redis.call('HEXISTS',KEYS[1],ARGV[1]),
                        redis.call('HEXISTS',KEYS[1],'none'),
                        redis.call('HLEN',KEYS[1]),
                        redis.call('HGET',KEYS[1],'none') == false and 1 or 0}
            """, 1, key, b"a\xff")),
            ("missing under script RESP3", client.request("EVAL_RO", """
                redis.setresp(3)
                return redis.call('HGET',KEYS[1],'none') == nil and 1 or 0
            """, 1, key)),
            ("deleting via read-only fails", client.request("EVAL_RO", """
                local reply=redis.pcall('HDEL',KEYS[1],'b')
                return {reply.err and 1 or 0,redis.call('HLEN',KEYS[1])}
            """, 1, key)),
            ("delete with duplicate field and read stage", client.request("EVAL", """
                local n=redis.call('HDEL',KEYS[1],'b','b','missing')
                return {n,redis.call('HEXISTS',KEYS[1],'b'),redis.call('HLEN',KEYS[1])}
            """, 1, key)),
            ("seed wrong type", client.request("SET", "lua:string", "plain")),
            ("hash wrong type", client.request("EVAL", """
                local result={}
                for _,cmd in ipairs({'HGET','HEXISTS','HDEL'}) do
                    result[#result+1]=string.sub(redis.pcall(cmd,KEYS[1],'field').err,1,9)
                end
                result[#result+1]=string.sub(redis.pcall('HLEN',KEYS[1]).err,1,9)
                return result
            """, 1, "lua:string")),
            ("delete final field before Lua error", client.request("EVAL", """
                redis.call('HDEL',KEYS[1],ARGV[1]); error('after delete')
            """, 1, key, b"a\xff")[0]),
            ("successful prefix kept", client.request("EXISTS", key)),
            ("load read-only function", client.request("FUNCTION", "LOAD", """#!lua name=hashes
                redis.register_function{function_name='hash_info',callback=function(keys)
                  return {redis.call('HGET',keys[1],'a'), redis.call('HLEN',keys[1])}
                end,flags={'no-writes'}}
            """)),
            ("seed function hash", client.request("HSET", key, "a", "func")),
            ("function shares hash bridge", client.request("FCALL_RO", "hash_info", 1, key)),
        ]
        return rows
    finally:
        client.close()


if __name__ == "__main__":
    compare_modes(__doc__, reference, server, exercise)
