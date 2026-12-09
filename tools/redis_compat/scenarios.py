"""Ordered client operations with deterministic keys and wire replies."""


def commands_for(version):
    from bitmap_cases import cases as bitmap_cases
    yield from bitmap_cases(version)
    from server_cases import cases as server_cases
    yield from server_cases(version)
    from catalog_cases import cases as catalog_cases
    yield from catalog_cases(version)
    from database_cases import cases as database_cases
    yield from database_cases(version)
    from hybrid_cases import cases as hybrid_cases
    yield from hybrid_cases(version)
    from suggestion_cases import cases as suggestion_cases
    yield from suggestion_cases(version)
    from lua_libraries import cases as lua_library_cases
    yield from lua_library_cases(version, extended=False)
    from hash_expiry import cases as hash_expiry_cases
    for request in hash_expiry_cases(version):
        yield "hash field expiry and fixed command clocks", request
    from set_expiry import cases as set_expiry_cases
    for request in set_expiry_cases(version):
        unordered = request[0] in ("SMEMBERS", "SUNION", "SINTER", "SDIFF")
        yield ("set member expiry unordered output" if unordered
               else "set member expiry and fixed command clocks"), request
    from probabilistic_cases import cases as probabilistic_cases
    for request in probabilistic_cases(version):
        yield "probabilistic native values and options", request
    from string_cases import cases as string_cases
    yield from string_cases(version)
    from array_cases import cases as array_cases
    yield from array_cases(version)
    from sort_cases import cases as sort_cases
    yield from sort_cases(version)
    from blocking_collections import cases as blocking_cases
    yield from blocking_cases(version)
    from core_cases import cases as core_cases
    yield from core_cases(version)
    from json_cases import json_cases
    yield from json_cases(f"p{version}:json")
    from json_typed_cases import cases as json_typed_cases
    yield from json_typed_cases(version)
    prefix = f"p{version}:"
    def key(s):
        return prefix + s
    for request in [
        ["CONFIG", "GET", "databases"], ["SELECT"], ["SELECT", "0", "1"],
        ["SELECT", "15"], ["SET", key("db"), "fifteen"],
        *[["SELECT", i] for i in ("-1", "16", "01", "-0", "+1", "2147483648", "9223372036854775808")],
        ["GET", key("db")], ["SELECT", "0"], ["GET", key("db")],
        ["MULTI"], ["SET", key("tx"), "zero"], ["SELECT", "15"], ["GET", key("tx")],
        ["SET", key("tx"), "fifteen"], ["SELECT", "16"], ["GET", key("tx")],
        ["EXEC"], ["GET", key("tx")], ["SELECT", "0"], ["GET", key("tx")],
    ]:
        yield "database limits and transaction selection", request
    for request in [
        ["SET", key("ttl"), "v"], ["MULTI"], ["PEXPIRE", key("ttl"), "200000", "NX"],
        ["PERSIST", key("ttl")], ["GETEX", key("ttl"), "EX", "300"],
        ["EXPIRE", key("ttl"), "0", "LT"], ["GET", key("ttl")], ["EXEC"], ["EXISTS", key("ttl")],
        ["WATCH", key("ttl")], ["SET", key("ttl"), "w"], ["MULTI"], ["GET", key("ttl")], ["EXEC"],
    ]:
        yield "expiry visibility and WATCH", request
    k = key("s")
    for request in [
        ["XADD", k, "1-0", "f", "one"], ["XADD", k, "2-0", "f", "two"],
        ["XGROUP", "CREATE", k, "g", "0"], ["XREADGROUP", "GROUP", "g", "a", "STREAMS", k, ">"],
        ["XNACK", k, "g", "FIFO", "IDS", "1", "1-0"],
        ["XCLAIM", k, "g", "b", "0", "1-0", "JUSTID"], ["XACK", k, "g", "1-0"],
        ["XTRIM", k, "MINID", "=", "2-0"], ["XADD", k, "MAXLEN", "=", "1", "3-0", "f", "three"],
        ["XRANGE", k, "-", "+"], ["XREVRANGE", k, "+", "-"], ["XREAD", "BLOCK", "1", "STREAMS", k, "0-0"],
    ]:
        yield "stream delivery trimming and references", request
    v = key("vectors")
    for request in [
        ["VADD", v, "VALUES", "2", "1", "0", "e", "NOQUANT", "SETATTR", '{"x":1}'],
        ["VADD", v, "VALUES", "2", "0", "1", "f"], ["TYPE", v], ["VCARD", v], ["VDIM", v],
        ["VISMEMBER", v, "e"], ["VGETATTR", v, "e"], ["VSETATTR", v, "e", '{"x":2}'],
        ["VRANGE", v, "-", "+"], ["VSIM", v, "ELE", "e", "WITHSCORES", "FILTER", ".x == 2"],
        ["VREM", v, "e"], ["VREM", v, "f"], ["TYPE", v],
    ]:
        yield "vector set operations", request
    for label, requests in [
        ("strings", [["SET", key("bin"), b"\x00\xff"], ["GET", key("bin")], ["GETRANGE", key("bin"), "0", "0"],
                     ["APPEND", key("bin"), "z"], ["SET", key("bin"), "y", "NX", "GET"],
                     ["MSET", key("a"), "1", key("b"), "2"], ["MGET", key("b"), key("a"), key("none")],
                     ["INCRBY", key("a"), "-2"], ["GETDEL", key("b")]]),
        ("hash", [["HSET", key("h"), "x", "v"], ["HGET", key("h"), "x"], ["HLEN", key("h")],
                  ["HEXISTS", key("h"), "missing"], ["GET", key("h")], ["HDEL", key("h"), "x"]]),
        ("list", [["RPUSH", key("l"), "a", "b"], ["BLMOVE", key("l"), key("m"), "RIGHT", "LEFT", "0"],
                  ["LRANGE", key("m"), "0", "-1"], ["LPOP", key("l")]]),
        ("set", [["SADD", key("set"), "a", "b"], ["SCARD", key("set")], ["SISMEMBER", key("set"), "b"]]),
        ("sorted set", [["ZADD", key("z"), "2", "b", "1", "a"], ["ZRANGE", key("z"), "0", "-1", "WITHSCORES"]]),
        ("bitmap", [["SETBIT", key("bits"), "7", "1"], ["GETBIT", key("bits"), "7"], ["BITCOUNT", key("bits")]]),
        ("pubsub", [["PUBLISH", key("channel"), "payload"]]),
        ("hyperloglog", [["PFADD", key("hll"), "x"], ["PFCOUNT", key("hll")]]),
        ("geospatial", [["GEOADD", key("geo"), "114.05", "22.55", "sz"], ["GEODIST", key("geo"), "sz", "sz", "km"]]),
        ("lua", [["EVAL", "return {KEYS[1],ARGV[1],redis.call('GET',KEYS[1])}", "1", key("a"), "xyz"],
                 ["SCRIPT", "EXISTS", "0000000000000000000000000000000000000000"],
                 ["FCALL", "missing", "0"]]),
        ("JSON", [["JSON.SET", key("doc"), "$", '{"x":[7,9]}'], ["JSON.GET", key("doc"), "$.x[1]"],
                  ["JSON.TYPE", key("doc"), "$.x"], ["JSON.ARRLEN", key("doc"), "$.x"], ["TYPE", key("doc")]]),
        ("search", [["FT.CREATE", key("idx"), "ON", "HASH", "PREFIX", "1", key("docs/"), "SCHEMA", "text", "TEXT"],
                    ["FT.SEARCH", key("idx"), "*", "NOCONTENT"], ["FT.DROPINDEX", key("idx")]]),
        ("search vector", [["FT.CREATE", key("vidx"), "ON", "HASH", "PREFIX", "1", key("vec/"), "SCHEMA",
                            "v", "VECTOR", "HNSW", "6", "TYPE", "FLOAT32", "DIM", "2", "DISTANCE_METRIC", "COSINE"],
                           ["FT.SEARCH", key("vidx"), "*=>[KNN 1 @v $q]", "PARAMS", "2", "q", b"\0\0\x80?\0\0\0\0",
                            "NOCONTENT", "DIALECT", "2"], ["FT.DROPINDEX", key("vidx")]]),
        ("time series", [["TS.CREATE", key("ts"), "RETENTION", "60000"], ["TS.ADD", key("ts"), "123", "9.5"],
                         ["TS.RANGE", key("ts"), "-", "+"], ["TS.GET", key("ts")]]),
        ("probabilistic", [["BF.ADD", key("bf"), "x"], ["BF.EXISTS", key("bf"), "x"],
                           ["CF.ADD", key("cf"), "x"], ["CF.EXISTS", key("cf"), "x"],
                           ["CMS.INITBYDIM", key("cms"), "16", "2"], ["TOPK.RESERVE", key("top"), "2"],
                           ["TDIGEST.CREATE", key("td")]]),
        ("replication", [["WAIT", "0", "1"]]),
    ]:
        for request in requests:
            yield label, request

    from vector_cases import cases
    yield from cases(version)

    from lua_cases import cases as lua_cases
    yield from lua_cases(version)

    from search_cases import cases as search_cases
    yield from search_cases(version)
    from legacy_search_cases import cases as legacy_search_cases
    yield from legacy_search_cases(version)
    from search_numeric_cases import cases as search_numeric_cases
    yield from search_numeric_cases(version)
    from search_scope_cases import cases as search_scope_cases
    yield from search_scope_cases(version)
    from search_move_cases import cases as search_move_cases
    yield from search_move_cases(version)
    from search_json_cases import cases as search_json_cases
    yield from search_json_cases(version)
    from search_catalog_cases import cases as search_catalog_cases
    yield from search_catalog_cases(version)

    from timeseries_cases import cases as timeseries_cases
    yield from timeseries_cases(version)

    a, b = key("transferA"), key("transferB")
    for cmd in (
        ["DEL",a,b],["RENAME",a,a],["RENAMENX",a,a],["COPY",a,a],["MOVE",a,"0"],
        ["MSETNX",a,"1",a,"2"],["GET",a],["MSETNX",b,"3",a,"2"],["GET",b],
        ["RENAME",a,a],["RENAMENX",a,a],["EXPIREAT",a,"2000000000"],["COPY",a,b],
        ["EXPIRETIME",b],["COPY",a,b],["COPY",a,b,"REPLACE"],["RENAMENX",a,b],["RENAME",a,b],
        ["TOUCH",a,b,b],["COPY",b,b,"DB","1"],["MOVE",b,"1"],["SELECT","1"],["GET",b],["EXPIRETIME",b],
        ["UNLINK",b,b],["SELECT","0"],["MULTI"],["MOVE",b,"1"],["SELECT","1"],["GET",b],
        ["COPY",b,a,"DB","0"],["SELECT","0"],["GET",a],["EXEC"],["EXPIRETIME",a],["DEL",a,b]
    ):
        yield "key transfer and conditional write",cmd

    a,b=key("cas1"),key("cas2")
    for cmd in (["DEL",a,b],["DIGEST",a],["SET",a,"abc","IFNE","abc"],["DIGEST",a],
                ["SET",a,"xyz","IFDEQ","78AF5F94892F3950","GET"],["DIGEST",a],
                ["SET",a,"p","IFEQ","abc"],["SET",a,"p","IFNE","abc"],["SET",a,"p","IFDNE","invalid"],
                ["DELEX",a,"bogus","x"],["DELEX",a,"IFEQ","p"],["DELEX",a,"bad","not checked"],
                ["MSETEX","0",a,"0"],["MSETEX","2",a,"missing"],["MSETEX","2",a,"v",b,"w","NX","EXAT","2000000000"],
                ["MSETEX","2",a,"v2",b,"w2","XX","KEEPTTL"],["EXPIRETIME",a],["MGET",a,b],
                ["MULTI"],["MSETEX","2",a,"w",b,"v","XX","PXAT","2000000000123"],["DELEX",a,"IFNE","v"],
                ["DIGEST",b],["EXEC"],["PEXPIRETIME",b],["DEL",a,b]):
        yield "conditional strings and digest",cmd

    from collection_cases import cases as collection_cases
    yield from collection_cases(version)

    for setup, mutate in (
        (["SET",key("watch"),"abc"],["APPEND",key("watch"),""]),
        (["HSET",key("watch"),"f","1"],["HSET",key("watch"),"f","1"]),
        (["HSET",key("watch"),"f","1"],["HINCRBY",key("watch"),"f","0"]),
        (["HSET",key("watch"),"f","1"],["HINCRBYFLOAT",key("watch"),"f","0"]),
        (["RPUSH",key("watch"),"a"],["LSET",key("watch"),"0","a"]),
        (["RPUSH",key("watch"),"a"],["LTRIM",key("watch"),"0","-1"]),
        (["SADD",key("watch"),"a"],["SADD",key("watch"),"a"]),
        (["ZADD",key("watch"),"1","a"],["ZADD",key("watch"),"1","a"]),
    ):
        for cmd in (["DEL",key("watch")],setup,["WATCH",key("watch")],mutate,["MULTI"],["PING"],["EXEC"]):
            yield "WATCH unchanged values",cmd

    g=key("geo2")
    for cmd in (
        ["DEL",g],["GEOADD",g,13.361389,38.115556,"Palermo",15.087269,37.502669,"Catania"],
        ["GEOPOS",g,"Palermo","absent","Catania"],["GEOHASH",g,"Palermo","Catania","absent"],
        ["GEODIST",g,"Palermo","Catania","km"],["GEODIST",g,"Palermo","Catania","mi"],
        ["GEOADD",g,"NX","CH",13.5,38.1,"Palermo"],["GEOADD",g,"XX","CH",13.5,38.1,"Palermo"],
        ["GEOSEARCH",g,"FROMMEMBER","Palermo","BYRADIUS",200,"km","ASC","WITHDIST","WITHHASH"],
        ["GEOSEARCH",g,"FROMLONLAT",15,37,"BYBOX",400,400,"km","ASC","WITHCOORD","COUNT",1],
        ["MULTI"],["GEOADD",g,0,0,"origin"],["GEODIST",g,"origin","origin"],["EXEC"],["DEL",g]
    ):
        yield "geospatial options",cmd

    h,j=key("hll2"),key("hll3")
    for cmd in (
        ["DEL",h,j],["PFADD",h],["GET",h],["PFADD",h,"a","b","c"],["GET",h],["WATCH",h],
        ["PFCOUNT",h],["GET",h],["MULTI"],["PING"],["EXEC"],["PFADD",j,"c","d"],
        ["PFCOUNT",h,j],["PFMERGE",h,j],["PFCOUNT",h],["SET",j,"invalid"],["PFADD",j,"x"],
        ["PFCOUNT",j],["MULTI"],["PFADD",h,"e"],["PFCOUNT",h],["EXEC"],["DEL",h,j]
    ):
        yield "HyperLogLog sparse format and union",cmd

    bit,other,dest=key("field"),key("fieldb"),key("fielddest")
    for cmd in (
        ["DEL",bit,other,dest],["BITFIELD",bit,"SET","i8",0,127,"GET","i8",0,"INCRBY","i8",0,1],
        ["BITFIELD",bit,"OVERFLOW","SAT","INCRBY","i8",0,-1,"OVERFLOW","FAIL","INCRBY","i8",0,-1,"GET","u8",0],
        ["BITFIELD",bit,"SET","u4","#3",12,"GET","i4","#3"],["GET",bit],["BITCOUNT",bit],["BITCOUNT",bit,1,12,"BIT"],
        ["BITPOS",bit,0],["BITPOS",bit,1,1,-1,"BIT"],["BITPOS",bit,0,2,4],
        ["BITFIELD_RO",bit,"GET","u4","#3"],["BITFIELD_RO",bit,"SET","u4",0,2],["BITFIELD",bit],
        ["SET",other,bytes([0xf0,0xff])],["BITOP","AND",dest,bit,other],["GET",dest],
        ["BITOP","DIFF",dest,bit,other],["GET",dest],["BITOP","DIFF1",dest,bit,other],["GET",dest],
        ["BITOP","ANDOR",dest,bit,other],["GET",dest],["BITOP","ONE",dest,bit,other,bit],["GET",dest],
        ["MULTI"],["BITOP","NOT",dest,bit],["BITFIELD",dest,"GET","i8",0],["EXEC"],["DEL",bit,other,dest]
    ):
        yield "bitmap fields ranges and operations",cmd
