#!/usr/bin/env python3
"""Compare string edits and deadline predicates issued from Lua."""
from compat_support import compare_modes
from lua_boundary import server
from matrix import reference
from wire import Connection


def exercise(port, version):
    client = Connection(port, version)
    key, second = "lua:strings", "lua:second"
    try:
        return [
            ("binary seed", client.request("SET", key, b"v\x00\xff")),
            ("absolute and relative deadline predicates", client.request("EVAL", """
                local k=KEYS[1]
                local absent=redis.call('EXPIRE',k,600,'XX')
                local ex=redis.call('EXPIREAT',k,4102444800,'NX')
                local not_gt=redis.call('PEXPIREAT',k,4102444799999,'XX','GT')
                local gt=redis.call('PEXPIREAT',k,4102444800123,'XX','GT')
                local t=redis.call('PEXPIRETIME',k)
                local persist=redis.call('PERSIST',k)
                local again=redis.call('PERSIST',k)
                local px=redis.call('PEXPIRE',k,600000,'LT')
                local time=redis.call('PTTL',k)
                return {absent,ex,not_gt,gt,t,persist,again,px,
                        time>500000 and time<=600000 and 1 or 0}
            """, 1, key)),
            ("GETEX changes later reads, GETDEL removes", client.request("EVAL", """
                local k=KEYS[1]
                local old=redis.call('GETEX',k,'PXAT',4102444800123)
                local t=redis.call('PEXPIRETIME',k)
                local before=redis.call('GETEX',k)
                local still=redis.call('PEXPIRETIME',k)
                local persisted=redis.call('GETEX',k,'PERSIST')
                local p=redis.call('PEXPIRETIME',k)
                local got=redis.call('GETDEL',k)
                return {old,t,before,still,persisted,p,got,redis.call('EXISTS',k),
                        redis.call('GETDEL',k)==false and 1 or 0}
            """, 1, key)),
            ("counter and integer error preserve prefix", client.request("EVAL", """
                local k=KEYS[1]
                local a=redis.call('INCRBY',k,5)
                local b=redis.call('DECR',k)
                local c=redis.call('DECRBY',k,6)
                local e=redis.pcall('INCRBY',k,'not-an-integer')
                return {a,b,c,e.err and 1 or 0,redis.call('GET',k)}
            """, 1, key)),
            ("readonly restrictions", client.request("EVAL_RO", """
                local k=KEYS[1]
                return {redis.pcall('GETDEL',k).err and 1 or 0,
                        redis.pcall('GETEX',k).err and 1 or 0,
                        redis.pcall('INCRBY',k,2).err and 1 or 0,
                        redis.pcall('PEXPIRE',k,100000).err and 1 or 0,
                        redis.call('GET',k)}
            """, 1, key)),
            ("non-string seed", client.request("LPUSH", second, "kept")),
            ("wrong type and invalid flag retain data", client.request("EVAL", """
                local a,b=KEYS[1],KEYS[2]
                return {string.sub(redis.pcall('GETDEL',b).err,1,9),
                        string.sub(redis.pcall('GETEX',b,'PERSIST').err,1,9),
                        redis.pcall('PEXPIRE',a,100000,'GT','LT').err and 1 or 0,
                        redis.call('TYPE',b).ok,redis.call('PEXPIRETIME',a)}
            """, 2, key, second)),
            ("deadline deletes now", client.request("EVAL", """
                local k=KEYS[1]
                redis.setresp(3)
                return {redis.call('PEXPIREAT',k,1), redis.call('GETEX',k)==nil and 1 or 0,
                        redis.call('PTTL',k)}
            """, 1, key)),
        ]
    finally:
        client.close()


if __name__ == "__main__":
    compare_modes(__doc__, reference, server, exercise)
