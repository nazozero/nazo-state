"""Deterministic and seeded differential cases for the Rust Lua data libraries."""
import math
import random
import struct


def quoted(value):
    data = value.encode() if isinstance(value, str) else value
    return '"' + ''.join(chr(byte) if 32 <= byte < 127 and byte not in (34, 92)
                         else f'\\{byte:03d}' for byte in data) + '"'


def protected(body):
    return 'local ok,value=pcall(function() ' + body + ' end);return {ok,value}'


def scripts():
    for body in (
        "return bit.tobit()", "return bit.band()", "return bit.tohex(1,nil)",
        "return bit.bxor('0x1234',1)", "return bit.tohex(0xabcdef,0)",
        "return {bit.tobit(0.5),bit.tobit(1.5),bit.tobit(-0.5),bit.tobit(-1.5)}",
        "return {bit.tohex(1,-2147483648),bit.tohex(1,99),bit.tohex(-1,-4)}",
        "return struct.pack('>I4')", "return struct.pack('c4','abc')",
        "return struct.unpack('i4','a')", "return struct.unpack('s','abc')",
        "return struct.unpack('c0','abc')", "return struct.unpack('b','x',0)",
        "return struct.size('!3i4')", "return struct.size('i33')", "return struct.size('s')",
        "return struct.size('c0')", "return struct.size('a')", "return struct.pack('a')",
        "return {struct.unpack('Bc0',struct.pack('Bc0',3,'abc'))}",
        "return {struct.unpack('>i2',string.char(255,254)..'tail',1)}",
        "return {struct.unpack('>s',struct.pack('s','a'..string.char(0)..'b'))}",
        "return struct.pack('i0',1)", "return struct.pack('i9',-1)",
        "return cmsgpack.pack()", "return {cmsgpack.unpack('')}",
        "return {cmsgpack.unpack_one('')}", "return {cmsgpack.unpack_limit('',0)}",
        "return {cmsgpack.unpack_limit(cmsgpack.pack(1,2,3),0,1)}",
        "return {cmsgpack.unpack_limit(cmsgpack.pack(1,2,3),2,1)}",
        "return {cmsgpack.unpack_one(cmsgpack.pack(1,2),2)}",
        "return {cmsgpack.unpack_one(cmsgpack.pack(1,2),3)}",
        "return {cmsgpack.unpack_limit('abc',-1)}",
        "local t={};t[1]=t;return cmsgpack.pack(t)",
        "return cmsgpack.pack(function() end,coroutine.create(function() end),cjson.null)",
        "local c=cjson.new();return c.encode('a/b'..string.char(0,31,127,255))",
        "local c=cjson.new();return c.encode({[1]='a',[11]='b'})",
        "local c=cjson.new();c.encode_sparse_array(true,2,1);local t=c.decode(c.encode({[1]='a',[11]='b'}));return {t['1'],t['11']}",
        "local c=cjson.new();c.encode_sparse_array(false,0);return c.encode({[1]='a',[11]='b'})",
        "local c=cjson.new();c.encode_max_depth(2);return c.encode({{{}}})",
        "local c=cjson.new();c.decode_max_depth(2);return c.decode('[[[]]]')",
        "local c=cjson.new();c.encode_max_depth(2);local t={};t.t=t;return c.encode(t)",
        "local c=cjson.new();return c.encode(function()end)",
        "local c=cjson.new();return c.encode({[true]=1})",
        "local c=cjson.new();return c.encode(0/0)",
        "local c=cjson.new();c.encode_invalid_numbers('null');return c.encode({math.huge,0/0})",
        "local c=cjson.new();c.encode_invalid_numbers('on');return c.encode({math.huge,-math.huge,0/0})",
        "local c=cjson.new();return c.encode_number_precision(15)",
        "local c=cjson.new();return c.encode_max_depth(0)",
        "local c=cjson.new();return c.encode_number_precision(5.9)",
        "local c=cjson.new();return c.encode_keep_buffer('off')",
        "local c=cjson.new();return c.encode_keep_buffer('bad')",
        "local c=cjson.new();return c.encode_keep_buffer(nil,1)",
        "local c=cjson.new();return {c.encode_sparse_array(nil,0,0)}",
        "local c=cjson.new();return c.encode(setmetatable({},{__is_cjson_array=true}))",
        "local c=cjson.new();c.decode_array_with_array_mt(true);return c.encode(c.decode('[[],{}]'))",
        "local c=cjson.new();local a=c.decode('null');return {a==c.null,type(a)}",
    ):
        yield "Lua data boundary", protected(body)

    for source in ('', '{', '[', '[1,]', '{"a":}', '{a:1}', '{"a" 1}',
                   'true false', '1x', '1e+', '1.', '-.5', '+1', '01', '0x10',
                   'NaN', '-Infinity', 'Inf', 'nan', '"\\z"', '"\\uD800"',
                   '"\\uDC00"', '"\\uD800\\u0041"', '"\\uD83D\\uDE00"',
                   '"\\u0000"', '"unterminated', '"a\nb"', '"\xff"', '42\0ignored'):
        for strict in (False, True):
            body = ('local c=cjson.new();c.decode_invalid_numbers(' + str(not strict).lower()
                    + ');local t=c.decode(' + quoted(source) + ');return c.encode(t)')
            yield "Lua JSON parser boundaries", protected(body)

    for data in (b'\xc1', b'\xc4\x00', b'\xca', b'\xcb\x00', b'\xd9\x01',
                 b'\x91', b'\x81\xc0\xc0', b'\xdd\xff\xff\xff\xff',
                 b'\xcd\xff\xff', b'\xd1\xff\xfe', b'\xcf' + b'\xff' * 8,
                 b'\xd3\x80' + b'\x00' * 7):
        yield "Lua MessagePack input boundaries", protected('return {cmsgpack.unpack(' + quoted(data) + ')}')

    for length in (0, 1, 15, 16, 31, 32, 255, 256, 65535, 65536):
        yield "Lua MessagePack string headers", "return cmsgpack.pack(string.rep('a'," + str(length) + '))'
    for size in (3, 5, 7, 9, 16, 32):
        for kind in ('i', 'I'):
            for endian in ('<', '>'):
                fmt = endian + kind + str(size)
                yield "Lua struct wide integer layouts", (f'local p=struct.pack({quoted(fmt)},-12345);'
                    f'return {{p,cjson.new().encode({{struct.unpack({quoted(fmt)},p)}})}}')
    for depth in (300, 1200):
        source = '[' * depth + '0' + ']' * depth
        yield "Lua JSON iterative nesting", (f'local c=cjson.new();c.decode_max_depth({depth});'
            f'c.encode_max_depth({depth});return c.encode(c.decode({quoted(source)}))')


