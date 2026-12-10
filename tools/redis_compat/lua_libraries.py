"""Compare Lua data libraries and protected environments using ordinary scripts."""
import argparse
from contextlib import closing
import hashlib
import json
from pathlib import Path
from tempfile import TemporaryDirectory

from hash_expiry import reference
from streams import server
from wire import Connection


def variadic_cases(version):
    # Cross several stack-growth intervals in both directions, then repeat an
    # earlier size on the same cached script. Inspect every stored argument.
    for operation in ("call", "pcall"):
        source = (
            "redis.call('DEL',KEYS[1]);"
            f"local a=redis.{operation}('RPUSH',KEYS[1],unpack(ARGV));"
            f"local b=redis.{operation}('RPUSH',KEYS[1],unpack(ARGV));"
            "local values=redis.call('LRANGE',KEYS[1],0,-1);"
            "redis.call('DEL',KEYS[1]);return {a,b,values}"
        )
        for count in (17, 97, 257, 65, 769, 193, 1537, 97):
            yield f'Lua variadic {operation} {count}', [
                'EVAL', source, 1, f'lua:variadic:{version}',
                *(f'argument:{index:04}' for index in range(count)),
            ]


def cases(version, extended=True):
    scripts = [
        "return {type(bit),type(struct),type(cmsgpack),type(cjson),type(os.clock),type(coroutine),_VERSION}",
        "return {bit.tobit(4294967295),bit.band(255,15),bit.bor(1,4),bit.bxor(3,7),bit.bnot(0)}",
        "return {bit.lshift(1,31),bit.rshift(-1,31),bit.arshift(-1,31),bit.rol(1,31),bit.ror(1,1),bit.bswap(16909060)}",
        "return {bit.tohex(-1),bit.tohex(-1,4),bit.tohex(-1,-8)}",
        "return {struct.size('>I4'),struct.size('<i2I4'),struct.size('lL'),struct.pack('>I4',16909060)}",
        "return {struct.unpack('>I4',struct.pack('>I4',16909060))}",
        "return {struct.unpack('<i2I4',struct.pack('<i2I4',-1234,4000000000))}",
        "return {struct.unpack('c3s',struct.pack('c3s','abc','de'))}",
        "return struct.pack('>fd',1.25,2.5)",
        "return {struct.unpack('>fd',struct.pack('>fd',1.25,2.5))}",
        "return {struct.size('!4bi4'),struct.pack('!4bi4',1,99)}",
        "return {cmsgpack.unpack(cmsgpack.pack({1,2,3}))}",
        "return cmsgpack.pack({-32,-33,-128,-129,127,128,255,256,65535,65536})",
        "return cmsgpack.pack({1.25,-2.5,true,false,'a'..string.char(0,255)..'b'})",
        "local t=cmsgpack.unpack(cmsgpack.pack({name='abc',count=99}));return {t.name,t.count}",
        "return {cmsgpack.unpack(cmsgpack.pack('a',5,true))}",
        "local p=cmsgpack.pack(1,2,3);return {cmsgpack.unpack_one(p),cmsgpack.unpack_limit(p,2)}",
        "return {cjson.encode({}),cjson.encode({1,2,3}),cjson.encode(cjson.null)}",
        "local x=cjson.decode('{\"a\":[1,true,null],\"text\":\"中\\u0000文\"}');return {x.a[1],type(x.a[2]),x.a[3]==cjson.null,x.text}",
        "return cjson.encode({1.234567890123456,-0.0,1e20,1e-20})",
        "return cjson.encode({[1]='a',[4]='d'})",
        "cjson.encode_sparse_array(true,2,1);local x=cjson.decode(cjson.encode({[1]='a',[4]='d'}));return {x['1'],x['4']}",
        "return {cjson.encode_number_precision(),cjson.encode_max_depth(),cjson.decode_max_depth(),cjson.encode_keep_buffer(),cjson.encode_invalid_numbers(),cjson.decode_invalid_numbers()}",
        "cjson.encode_number_precision(5);return cjson.encode(1.23456789)",
        "cjson.encode_invalid_numbers(true);return cjson.encode({math.huge,-math.huge,0/0})",
        "cjson.decode_invalid_numbers(true);local t=cjson.decode('[Infinity,-Infinity,NaN]');return {t[1]==math.huge,t[2]==-math.huge,t[3]~=t[3]}",
        "cjson.decode_array_with_array_mt(true);local x=cjson.decode('[]');return {cjson.encode(x),type(getmetatable(x)),cjson.encode(cjson.empty_array)}",
        "return cjson.encode({setmetatable({},cjson.array_mt),setmetatable({},{})})",
        "local c=cjson.new();c.encode_number_precision(3);return {c.encode(1.23456),cjson.encode_number_precision()}",
        "local c=coroutine.create(function(n) coroutine.yield(n+1);return n+2 end);local a,b=coroutine.resume(c,40);local d,e=coroutine.resume(c);return {a,b,d,e,coroutine.status(c)}",
        "local t={};rawset(t,'value',12);return {t.value,os.clock()>=0,type(gcinfo()),type(collectgarbage('count'))}",
        "return {pcall(function() cjson.decode('{') end),pcall(function() struct.pack('>I4') end),pcall(function() cmsgpack.unpack('') end)}",
    ]
    for index, source in enumerate(scripts):
        # Error strings embed source lines and Lua implementation names; return
        # the boolean outcome for the three ordinary invalid API calls above.
        if index == len(scripts) - 1:
            source = "local a=pcall(function() cjson.decode('{') end);local b=pcall(function() struct.pack('>I4') end);local c=pcall(function() cmsgpack.unpack('') end);return {a,b,c}"
        yield f'Lua data libraries {index}', ['EVAL', source, 0]
    for operation in ("math.abs=1", "rawset(math,'x',1)", "setmetatable(math,{})"):
        yield 'Lua constant library tables', ['EVAL', f'local ok=pcall(function() {operation} end);return {{ok,math.abs(-7)}}',0]
    source = "return {bit.bxor(tonumber(ARGV[1]),3),cjson.encode(cmsgpack.unpack(cmsgpack.pack({ARGV[2]})))}"
    digest = hashlib.sha1(source.encode()).hexdigest()
    yield 'Lua cached library calls', ['SCRIPT','LOAD',source]
    yield 'Lua cached library calls', ['EVALSHA',digest,0,8,'abc']
    yield 'Lua readonly library calls', ['EVAL_RO',source,0,8,'abc']
    name = f'data_library_{version}'
    function = f'data_function_{version}'
    body = (f'#!lua name={name}\nlocal count=0;redis.register_function{{function_name="{function}",'
            'flags={"no-writes"},callback=function(keys,args) count=count+1;'
            'return {count,bit.bxor(15,9),struct.pack(">I2",258),cjson.encode({args[1]})} end}')
    yield 'Lua FUNCTION data libraries', ['FUNCTION','LOAD',body]
    yield 'Lua FUNCTION data libraries', ['FCALL_RO',function,0,'first']
    yield 'Lua FUNCTION data libraries', ['FCALL_RO',function,0,'second']
    yield 'Lua FUNCTION data libraries', ['FUNCTION','DELETE',name]
    yield from variadic_cases(version)
    if extended:
        from lua_data_cases import cases as data_cases
        yield from data_cases(version)


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--redis-server',required=True,type=lambda v:Path(v).resolve())
    parser.add_argument('--nazo-server',required=True,type=lambda v:Path(v).resolve())
    args=parser.parse_args()
    checks=differences=0
    with reference(args) as port, TemporaryDirectory() as folder, server(args.nazo_server,Path(folder)) as candidate:
        for version in (2,3):
            with closing(Connection(port,version)) as left, closing(Connection(candidate,version)) as right:
                for case,command in cases(version):
                    expected,actual=left.request(*command),right.request(*command)
                    matched=expected==actual
                    checks+=1;differences+=not matched
                    print(json.dumps({'resp':version,'case':case,'request':command,'reference':expected,'candidate':actual,'equal':matched}),flush=True)
    print(json.dumps({'lua_library_observations':checks,'differences':differences}),flush=True)
    assert differences==0


if __name__=='__main__':
    main()
