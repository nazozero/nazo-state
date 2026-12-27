#!/usr/bin/env python3
"""Compare the bounded standard-JSON subset with Redis in EVAL and FCALL."""
from compat_support import compare_modes, wire_text
from lua_boundary import server
from matrix import reference
from wire import Connection

ENCODE = r"""
    return {cjson.encode(nil),cjson.encode({}),cjson.encode({[3]='x'}),
            cjson.encode(cjson.decode('[]')),cjson.encode(cjson.decode('{}')),
            cjson.encode('a/b'),cjson.encode('a'..string.char(0,127)),
            cjson.encode(1/3),cjson.encode(-tonumber('0.0')),cjson.encode(1e-7),cjson.encode(1e15),
            cjson.encode(1.2345678901234567),cjson.encode(0.00009999999999999998)}
"""
DECODE = r"""
    local a=cjson.decode([=[[null,{"b":null},true,1.25,"\u2603"]]=])
    return {type(a[1]),a[1]==cjson.null and 1 or 0,a[2].b==cjson.null and 1 or 0,
            a[3] and 1 or 0,cjson.encode(a[4]),a[5],cjson.decode('{"x":1,"x":2}').x,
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
                "x.encode(-tonumber('0.0')),x.encode(9.99),x.encode(0.000091)}", 0)),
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


def sparse(port, version):
    a, b = Connection(port, version), Connection(port, version)
    probe = ("local on,r,s=cjson.encode_sparse_array(); "
             "return {on and 1 or 0,r,s,pcall(cjson.encode,{[11]='x'}) and 1 or 0}")
    set_on = "cjson.encode_sparse_array('on',2,10); return cjson.encode({[11]='x'})"
    lib = ("#!lua name=sparse_cfg\nredis.register_function('sparse_cfg',function(_,args) "
           "if args[1] then cjson.encode_sparse_array(true,2,10) end; " + probe + " end)")
    try:
        return [
            ("default sparse settings", a.request("EVAL_RO", probe, 0)),
            ("sparse array converts to object", a.request("EVAL", set_on, 0)),
            ("sparse config shared across connections", b.request("EVAL_RO", probe, 0)),
            ("new instance permits holes when ratio is zero", b.request("EVAL_RO",
                "local x=cjson.new(); x.encode_sparse_array(nil,'0',0); "
                "return {x.encode({[11]='x'}),cjson.encode({[11]='x'})}", 0)),
            ("safe threshold is inclusive", b.request("EVAL_RO",
                "local x=cjson.new(); x.encode_sparse_array(false,2,11); "
                "return {x.encode({[11]='x'}),pcall(x.encode,{[12]='x'}) and 1 or 0}", 0)),
            ("invalid option preserves earlier updates", b.request("EVAL_RO",
                "local x=cjson.new(); local ok=pcall(x.encode_sparse_array,true,-1); "
                "local on,r,s=x.encode_sparse_array(); return {ok and 1 or 0,on and 1 or 0,r,s}", 0)),
            ("register independent function config", a.request("FUNCTION", "LOAD", lib)),
            ("function config starts at defaults", a.request("FCALL", "sparse_cfg", 0)),
            ("set function sparse config", b.request("FCALL", "sparse_cfg", 0, "on")),
            ("SCRIPT FLUSH resets only script config", a.request("SCRIPT", "FLUSH", "ASYNC")),
            ("script config default after reset", b.request("EVAL_RO", probe, 0)),
            ("function config is unchanged", a.request("FCALL", "sparse_cfg", 0)),
            ("FUNCTION FLUSH resets only function config", b.request("FUNCTION", "FLUSH", "ASYNC")),
            ("register after function config reset", a.request("FUNCTION", "LOAD", lib)),
            ("function config default after reset", b.request("FCALL", "sparse_cfg", 0)),
        ]
    finally:
        a.close()
        b.close()


def depth(port, version):
    a, b = Connection(port, version), Connection(port, version)
    probe = "return {cjson.encode_max_depth(),cjson.decode_max_depth()}"
    lib = ("#!lua name=depth_cfg\nredis.register_function('depth_cfg',function(_,a) "
           "if a[1] then cjson.encode_max_depth('2'); cjson.decode_max_depth(3) end; "
           + probe + " end)")
    try:
        return [
            ("depth defaults", a.request("EVAL_RO", probe, 0)),
            ("set both depth options", a.request("EVAL",
                "return {cjson.encode_max_depth(1),cjson.decode_max_depth('2')}", 0)),
            ("depth shared across script connections", b.request("EVAL_RO", probe, 0)),
            ("encode counts containers, not leaves", b.request("EVAL_RO",
                "return {cjson.encode({1}),cjson.encode({}),"
                "pcall(cjson.encode,{{}}) and 1 or 0,pcall(cjson.encode,{a={}}) and 1 or 0}", 0)),
            ("decode nested array and object boundaries", b.request("EVAL_RO",
                "local x=cjson.decode('[{\"a\":1}]'); "
                "return {x[1].a,#cjson.decode('[]'),"
                "pcall(cjson.decode,'[{\"a\":[]}]') and 1 or 0,"
                "pcall(cjson.decode,'[[[]]]') and 1 or 0}", 0)),
            ("new has independent settings; invalid arguments rejected", b.request("EVAL_RO",
                "local x=cjson.new(); return {x.encode_max_depth(nil),x.decode_max_depth(),"
                "pcall(x.encode_max_depth,0) and 1 or 0,"
                "pcall(x.decode_max_depth,2147483648) and 1 or 0,"
                "pcall(x.encode_max_depth,1,2) and 1 or 0,cjson.encode_max_depth()}", 0)),
            ("load depth callback", a.request("FUNCTION", "LOAD", lib)),
            ("function begins independent of script", b.request("FCALL", "depth_cfg", 0)),
            ("set function depth", b.request("FCALL", "depth_cfg", 0, "set")),
            ("flush script depth", a.request("SCRIPT", "FLUSH", "SYNC")),
            ("script depth reset", b.request("EVAL_RO", probe, 0)),
            ("function depth retained", a.request("FCALL", "depth_cfg", 0)),
            ("flush function depth", b.request("FUNCTION", "FLUSH", "ASYNC")),
            ("reload depth callback", a.request("FUNCTION", "LOAD", lib)),
            ("function depth reset", b.request("FCALL", "depth_cfg", 0)),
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
            ("exact 64-bit JSON integer", client.request("EVAL_RO",
                "return cjson.encode(cjson.decode('9007199254740993'))", 0)),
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
        ] + precision(port, version) + sparse(port, version) + depth(port, version)
    finally:
        client.close()


if __name__ == "__main__":
    compare_modes(__doc__, reference, server, exercise, language_differences={
        "exact 64-bit JSON integer": (wire_text("9.007199254741e+15"), wire_text("9007199254740993")),
    })
