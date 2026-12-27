#!/usr/bin/env python3
"""Check Redis Lua 5.1's signed bit operations under EVAL and FCALL."""
from compat_support import compare_modes
from lua_boundary import server
from matrix import reference
from wire import Connection

OPS = b"""
    return {bit.tobit(4294967295), bit.tobit(4294967296),
            bit.tobit(2.5),bit.tobit(3.5),bit.tobit(-2.5),bit.tobit(-3.5),
            bit.bnot(0),bit.band(15,7,3),bit.bor(8,2,1),bit.bxor(7,3,1),
            bit.lshift(1,31),bit.lshift(1,33),bit.rshift(-1,1),bit.arshift(-1,31),
            bit.rol(1,-1),bit.ror(1,0),bit.ror(1,4),bit.bswap(0x12345678),
            bit.tohex(-1),bit.tohex(0xabc,-4),bit.tohex(0xabc,2),
            bit.tohex(-1,0),bit.tohex(15,-2147483648)}
"""


def exercise(port, version):
    client = Connection(port, version)
    try:
        return [
            ("numeric operations", client.request("EVAL_RO", OPS, 0)),
            ("Lua numeric strings", client.request("EVAL_RO", """
                local can, value=pcall(bit.tobit,'  0xFf  ')
                return {bit.tobit(' -2.5 '),can and value or -999}
            """, 0)),
            ("wrong input and missing arguments", client.request("EVAL_RO", """
                return {pcall(function() bit.band() end) and 1 or 0,
                        pcall(function() bit.lshift(1) end) and 1 or 0,
                        pcall(function() bit.tohex(1,nil) end) and 1 or 0,
                        pcall(function() bit.tobit('not numeric') end) and 1 or 0}
            """, 0)),
            ("library cannot execute bit at registration", client.request("FUNCTION", "LOAD",
                b"#!lua name=badbits\nlocal n=bit.bnot(0)\n"
                b"redis.register_function('bad_bit_probe',function() return n end)")[0]),
            ("register callback referencing bit", client.request("FUNCTION", "LOAD",
                b"#!lua name=bits\n"
                b"redis.register_function{function_name='bit_probe',flags={'no-writes'},"
                b"callback=function() return {bit.bnot(0),bit.tohex(-1,-8)} end}")),
            ("function uses same library", client.request("FCALL_RO", "bit_probe", 0)),
        ]
    finally:
        client.close()


if __name__ == "__main__":
    compare_modes(__doc__, reference, server, exercise)
