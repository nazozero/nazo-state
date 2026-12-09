"""Lua error objects preserve per-error accounting independently of reply text."""
import argparse
from contextlib import closing
import json
from pathlib import Path
from tempfile import TemporaryDirectory

from persistence import plain, redis_server
from streams import server
from wire import Connection

SCRIPTS = [
    "return redis.call('INCR','hash')",
    "return redis.pcall('INCR','hash')",
    "return {err='ERR returned'}",
    "error({err='ERR counted',ignore_error_stats_update=false},0)",
    "error({err='ERR ignored',ignore_error_stats_update=true},0)",
    "error({err='ERR number',ignore_error_stats_update=1},0)",
    "error({err='ERR string',ignore_error_stats_update='true'},0)",
    "return {err='ERR ignored return',ignore_error_stats_update=true}",
    "return setmetatable({err='ERR ignored inherited'},{__index={ignore_error_stats_update=true}})",
    "error(setmetatable({err='ERR ignored inherited'},{__index={ignore_error_stats_update=true}}),0)",
    "local ok,e=pcall(redis.call,'INCR','hash');return e",
    "local ok,e=xpcall(function()return redis.call('INCR','hash')end,function(e)return e end);error(e,0)",
    "return redis.call('GET')",
    "return redis.pcall('GET')",
    "return redis.call('UNKNOWNCOMMAND')",
    "return redis.pcall('UNKNOWNCOMMAND')",
    "return {{err='ERR nested'}}",
    "return {{err='ERR nested',ignore_error_stats_update=true}}",
    "return {redis.pcall('INCR','hash'),{err='OTHER own'}}",
    "return {redis.pcall('INCR','hash'),redis.pcall('INCR','hash')}",
]


def stats(raw):
    result = {}
    for line in raw.splitlines():
        if ':' not in line:
            continue
        name, fields = line.split(':', 1)
        result[name] = {key: int(value) for key, value in
                       (field.split('=', 1) for field in fields.split(','))
                       if key in ('count', 'calls', 'failed_calls', 'rejected_calls')}
    return result


def run(args, output):
    checks = differences = 0
    for version in (2, 3):
        with TemporaryDirectory() as temporary:
            root = Path(temporary)
            def scenario(kind):
                directory = root/kind; directory.mkdir()
                instance = redis_server(args, directory) if kind == 'redis' else server(args.nazo_server, directory)
                rows = []
                with instance as port, closing(Connection(port, version)) as client:
                    assert client.request('HSET', 'hash', 'f', 'v') == [':', '1']
                    for script in SCRIPTS:
                        assert client.request('CONFIG', 'RESETSTAT') == ['+', 'OK']
                        reply = client.request('EVAL', script, 0)
                        errors = plain(client.request('INFO', 'ERRORSTATS'))
                        commands = plain(client.request('INFO', 'COMMANDSTATS'))
                        selected = {name: value for name, value in stats(commands).items()
                                    if name in ('cmdstat_eval', 'cmdstat_incr', 'cmdstat_get')}
                        rows.append(dict(reply=reply, errors=stats(errors), commands=selected,
                                         raw_errors=errors, raw_commands=commands))
                return rows
            expected = scenario('redis')
            actual = scenario('nazo') if args.nazo_server else expected
            for script, e, a in zip(SCRIPTS, expected, actual, strict=True):
                checks += 1
                equal = all(e[key] == a[key] for key in ('reply', 'errors', 'commands'))
                differences += not equal
                output.write(json.dumps(dict(protocol=version, script=script, expected=e, actual=a, equal=equal))+'\n')
            output.flush()
    return dict(checks=checks, differences=differences)


if __name__ == '__main__':
    parser = argparse.ArgumentParser()
    parser.add_argument('--redis-server', type=Path, required=True)
    parser.add_argument('--modules', type=Path, required=True)
    parser.add_argument('--nazo-server', type=Path)
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    with args.output.open('w') as output:
        result = run(args, output)
    print(json.dumps(result, sort_keys=True))
    if result['differences']:
        raise SystemExit(1)
