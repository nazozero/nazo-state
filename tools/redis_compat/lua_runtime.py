"""Observe Lua 5.1 language, shared settings and function state over real RESP."""
import argparse
from contextlib import closing
import json
from pathlib import Path
from tempfile import TemporaryDirectory

from hash_expiry import reference
from streams import server
from wire import Connection


def cases():
    scripts = [
        "return {_VERSION,type(1),tostring(1),tostring(1.5),type(unpack),type(math.mod),type(string.gfind)}",
        "return {'\\x41','\\z abc','\\q','\\u0041'}",
        "return {0x1p3,0x1.8,tonumber('0x1p3'),tonumber('  -3.5  '),tostring(9007199254740993)}",
        "return {math.huge,-math.huge,0/0,9223372036854775808,-9223372036854775809}",
        "return {tostring(1e-8),tostring(1e16),tostring(-0.0),(-5)%3,5%(-3),math.fmod(-5,3)}",
        "return {tonumber('101',2),tonumber('ff',16),tonumber('z',36),tonumber('bad')==nil}",
        "local t={};for i=1,8 do t[i]=i*i end;return {#t,table.concat(t,','),table.maxn(t)}",
        "local t={3,1,2};table.sort(t);table.insert(t,2,7);local n=table.remove(t,3);return {n,unpack(t)}",
        "local total=0;for k,v in ipairs({2,4,6}) do total=total+k*v end;return total",
        "local total=0;for i=8,1,-2 do total=total+i end;repeat total=total-1 until total==10;return total",
        "local function make(n) return function(x) n=n+x;return n end end;local f=make(1);return {f(2),f(3)}",
        "local function f(...) return select('#',...),select(2,...) end;return {f(10,20,30)}",
        "local function f(n,a) if n==0 then return a end;return f(n-1,a+n) end;return f(120,0)",
        "local t=setmetatable({n=3},{__index=function(t,k) return k..t.n end,__newindex=function(t,k,v) rawset(t,k,v*2) end});t.x=4;return {t.a,t.x}",
        "local a=setmetatable({n=2},{__add=function(a,b) return a.n+b.n end,__len=function() return 99 end});return {a+a,#a}",
        "local mt={__eq=function(a,b) return a.n==b.n end,__lt=function(a,b) return a.n<b.n end};local a=setmetatable({n=2},mt);local b=setmetatable({n=2},mt);return {a==b,rawequal(a,b),a<=b}",
        "return {string.byte('a'..string.char(0,255),1,3),string.sub('abcdef',-4,-2),string.reverse('abc')}",
        "return {string.find('abc123def','(%d+)'),string.match('(a(b)c)','%b()'),string.match('!hello world','%f[%a]%a+')}",
        "local t={};for x in string.gmatch('a,bb,ccc','[^,]+') do t[#t+1]=x end;return t",
        "return {string.gsub('a1b2','(%a)(%d)',function(a,b) return b..a end)}",
        "return {string.gsub('a b a','%a',{a='x'}),string.format('%04d:%0.2f:%q',7,1.25,'a\\nb')}",
        "return {type(getmetatable('')),getmetatable('').__index==string,rawget(math,'abs')(-2),getmetatable(math)==nil}",
        "KEYS[1]='changed';ARGV[1]='changed';return {KEYS[1],ARGV[1],rawget(_G,'KEYS')==KEYS}",
        "local m={v=1};local t=setmetatable({},m);getmetatable(t).v=2;return {getmetatable(t)==m,m.v}",
        "local found=false;for k,v in pairs(math) do if k=='abs' then found=v(-7)==7 end end;return found",
        "local c=coroutine.create(function(n) coroutine.yield(n+1);return n+2 end);local a,b=coroutine.resume(c,40);local d,e=coroutine.resume(c);return {a,b,d,e,coroutine.status(c)}",
        "local f=coroutine.wrap(function() coroutine.yield(7);return 9 end);return {f(),f(),coroutine.running()==nil}",
        "local ok,x=pcall(function() return 7 end);local no,err=pcall(function() error('ordinary error') end);return {ok,x,no,type(err)}",
        "local ok,x=xpcall(function() error('ordinary error') end,function(e) return 'handled' end);return {ok,x}",
        "return {redis.sha1hex('abc'),redis.status_reply('yes').ok,redis.error_reply('problem').err}",
        "return redis.call('PING')",
        "redis.setresp(3);return {map={key=1,other=true}}",
        "return redis.pcall('NO_SUCH_COMMAND')",
        "return redis.call('SET')",
        "return unknown_global",
        "error('ordinary error')",
        "return {type(os.clock()),os.clock()>=0,type(gcinfo()),type(collectgarbage('count'))}",
        "local c=cjson.new();c.encode_number_precision(4);return {cjson.encode_number_precision(),c.encode_number_precision()}",
    ]
    for i, source in enumerate(scripts):
        yield f'Lua 5.1 runtime {i}', ['EVAL', source, 0]
    yield 'Lua settings before reset', ['EVAL','cjson.encode_number_precision(4);return cjson.encode_number_precision()',0]
    yield 'Lua settings remain across EVAL', ['EVAL','return cjson.encode_number_precision()',0]
    yield 'Lua settings reset', ['SCRIPT','FLUSH']
    yield 'Lua settings defaults', ['EVAL','return cjson.encode_number_precision()',0]
    yield 'Lua library globals during registration', ['FUNCTION','LOAD', "#!lua name=invalid_globals\nlocal x=cjson.encode({});redis.register_function('unused',function() return x end)"]
    yield 'Lua persistent callbacks', ['FUNCTION','LOAD', "#!lua name=callback_state\nlocal count=0;local call;local co;redis.register_function('callback_state',function(keys,args) count=count+1;if not call then call=redis.call;co=coroutine.create(function() coroutine.yield(1);return 2 end) end;local ok,n=coroutine.resume(co);return {count,call('PING'),ok,n} end)"]
    yield 'Lua persistent callbacks first', ['FCALL','callback_state',0]
    yield 'Lua persistent callbacks second', ['FCALL','callback_state',0]
    yield 'Lua separate function settings', ['FUNCTION','LOAD', "#!lua name=json_settings\nredis.register_function('json_settings',function(keys,args) if args[1] then cjson.encode_number_precision(tonumber(args[1])) end;return cjson.encode_number_precision() end)"]
    yield 'Lua function settings default', ['FCALL','json_settings',0]
    yield 'Lua function settings change', ['FCALL','json_settings',0,6]
    yield 'Lua evaluation settings separate', ['EVAL','return cjson.encode_number_precision()',0]
    yield 'Lua function settings retained', ['FCALL','json_settings',0]
    yield 'Lua functions flush', ['FUNCTION','FLUSH']


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--redis-server',required=True,type=lambda v:Path(v).resolve())
    parser.add_argument('--nazo-server',required=True,type=lambda v:Path(v).resolve())
    args=parser.parse_args()
    checks=differences=0
    with reference(args) as port, TemporaryDirectory() as folder, server(args.nazo_server,Path(folder)) as candidate:
        for version in (2,3):
            with closing(Connection(port,version)) as left, closing(Connection(candidate,version)) as right:
                for case,command in cases():
                    expected,actual=left.request(*command),right.request(*command)
                    matched=expected==actual
                    checks+=1;differences+=not matched
                    print(json.dumps({'resp':version,'case':case,'request':command,'reference':expected,'candidate':actual,'equal':matched}),flush=True)
    print(json.dumps({'lua_runtime_observations':checks,'differences':differences}),flush=True)
    assert differences==0

if __name__=='__main__': main()
