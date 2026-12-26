"""Compare bounded score replies in Redis Lua's RESP2 and RESP3 modes."""
from contextlib import closing

from compat_support import compare_modes
from lua_boundary import server
from matrix import reference
from wire import Connection


def exercise(port, version):
    scores, wrong = "lua:scores", "lua:score:wrong"
    lib = ("#!lua name=score_lua\n"
           "redis.register_function{function_name='lua_score',"
           "callback=function(keys,args) redis.setresp(3);"
           "return redis.call('ZSCORE',keys[1],args[1]) end,flags={'no-writes'}}")
    with closing(Connection(port, version)) as client:
        assert client.request("ZADD", scores, "1.25", "one", "-2.5", "two",
                              "+inf", "infinite") == [":", "3"]
        assert client.request("SET", wrong, "not a sorted set") == ["+", "OK"]
        return [
            ("default score replies are strings and rank replies include score",
             client.request("EVAL_RO", """
                 local k=KEYS[1]
                 local s=redis.call('ZSCORE',k,'one')
                 local m=redis.call('ZMSCORE',k,'two','absent','one')
                 local r=redis.call('ZRANK',k,'one','WITHSCORE')
                 return {type(s),s,m[1],m[2]==false and 1 or 0,m[3],
                         r[1],r[2],redis.call('ZREVRANK',k,'absent','WITHSCORE')==false and 1 or 0}
             """, 1, scores)),
            ("RESP3 scores are double-tagged Lua tables",
             client.request("EVAL_RO", """
                 redis.setresp(3)
                 local k=KEYS[1]
                 local s=redis.call('ZSCORE',k,'one')
                 local m=redis.call('ZMSCORE',k,'two','absent','one')
                 local r=redis.call('ZREVRANK',k,'one','withscore')
                 local i=redis.call('ZSCORE',k,'infinite')
                 return {type(s),s.double*4,m[1].double*2,m[2]==nil and 1 or 0,
                         m[3].double*4,r[1],r[2].double*4,i.double==math.huge and 1 or 0,
                         redis.call('ZRANK',k,'absent','WITHSCORE')==nil and 1 or 0}
             """, 1, scores)),
            ("tagged score round-trips through the caller's RESP version",
             client.request("EVAL_RO", "redis.setresp(3); return redis.call('ZSCORE',KEYS[1],'two')",
                            1, scores)),
            ("wrong type stays observable",
             client.request("EVAL_RO", """
                 redis.setresp(3)
                 return string.sub(redis.pcall('ZSCORE',KEYS[1],'one').err,1,9)
             """, 1, wrong)),
            ("load score function", client.request("FUNCTION", "LOAD", lib)),
            ("native double round-trip in read-only function",
             client.request("FCALL_RO", "lua_score", 1, scores, "one")),
        ]


if __name__ == "__main__":
    compare_modes(__doc__, reference, server, exercise)
