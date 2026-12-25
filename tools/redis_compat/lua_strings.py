#!/usr/bin/env python3
"""Compare string edits and deadline predicates issued from Lua."""
from compat_support import compare_modes
from lua_boundary import server
from matrix import reference
from wire import Connection


def writes(client):
    keys = ("lua:write:a", "lua:write:b", "lua:write:c")
    lib = ("#!lua name=multi_lua\nredis.register_function('lua_multi',function(keys,args) "
           "return {redis.call('MSET',keys[1],args[1],keys[2],args[2]).ok,"
           "redis.call('MSETNX',keys[2],'replacement',keys[3],'miss'),"
           "redis.call('GET',keys[2]),redis.call('EXISTS',keys[3])} end)")
    return [
        ("conditional writes and deadlines", client.request("EVAL", """
            local a,b=KEYS[1],KEYS[2]
            local nx=redis.call('SETNX',a,ARGV[1])
            local again=redis.call('SETNX',a,'not used')
            local ex=redis.call('SETEX',a,600,'first').ok
            local ttl=redis.call('TTL',a)
            local pex=redis.call('PSETEX',b,600000,ARGV[1]).ok
            local pttl=redis.call('PTTL',b)
            local prior=redis.call('GETSET',b,'new')
            local bad=redis.pcall('PSETEX',b,0,'invalid')
            return {nx,again,ex,ttl>590 and ttl<=600 and 1 or 0,pex,
                    pttl>590000 and pttl<=600000 and 1 or 0,
                    prior,redis.call('PTTL',b),bad.err and 1 or 0,redis.call('GET',b)}
        """, 2, *keys[:2], b"v\x00\xff")),
        ("multi-key write visibility and MSETNX all or none", client.request("EVAL", """
            local a,b,c=(table.unpack or unpack)(KEYS)
            local nx=redis.call('MSETNX',a,'overwrite',c,'partial')
            local own=redis.call('GET',a)
            local missing=redis.call('EXISTS',c)
            local write=redis.call('MSET',b,'both',a,ARGV[1]).ok
            local bad=redis.pcall('MSET',a,'not written',b)
            return {nx,own,missing,write,bad.err and 1 or 0,redis.call('MGET',a,b)}
        """, 3, *keys, b"write\x00\xff")),
        ("read-only scripts reject all six write commands", client.request("EVAL_RO", """
            local a,b=KEYS[1],KEYS[2]
            return {redis.pcall('SETNX',a,'x').err and 1 or 0,
                    redis.pcall('SETEX',a,60,'x').err and 1 or 0,
                    redis.pcall('PSETEX',a,60,'x').err and 1 or 0,
                    redis.pcall('GETSET',a,'x').err and 1 or 0,
                    redis.pcall('MSET',a,'x',b,'y').err and 1 or 0,
                    redis.pcall('MSETNX',a,'x',b,'y').err and 1 or 0,
                    redis.call('GET',a),redis.call('GET',b)}
        """, 2, *keys[:2])),
        ("load callback using multi-key writes", client.request("FUNCTION", "LOAD", lib)),
        ("callback writes atomically", client.request("FCALL", "lua_multi", 3, *keys, "one", "two")),
        ("later client sees committed values", client.request("MGET", *keys)),
    ]


def ranges(client):
    k, missing, wrong = "lua:range", "lua:range:missing", "lua:range:wrong"
    callback = ("#!lua name=range_lua\nredis.register_function{function_name='lua_range',"
                "callback=function(keys,args) return redis.call('GETRANGE',keys[1],-3,-1) end,"
                "flags={'no-writes'}}")
    return [
        ("range from staged binary value", client.request("EVAL", """
            local k=KEYS[1]
            redis.call('SET',k,ARGV[1])
            return {redis.call('getrange',k,1,3),redis.call('SUBSTR',k,-3,-1),
                    redis.call('GETRANGE',k,-100,-100),redis.call('GETRANGE',k,4,1),
                    redis.call('GETRANGE',k,100,200)}
        """, 1, k, b"A\x00\xffZ123")),
        ("range in read-only script", client.request("EVAL_RO", """
            local k,missing=KEYS[1],KEYS[2]
            return {redis.call('GETRANGE',k,-100,100),redis.call('SUBSTR',missing,0,-1),
                    redis.pcall('GETRANGE',k,'not-an-integer',1).err and 1 or 0,
                    redis.pcall('SUBSTR',k,0).err and 1 or 0}
        """, 2, k, missing)),
        ("range requires string", client.request("EVAL", """
            redis.call('HSET',KEYS[1],'f','v')
            local e=redis.pcall('GETRANGE',KEYS[1],0,1)
            return {string.sub(e.err,1,9),redis.call('HGET',KEYS[1],'f')}
        """, 1, wrong)),
        ("load function reading string range", client.request("FUNCTION", "LOAD", callback)),
        ("read-only function slices binary data", client.request("FCALL_RO", "lua_range", 1, k)),
    ]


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
        ] + writes(client) + ranges(client)
    finally:
        client.close()


if __name__ == "__main__":
    compare_modes(__doc__, reference, server, exercise)