def randomized_scripts(seed=812, samples=180):
    rng = random.Random(seed)
    values = [0.0, -0.0, 0.5, -0.5, 1.5, -1.5, 4294967295.0, 4294967296.0]
    while len(values) < samples:
        value = struct.unpack('>d', rng.getrandbits(64).to_bytes(8, 'big'))[0]
        if math.isfinite(value):
            values.append(value)
    for value in values:
        shift = rng.randrange(-80, 81)
        yield "Lua BitOp IEEE conversion", (f'local x={value!r};local n={shift};return {{'
            'bit.tohex(bit.tobit(x)),bit.tohex(bit.lshift(x,n)),bit.tohex(bit.rshift(x,n)),'
            'bit.tohex(bit.arshift(x,n)),bit.tohex(bit.rol(x,n)),bit.tohex(bit.ror(x,n))}')
    for precision in range(1, 15):
        for start in range(0, len(values), 20):
            group = ','.join(repr(value) for value in values[start:start + 20])
            yield "Lua JSON significant digits", (f'local c=cjson.new();c.encode_number_precision({precision});'
                                                   f'return c.encode({{{group}}})')
    for _ in range(samples):
        size, alignment = rng.choice((1, 2, 4, 8)), rng.choice((1, 2, 4, 8, 16))
        endian = rng.choice(('<', '>'))
        value = rng.randrange(-(1 << 31), 1 << 31)
        float_value = rng.randrange(-1000000, 1000000) / 8
        fmt = f'{endian}!{alignment}bi{size}df'
        yield "Lua struct byte layout", (f'local p=struct.pack({quoted(fmt)},-2,{value},{float_value},{float_value});'
                                          f'local c=cjson.new();return {{p,c.encode({{struct.unpack({quoted(fmt)},p)}})}}')
        values = [rng.randrange(-(1 << 48), 1 << 48) for _ in range(4)]
        array = ','.join(map(str, values)) + f',{float_value},true,false,"x"..string.char(0,255)'
        yield "Lua MessagePack scalar encoding", f'return cmsgpack.pack({{{array}}})'
    for _ in range(samples):
        hexadecimal = ('-' if rng.randrange(2) else '') + '0x' + rng.choice('123456789abcdef') + '.'
        hexadecimal += ''.join(rng.choice('0123456789abcdef') for _ in range(rng.randrange(14, 70)))
        hexadecimal += 'p' + str(rng.randrange(-1100, 1025))
        yield "Lua JSON hexadecimal rounding", 'return struct.pack(">d",cjson.new().decode(' + quoted(hexadecimal) + '))'
        decimal = ('-' if rng.randrange(2) else '') + str(rng.randrange(1, 10)) + '.'
        decimal += ''.join(rng.choice('0123456789') for _ in range(rng.randrange(15, 100)))
        decimal += 'e' + str(rng.randrange(-350, 310))
        yield "Lua JSON decimal rounding", 'return struct.pack(">d",cjson.new().decode(' + quoted(decimal) + '))'


def cases(version):
    del version
    for label, script in scripts():
        yield label, ['EVAL', script, 0]
    for label, script in randomized_scripts():
        yield label, ['EVAL', script, 0]
