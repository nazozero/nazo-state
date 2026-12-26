#!/usr/bin/env python3
"""Compare bounded Redis Lua MessagePack interoperability in EVAL and FCALL."""
from compat_support import compare_modes
from lua_boundary import server
from matrix import reference
from wire import Connection

PACK = """
    return {cmsgpack.pack(nil, false, true, -33, -32, 127, 128, 256, 65536,
                          4294967296, -2147483649, 1.5, 1/3),
            cmsgpack.pack({}), cmsgpack.pack({1,2,3}), cmsgpack.pack({foo=42}),
            cmsgpack.pack({[2]='sparse'}), cmsgpack.pack('a'..string.char(0,255))}
"""
CURSOR = """
    local bytes=cmsgpack.pack(71,nil,'c',true)
    local a,b,c,d=cmsgpack.unpack(bytes)
    local n1,v1=cmsgpack.unpack_one(bytes)
    local n2,v2,v3=cmsgpack.unpack_limit(bytes,2,n1)
    local n3,v4=cmsgpack.unpack_one(bytes,n2)
    local n4=cmsgpack.unpack_one(bytes,#bytes)
    return {a,tostring(b),c,tostring(d),n1,v1,n2,tostring(v2),v3,n3,tostring(v4),n4,
            select('#',cmsgpack.unpack('')),select('#',cmsgpack.unpack_limit(bytes,0))}
"""
DECODE = """
    local a=cmsgpack.unpack(ARGV[1])
    local m=cmsgpack.unpack(ARGV[2])
    return {a[1],tostring(a[2]),a[3],m.x,m.y,
            cmsgpack.pack(cmsgpack.unpack(ARGV[3])),
            tostring(pcall(cmsgpack.unpack,ARGV[4])),
            tostring(pcall(cmsgpack.unpack,ARGV[5])),
            tostring(pcall(cmsgpack.unpack_one,ARGV[1],-1)),
            tostring(pcall(cmsgpack.unpack_one,ARGV[1],99))}
"""
SOURCE = """#!lua name=use_msgpack
redis.register_function{function_name='msgpack_probe',flags={'no-writes'},
callback=function(_,a) return cmsgpack.pack(cmsgpack.unpack(a[1])) end}
redis.register_function{function_name='msgpack_length',flags={'no-writes'},
callback=function(_,a) return #cmsgpack.unpack(a[1]) end}
"""


def exercise(port, version):
    client = Connection(port, version)
    try:
        big = b'\xdb\x00\x02\x22\xe0' + b'x' * 140_000
        return [
            ("scalar and collection bytes", client.request("EVAL_RO", PACK, 0)),
            ("wire position and multiple values", client.request("EVAL_RO", CURSOR, 0)),
            ("Redis module metadata", client.request("EVAL_RO",
                "return {cmsgpack._NAME,cmsgpack._VERSION,cmsgpack._COPYRIGHT,cmsgpack._DESCRIPTION}", 0)),
            ("external data and invalid input", client.request(
                "EVAL_RO", DECODE, 0, b'\x93\x01\xc0\xa1z',
                b'\x82\xa1x\x00\xa1y\x09', b'\xcf\x00\x20\x00\x00\x00\x00\x00\x00',
                b'\xd9\x02x', b'\xc1'
            )),
            ("exact 64-bit MessagePack integer", client.request(
                "EVAL_RO", "return cmsgpack.pack(cmsgpack.unpack(ARGV[1]))", 0,
                b'\xcf\x00\x20\x00\x00\x00\x00\x00\x01'
            )),
            ("binary string header widths", client.request(
                "EVAL_RO",
                "return {#cmsgpack.pack(ARGV[1]),#cmsgpack.pack(ARGV[2]),"
                "#cmsgpack.pack(ARGV[3]),#cmsgpack.pack(ARGV[4])}", 0,
                b'x'*31, b'x'*32, b'x'*255, b'x'*256
            )),
            ("library unavailable at registration", client.request("FUNCTION", "LOAD",
                "#!lua name=bad_msgpack\nlocal n=cmsgpack.unpack('')\n"
                "redis.register_function('bad_msgpack_probe',function() return n end)")[0]),
            ("register function", client.request("FUNCTION", "LOAD", SOURCE)),
            ("function roundtrip", client.request("FCALL_RO", "msgpack_probe", 0, b'\x92\x01\xa1z')),
            ("budget resets between calls",
                [client.request("FCALL_RO", "msgpack_length", 0, big) for _ in range(2)]),
        ]
    finally:
        client.close()


if __name__ == "__main__":
    compare_modes(__doc__, reference, server, exercise, language_differences={
        "exact 64-bit MessagePack integer": (
            ["$", "cf0020000000000000"], ["$", "cf0020000000000001"],
        ),
    })
