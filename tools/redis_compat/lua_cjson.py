#!/usr/bin/env python3
"""Compare the bounded standard-JSON subset with Redis in EVAL and FCALL."""
from compat_support import compare_modes
from lua_boundary import server
from matrix import reference
from wire import Connection

ENCODE = r"""
    return {cjson.encode(nil),cjson.encode({}),cjson.encode({[3]='x'}),
            cjson.encode(cjson.decode('[]')),cjson.encode(cjson.decode('{}')),
            cjson.encode('a/b'),cjson.encode('a'..string.char(0,127)),
            cjson.encode(1/3),cjson.encode(-tonumber('0')),cjson.encode(1e-7),cjson.encode(1e15),
            cjson.encode(1.2345678901234567),cjson.encode(0.00009999999999999998)}
"""
DECODE = r"""
    local a=cjson.decode('[null,{"b":null},true,1.25,"\u2603"]')
    return {type(a[1]),a[1]==cjson.null and 1 or 0,a[2].b==cjson.null and 1 or 0,
            a[3] and 1 or 0,cjson.encode(a[4]),a[5],cjson.decode('{"x":1,"x":2}').x,
            cjson.encode(cjson.decode('9007199254740993')),
            cjson.encode(cjson.decode('5969041082567650e190')),
            cjson.encode(cjson.decode('538453034295965e166')),
            cjson.encode(cjson.decode('5357147643883650e79')),
            cjson.encode(cjson.decode('[5969041082567650e190,{"n":538453034295965e166}]'))}
"""
REJECT = r"""
    return {pcall(cjson.encode,{[11]='x'}) and 1 or 0,
            pcall(cjson.encode,math.huge) and 1 or 0,
            pcall(cjson.encode,function() end) and 1 or 0,
            pcall(cjson.decode,'{bad}') and 1 or 0,
            pcall(cjson.encode) and 1 or 0}
"""


NEW = r"""
    local a=cjson.new()
    local b=a.new()
    a.encode=nil
    return {a~=b and 1 or 0,b~=cjson and 1 or 0,b.null==cjson.null and 1 or 0,
            a._NAME,b._VERSION,b.encode(b.decode('[1,null]')),cjson.encode(1/3)}
"""


def exercise(port, version):
    client = Connection(port, version)
    try:
        large_string = b'"' + b'x' * 140_000 + b'"'
        return [
            ("encode scalars, escapes and arrays", client.request("EVAL_RO", ENCODE, 0)),
            ("decode, null identity and numeric rounding", client.request("EVAL_RO", DECODE, 0)),
            ("new module table, metadata and shared null", client.request("EVAL_RO", NEW, 0)),
            ("documented error classes", client.request("EVAL_RO", REJECT, 0)),
            ("library cannot decode at registration", client.request("FUNCTION", "LOAD",
                "#!lua name=bad_cjson\nlocal n=cjson.decode('[]')\n"
                "redis.register_function('bad_cjson_probe',function() return n end)")[0]),
            ("register a callback using cjson", client.request("FUNCTION", "LOAD",
                "#!lua name=use_cjson\n"
                "redis.register_function{function_name='cjson_probe',flags={'no-writes'},"
                "callback=function(_,a) return cjson.encode(cjson.decode(a[1])) end} "
                "redis.register_function{function_name='cjson_length',flags={'no-writes'},"
                "callback=function(_,a) return #cjson.new().decode(a[1]) end}")),
            ("function roundtrip", client.request("FCALL_RO", "cjson_probe", 0, '[null,{"x":2}]')),
            ("two invocations have independent budgets",
                [client.request("FCALL_RO", "cjson_length", 0, large_string) for _ in range(2)]),
        ]
    finally:
        client.close()


if __name__ == "__main__":
    compare_modes(__doc__, reference, server, exercise)
