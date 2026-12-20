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


def precision(port, version):
    a, b = Connection(port, version), Connection(port, version)
    library = ("#!lua name=prec_{}\nredis.register_function('prec_{}',function(_,a) "
               "if a[1] then cjson.encode_number_precision(a[1]) end; "
               "return cjson.encode(1/3) end)")
    def observe(client, command, *args):
        return client.request(command, *args)

    try:
        probe = "return {cjson.encode_number_precision(),cjson.encode(1/3),cjson.encode(99999.99)}"
        return [
            ("set and apply precision", observe(a, "EVAL",
                "return {cjson.encode_number_precision(5),cjson.encode(1/3)}", 0)),
            ("precision shared across EVAL connections", observe(b, "EVAL", probe, 0)),
            ("new instances have independent precision", observe(b, "EVAL",
                "local x=cjson.new(); return {x.encode_number_precision(),"
                "x.encode_number_precision('3'),x.encode(1/3),cjson.encode(1/3),"
                "pcall(x.encode_number_precision,0) and 1 or 0,"
                "pcall(x.encode_number_precision,15) and 1 or 0}", 0)),
            ("precision one and signed zero", observe(b, "EVAL",
                "local x=cjson.new(); return {x.encode_number_precision(1),x.encode(0),"
                "x.encode(-tonumber('0')),x.encode(9.99),x.encode(0.000091)}", 0)),
            ("register precision function A", observe(a, "FUNCTION", "LOAD", library.format("a","a"))),
            ("register precision function B", observe(b, "FUNCTION", "LOAD", library.format("b","b"))),
            ("FCALL starts independent of EVAL", observe(a, "FCALL", "prec_a", 0)),
            ("set precision from function", observe(a, "FCALL", "prec_a", 0, "7")),
            ("precision shared across libraries", observe(b, "FCALL", "prec_b", 0)),
            ("FCALL precision leaves EVAL alone", observe(a, "EVAL", probe, 0)),
            ("flush scripts", observe(b, "SCRIPT", "FLUSH", "SYNC")),
            ("SCRIPT FLUSH resets EVAL precision", observe(a, "EVAL", probe, 0)),
            ("SCRIPT FLUSH leaves function precision alone", observe(b, "FCALL", "prec_b", 0)),
            ("flush functions", observe(a, "FUNCTION", "FLUSH", "SYNC")),
            ("register after flush", observe(b, "FUNCTION", "LOAD", library.format("a","a"))),
            ("FUNCTION FLUSH resets precision", observe(a, "FCALL", "prec_a", 0)),
            ("set EVAL precision before ASYNC flush", observe(a, "EVAL",
                "return cjson.encode_number_precision(5)", 0)),
            ("set function precision before ASYNC flush", observe(a, "FCALL", "prec_a", 0, "7")),
            ("flush scripts asynchronously", observe(b, "SCRIPT", "FLUSH", "ASYNC")),
            ("SCRIPT FLUSH ASYNC resets EVAL precision at ACK", observe(a, "EVAL", probe, 0)),
            ("SCRIPT FLUSH ASYNC leaves function precision alone", observe(b, "FCALL", "prec_a", 0)),
            ("set EVAL precision again", observe(a, "EVAL",
                "return cjson.encode_number_precision(5)", 0)),
            ("flush functions asynchronously", observe(b, "FUNCTION", "FLUSH", "ASYNC")),
            ("register after ASYNC flush", observe(a, "FUNCTION", "LOAD", library.format("b","b"))),
            ("FUNCTION FLUSH ASYNC resets function precision at ACK", observe(b, "FCALL", "prec_b", 0)),
            ("FUNCTION FLUSH ASYNC leaves EVAL precision alone", observe(a, "EVAL", probe, 0)),
        ]
    finally:
        a.close()
        b.close()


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
        ] + precision(port, version)
    finally:
        client.close()


if __name__ == "__main__":
    compare_modes(__doc__, reference, server, exercise)
