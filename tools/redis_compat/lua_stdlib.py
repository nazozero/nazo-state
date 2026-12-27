#!/usr/bin/env python3
"""Compare shared string helpers and exact engine-specific language semantics."""
from compat_support import compare_modes, wire_array, wire_integer, wire_text
from lua_boundary import server
from matrix import reference
from wire import Connection


def exercise(port, version):
    client = Connection(port, version)
    try:
        return [
            ("binary string and both call forms", client.request("EVAL_RO",
                "return {string.rep(ARGV[1],3),ARGV[1]:rep(2)}", 0, b'a\x00\xff')),
            ("empty, zero and negative", client.request("EVAL_RO",
                "return {string.rep('',5),string.rep('a',0),string.rep('b',-2)}", 0)),
            ("integer coercion and separator", client.request("EVAL_RO",
                "return {string.rep(12,'2'),string.rep('x','0x3'),string.rep('q',2,'-')}", 0)),
            ("fractional count", client.request("EVAL_RO",
                "local ok,r=pcall(string.rep,12,'2.9'); return {ok and 1 or 0, ok and r or ''}", 0)),
            ("argument type rejection", client.request("EVAL_RO",
                "return {pcall(string.rep,{},2) and 1 or 0,pcall(string.rep,'x',{}) and 1 or 0,"
                "pcall(string.rep,'x') and 1 or 0,pcall(string.rep,'x','bad') and 1 or 0}", 0)),
            ("register a callback using string.rep", client.request("FUNCTION", "LOAD",
                "#!lua name=rep_suite\n"
                "redis.register_function{function_name='rep_callback',"
                "flags={'no-writes'},callback=function(_,args) "
                "return {string.rep(args[1],args[2]),#('x'):rep(140000)} end}")),
            ("callback supports both forms and resets budget", [
                client.request("FCALL_RO", "rep_callback", 0, b'q\x00', 2) for _ in range(2)
            ]),
        ]
    finally:
        client.close()


if __name__ == "__main__":
    compare_modes(__doc__, reference, server, exercise, language_differences={
        "integer coercion and separator": (
            wire_array(wire_text("1212"), wire_text("xxx"), wire_text("qq")),
            wire_array(wire_text("1212"), wire_text("xxx"), wire_text("q-q")),
        ),
        "fractional count": (
            wire_array(wire_integer(1), wire_text("1212")),
            wire_array(wire_integer(0), wire_text("")),
        ),
    })
