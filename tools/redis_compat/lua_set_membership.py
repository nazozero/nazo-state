"""Compare bounded Redis SMISMEMBER inside read-only EVAL and FCALL."""
from compat_support import compare_modes
from lua_boundary import server
from matrix import reference
from wire import Connection

SOURCE = """local out=redis.call('SMISMEMBER',KEYS[1],ARGV[1],ARGV[2],ARGV[1])
local miss=redis.call('SMISMEMBER',KEYS[2],ARGV[1])
local err=redis.pcall('SMISMEMBER',KEYS[3],ARGV[1])
return {out,miss,type(err.err)=='string' and 1 or 0}"""
LIB = """#!lua name=setprobe
redis.register_function{function_name='setprobe',flags={'no-writes'},callback=function(KEYS,ARGV)
""" + SOURCE + "\nend}"
MEMBER = b"m\x00\xff"
EXPECTED = ["*", [["*", [[":","1"],[":","0"],[":","1"]]],
                  ["*", [[":","0"]]], [":","1"]]]

def exercise(port, version):
    c=Connection(port,version)
    try:
        assert c.request("SADD","s",MEMBER) == [":","1"]
        assert c.request("SET","v","wrong type") == ["+","OK"]
        args=(3,"s","missing","v",MEMBER,b"absent")
        eval_out=c.request("EVAL_RO",SOURCE,*args)
        assert eval_out==EXPECTED,eval_out
        assert c.request("FUNCTION","LOAD",LIB)==["$","setprobe".encode().hex()]
        func_out=c.request("FCALL_RO","setprobe",*args)
        assert func_out==EXPECTED,func_out
        return [eval_out,func_out,c.request("TYPE","v")]
    finally:
        c.close()

if __name__=="__main__":
    compare_modes(__doc__,reference,server,exercise)
