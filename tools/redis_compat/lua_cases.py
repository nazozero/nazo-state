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
    for request in [
        ["WAIT",0,1],["WAIT",-1,1],["WAIT",1,1],["WAIT","x",1],["WAIT",1,"-1"],
        ["WAITAOF",0,0,0],["WAITAOF",0,1,1],["WAITAOF",1,0,0],
        ["MULTI"],["WAIT",5,0],["WAITAOF",0,2,0],["EXEC"],
    ]:
        yield "standalone replication acknowledgements", request
