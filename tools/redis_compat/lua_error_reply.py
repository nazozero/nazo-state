"""Redis command errors retain Lua table provenance and arbitrary RESP codes."""
import argparse
from contextlib import closing
import json
from pathlib import Path
from tempfile import TemporaryDirectory

from persistence import redis_server
from streams import server
from wire import Connection


SCRIPTS = [
    "return redis.call('GET')",
    "return redis.call('INCR','hash')",
    "return redis.call('UNKNOWNCOMMAND')",
    "return redis.pcall('GET')",
    "local ok,e=pcall(redis.call,'GET');return {ok and 1 or 0,type(e),e.err,e.ignore_error_stats_update and 1 or 0}",
    "local ok,e=pcall(redis.call,'INCR','hash');return {ok and 1 or 0,type(e),e.err,e.ignore_error_stats_update and 1 or 0}",
    "local ok,e=pcall(redis.call,'UNKNOWNCOMMAND');return e",
    "local ok,e=pcall(redis.call,'INCR','hash');error(e,0)",
    "local ok,e=pcall(redis.call,'INCR','hash');e.err='MixedCase original code';error(e,0)",
    "error({err='Can not do this'})",
    "error({err='lower message'})",
    "error({err='NoSpace'})",
    "error({})",
    "error('Can not do this',0)",
    "error('WRONGTYPE plain string',0)",
    "error('plain string')",
    "local ok,e=pcall(redis.call,'INCR','hash');return {e.source or 'missing',e.line or 'missing'}",
    "local ok,e=xpcall(function() return redis.call('INCR','hash') end,function(e) return e end);return {type(e),e.err}",
    "local ok,e=pcall(redis.call,'INCR','hash');return {err='Can custom return'}",
    "return redis.error_reply('MixedCase custom reply')",
    "error('ERR x',0)",
    "error('ERR ERR x',0)",
    "error(42,0)",
    "error({err=42},0)",
    "error({err=1.25},0)",
    "error({err=true},0)",
    "error({err='ERR custom',source='manual',line=42},0)",
    "error({err='ERR custom',source=17,line=1.25},0)",
    "error({err='ERR custom',source='manual'},0)",
    "error({err='ERR custom',line=42},0)",
    "error({err='ERR custom',source=false,line=42},0)",
    "error({err='ERR custom',source='manual',line=false},0)",
    "error(setmetatable({},{__index={err='MixedCase inherited',source='parent',line=7}}),0)",
    "error(setmetatable({},{__index=function(t,k) if k=='err' then return 42 end end}),0)",
    "local ok,e=pcall(error,{err=42},0);return {ok and 1 or 0,type(e),e}",
    "local ok,e=xpcall(function()error({err=42},0)end,function(e)return e end);return {type(e),e.err}",
    "return {err=42}",
    "return {err=1.25}",
    "return {err=true}",
    "return setmetatable({},{__index={err='MixedCase inherited'}})",
    "error({err='ERR counted',ignore_error_stats_update=false},0)",
    "error({err='ERR ignored',ignore_error_stats_update=true},0)",
    "error({err='ERR number',ignore_error_stats_update=1},0)",
    "error({err='ERR string',ignore_error_stats_update='true'},0)",
]


def run(args, output):
    checks = differences = 0
    for version in (2, 3):
        with TemporaryDirectory() as temporary:
            root = Path(temporary)
            def scenario(kind, directory):
                directory.mkdir()
                instance = redis_server(args, directory) if kind == 'redis' else server(args.nazo_server, directory)
                with instance as port, closing(Connection(port, version)) as c:
                    assert c.request('HSET', 'hash', 'field', 'value') == [':', '1']
                    return [c.request('EVAL', script, 0) for script in SCRIPTS]
            expected = scenario('redis', root/'redis')
            actual = scenario('nazo', root/'nazo') if args.nazo_server else expected
            for script, e, a in zip(SCRIPTS, expected, actual, strict=True):
                checks += 1
                differences += e != a
                output.write(json.dumps(dict(protocol=version, script=script, expected=e, actual=a, equal=e == a))+'\n')
            output.flush()
    return dict(checks=checks, differences=differences)


if __name__ == '__main__':
    parser = argparse.ArgumentParser()
    parser.add_argument('--redis-server', required=True, type=Path)
    parser.add_argument('--modules', required=True, type=Path)
    parser.add_argument('--nazo-server', type=Path)
    parser.add_argument('--output', required=True, type=Path)
    args = parser.parse_args()
    with args.output.open('w') as output:
        result = run(args, output)
    print(json.dumps(result, sort_keys=True))
    if result['differences']: raise SystemExit(1)
