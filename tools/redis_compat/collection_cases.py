"""Basic collection options, typed errors and ordered mutations."""
def cases(v):
    a,b=f"c{v}/a",f"c{v}/b"
    for cmd in (
        ["DEL",a,b],["HMGET",a,"x","y"],["HSTRLEN",a,"x"],["HSETNX",a,"x","1"],["HSETNX",a,"x","9"],
        ["HINCRBY",a,"x","5"],["HINCRBY",a,"x","9223372036854775807"],["HINCRBYFLOAT",a,"f","2.5"],
        ["HINCRBYFLOAT",a,"f","-0.5"],["HMGET",a,"x","none","f"],["HSTRLEN",a,"x"],
        ["HKEYS",b],["HVALS",b],["DEL",a],
        ["LPUSHX",a,"x"],["RPUSHX",a,"x"],["LSET",a,0,"v"],["LINSERT",a,"BEFORE","x","v"],
        ["RPUSH",a,"a","b","c","b","a"],["LPOS",a,"b"],["LPOS",a,"b","RANK","-1","COUNT","0"],
        ["LPOS",a,"b","COUNT",0,"MAXLEN",2],["LINSERT",a,"AFTER","b","x"],["LSET",a,"-1","z"],
        ["LRANGE",a,0,-1],["LTRIM",a,1,-2],["LREM",a,-1,"b"],["LRANGE",a,0,-1],["LPOP",a,0],
        ["RPOP",a,2],["LPOP",a,4],["RPOP",a,4],["DEL",a],["SET",a,"wrong"],["LPOP",a,0],
        ["DEL",a,b],["SADD",a,"1","2"],["SMISMEMBER",a,"1","0","1"],["SADD",b,"2","3"],
        ["SINTERCARD","2",a,b],["SINTERCARD","2",a,b,"LIMIT","1"],["SUNIONSTORE",a,a,b],["SCARD",a],
        ["SMOVE",a,b,"1"],["SMOVE",a,b,"none"],["SINTERSTORE",a,a,b],["SCARD",a],
        ["SDIFFSTORE",a,a,b],["TYPE",a],["MULTI"],["SMOVE",b,a,"2"],["SINTERCARD",2,a,b],["EXEC"],
        ["HGET",a,"x"],["DEL",a,b],["MULTI"],["HSETNX",a,"x","3"],["HINCRBY",a,"x","2"],
        ["HMGET",a,"x","absent"],["RPUSHX",b,"absent"],["LPOP",b,"0"],["EXEC"],["DEL",a,b],
    ):
        yield "hash list set options",cmd

    z=f"c{v}/z"
    for cmd in (
        ["DEL",z],["ZRANK",z,"a"],["ZRANK",z,"a","WITHSCORE"],["ZADD",z,"NX","CH",1,"a",2,"b"],
        ["ZADD",z,"NX",9,"a"],["ZADD",z,"XX","GT","CH",3,"a",1,"b"],["ZINCRBY",z,-1,"a"],
        ["ZADD",z,"XX","LT","INCR",-1,"a"],["ZADD",z,"NX","INCR",8,"a"],["ZADD",z,0,"c",4,"d"],
        ["ZMSCORE",z,"a","absent","b"],["ZRANK",z,"b","WITHSCORE"],["ZREVRANK",z,"a"],
        ["ZRANGE",z,"(0","+inf","BYSCORE","REV"],["ZRANGE",z,"+inf","(0","BYSCORE","REV","WITHSCORES"],
        ["ZRANGEBYSCORE",z,"(0",4,"LIMIT",1,2,"WITHSCORES"],["ZCOUNT",z,0,"(4"],
        ["ZRANGE",z,0,-1,"WITHSCORES"],["ZREMRANGEBYRANK",z,0,0],["ZPOPMIN",z],["ZPOPMAX",z,1],
        ["ZADD",z,1,"a",1,"b",1,"c"],["ZLEXCOUNT",z,"[b","+"],["ZRANGE",z,"[a","[c","BYLEX"],
        ["ZREMRANGEBYLEX",z,"[b","[c"],["ZREMRANGEBYSCORE",z,1,5],["TYPE",z],
        ["MULTI"],["ZADD",z,"NX","INCR",1,"x"],["ZINCRBY",z,2,"x"],["ZPOPMAX",z,3],["EXEC"],
        ["DEL",z]
    ):
        yield "sorted set options",cmd

    a, b, dest, missing = (f"p{v}:zcombine:{name}" for name in ("a", "b", "d", "missing"))
    for command in (["DEL", a, b, dest], ["ZADD", a, 1, "a", 2, "b", "inf", "infinite"],
                    ["ZADD", b, 3, "b", 4, "c", "-inf", "infinite"]):
        yield "sorted set combination", command
    for verb in ("ZUNION", "ZINTER", "ZDIFF"):
        for tail in ([], ["WITHSCORES"], ["AGGREGATE", "COUNT", "WITHSCORES"],
                     ["WEIGHTS", 0, 2, "AGGREGATE", "SUM", "WITHSCORES"],
                     ["WEIGHTS", -1, 2, "AGGREGATE", "MIN", "WITHSCORES"],
                     ["AGGREGATE", "MAX", "WITHSCORES"]):
            yield "sorted set combination", [verb, 2, a, b, *tail]
        for command in ([verb, 0, a], [verb, 3, a, b], [verb, 1, missing], [verb, 2, a, a, "WITHSCORES"],
                        [verb+"STORE", dest, 2, a, b], ["ZRANGE", dest, 0, -1, "WITHSCORES"]):
            yield "sorted set combination", command
    for command in (["ZINTERCARD", 2, a, b], ["ZINTERCARD", 2, a, b, "LIMIT", 1],
                    ["ZINTERCARD", 2, a, b, "LIMIT", -1], ["ZINTERCARD", 2, a, b, "LIMIT", 0],
                    ["DEL", b], ["SADD", b, "a", "d"], ["ZUNION", 2, a, b, "WITHSCORES"],
                    ["ZINTER", 2, a, b, "AGGREGATE", "COUNT", "WITHSCORES"],
                    ["MULTI"], ["ZUNIONSTORE", a, 2, a, b, "WEIGHTS", 2, 3],
                    ["ZDIFFSTORE", b, 2, a, b], ["ZRANGE", b, 0, -1, "WITHSCORES"], ["EXEC"],
                    ["SET", b, "wrong"], ["ZUNION", 2, a, b, "invalid"],
                    ["ZINTERSTORE", dest, 2, missing, b], ["ZRANGE", dest, 0, -1, "WITHSCORES"],
                    ["DEL", a, b, dest], ["SADD", a, "x", "y"], ["SADD", b, "y", "z"],
                    ["SUNIONCARD", 2, a, b], ["SDIFFCARD", 2, a, b],
                    ["SUNIONCARD", 2, a, b, "LIMIT", 1], ["SDIFFCARD", 2, a, b, "LIMIT", 1],
                    ["DEL", a, b, dest]):
        yield "sorted set combination", command
