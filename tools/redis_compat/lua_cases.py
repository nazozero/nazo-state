"""Typed Lua and transaction replies suitable for bytewise RESP comparison."""
import hashlib


def cases(protocol):
    prefix = f"lua{protocol}:"
    value = prefix + "value"
    code = "return {KEYS[1],ARGV[1],redis.call('GET',KEYS[1])}"
    digest = hashlib.sha1(code.encode()).hexdigest()
    library = f"library{protocol}"
    function = f"read{protocol}"
    source = (f"#!lua name={library}\nredis.register_function{{function_name='{function}', "
              "callback=function(keys,args) return redis.call('GET',keys[1]) end,"
              "description='read a value',flags={'no-writes'}}")
    for request in [
        ["SET", value, b"v\x00x"], ["SCRIPT", "FLUSH"], ["SCRIPT", "EXISTS", digest],
        ["SCRIPT", "LOAD", code], ["SCRIPT", "EXISTS", digest], ["EVALSHA", digest, 1, value, "xyz"],
        ["EVAL", "redis.call('SET',ARGV[1],ARGV[2]); return redis.call('GET',ARGV[1])",0,value,"dyn"],
        ["EVAL", "return redis.error_reply('bad')",0], ["EVAL", "return redis.pcall('notacommand')",0],
        ["EVAL", "return redis.call('notacommand')",0], ["EVAL", "this is not lua",0],
        ["EVAL", "redis.setresp(3); return {true,false,{double=1.25},{map={a='x'}},{set={b=true}}}",0],
        ["EVAL_RO", "return redis.call('SET',KEYS[1],'no')",1,value],
        ["FUNCTION","LOAD",source], ["FCALL_RO",function,1,value],
        ["FUNCTION","LIST","LIBRARYNAME",library,"WITHCODE"],
        ["MULTI"],["EVALSHA",digest,1,value,"arg"],["EVAL","return 3",0],["EXEC"],
        ["FUNCTION","DELETE",library],["FCALL",function,0],["SCRIPT","KILL"],["FUNCTION","KILL"],
        ["SCRIPT","FLUSH","SYNC"],["EVALSHA",digest,0],
    ]:
        yield "Lua VM, script cache and function libraries", request
    dynamic_library = f"dynamiclib{protocol}"
    dynamic_function = f"dynamic{protocol}"
    captured = (f"#!lua name={dynamic_library}\nlocal calls=0; "
                f"redis.register_function('{dynamic_function}',function(keys,args) "
                "calls=calls+1; for i=1,96 do redis.call('INCR',args[1]..i) end; return calls end)")
    for request in [
        ["EVAL", "local a={'RPUSH',ARGV[1]}; for i=1,200 do a[#a+1]=i end; return redis.call(unpack(a))", 0, prefix+"wide"],
        ["LLEN", prefix+"wide"],
        ["EVAL", "redis.call('SELECT',2); redis.call('SET',ARGV[1],'selected'); return redis.call('GET',ARGV[1])", 0, prefix+"selected"],
        ["GET", prefix+"selected"], ["SELECT",2], ["GET",prefix+"selected"], ["SELECT",0],
        ["EVAL", "return {redis.pcall('CONFIG','GET','databases'),redis.pcall('SCRIPT','FLUSH')}",0],
        ["FUNCTION","LOAD",captured],
        ["FCALL",dynamic_function,0,prefix+"computed:"],
        ["MULTI"], ["FCALL",dynamic_function,0,prefix+"computed:"],
        ["EVAL", "redis.call('PSETEX',ARGV[1],10000,'v'); return redis.call('PTTL',ARGV[1])",0,prefix+"expiry"],
        ["GET",prefix+"computed:96"],["EXEC"],
        ["FCALL",dynamic_function,0,prefix+"computed:"],
        ["MGET",prefix+"computed:1",prefix+"computed:96"],
        ["FUNCTION","DELETE",dynamic_library],
    ]:
        yield "single-execution Lua dynamic keys and database selection", request
    for request in [
        ["WAIT",0,1],["WAIT",-1,1],["WAIT",1,1],["WAIT","x",1],["WAIT",1,"-1"],
        ["WAITAOF",0,0,0],["WAITAOF",0,1,1],["WAITAOF",1,0,0],
        ["MULTI"],["WAIT",5,0],["WAITAOF",0,2,0],["EXEC"],
    ]:
        yield "standalone replication acknowledgements", request
