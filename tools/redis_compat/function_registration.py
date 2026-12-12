"""Redis 8.12 last-registration-wins semantics and compile error classification."""
import argparse
from contextlib import closing
import json
from pathlib import Path
import tempfile

from lua_busy import as_map
from matrix import reference
from rdb_wire import function_payload
from streams import server
from wire import Connection


def flow(port, protocol):
    rows, raw = [], []
    with closing(Connection(port, protocol)) as connection:
        def query(*args):
            reply = connection.request(*args)
            raw.append([[arg.hex() if isinstance(arg, bytes) else arg for arg in args], reply])
            comparable = reply
            if args[:2] == ('FUNCTION', 'DUMP'):
                comparable = function_payload(reply)
            elif args[:2] == ('FUNCTION', 'LIST') and reply[0] == '*':
                libraries = []
                for library in reply[1]:
                    fields = as_map(library)
                    definitions = []
                    for definition in fields['functions'][1]:
                        data = as_map(definition)
                        flags = data['flags']
                        data['flags'] = [flags[0], sorted(flags[1], key=repr)]
                        definitions.append(data)
                    fields['functions'] = sorted(definitions, key=repr)
                    libraries.append(fields)
                comparable = sorted(libraries, key=repr)
            rows.append([list(args[:2]), comparable])
            return reply
        query('FUNCTION', 'FLUSH')
        exact = ("#!lua name=replace_local\n"
                 "redis.register_function('same',function() return 11 end);"
                 "redis.register_function('same',function() return 22 end)")
        query('FUNCTION', 'LOAD', exact)
        for name in ('same', 'SAME', 'SaMe'):
            query('FCALL', name, 0)
        query('FUNCTION', 'LIST')
        saved = query('FUNCTION', 'DUMP')
        if saved[0] == '$':
            query('FUNCTION', 'RESTORE', bytes.fromhex(saved[1]), 'FLUSH')
            query('FCALL', 'same', 0)
        query('FUNCTION', 'FLUSH')
        mixed = ("#!lua name=replace_local\n"
                 "redis.register_function{function_name='Mixed',description='first',flags={'no-writes'},callback=function() return 31 end};"
                 "redis.register_function{function_name='mIxEd',description='last',flags={'allow-stale','no-writes'},callback=function() return 32 end}")
        query('FUNCTION', 'LOAD', mixed)
        for name in ('mixed', 'MIXED'):
            query('FCALL_RO', name, 0)
        query('FUNCTION', 'LIST')
        query('FUNCTION', 'LOAD', "#!lua name=other\nredis.register_function('MIXED',function() return 99 end)")
        query('FCALL_RO', 'mixed', 0)
        query('FUNCTION', 'LIST')
        # Absence on the replacement removes the earlier description/flags.
        dropped = ("#!lua name=replace_local\n"
                   "redis.register_function{function_name='Mixed',description='first',flags={'no-writes'},callback=function() return 41 end};"
                   "redis.register_function('mixed',function() return 42 end)")
        query('FUNCTION', 'LOAD', 'REPLACE', dropped)
        query('FCALL', 'MIXED', 0)
        query('FUNCTION', 'LIST')
        query('FUNCTION', 'LOAD', '#!lua name=bad\nnot a Lua program')
        query('FUNCTION', 'LIST')
        query('FUNCTION', 'FLUSH')
    return rows, raw


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--redis-server', required=True)
    parser.add_argument('--nazo-server')
    args = parser.parse_args()
    checks = differences = 0
    with reference(args, 'bare') as port:
        expected = {protocol: flow(port, protocol) for protocol in (2, 3)}
    if not args.nazo_server:
        print(json.dumps(expected), flush=True)
        return
    for mode in (None, 'sync-group'):
        with tempfile.TemporaryDirectory() as folder, server(args.nazo_server, Path(folder), mode) as port:
            for protocol, (before, reference_raw) in expected.items():
                after, candidate_raw = flow(port, protocol)
                assert len(before) == len(after)
                for index, (a, b) in enumerate(zip(before, after, strict=True)):
                    checks += 1
                    if a != b:
                        differences += 1
                        print(json.dumps(dict(resp=protocol, mode=mode or 'memory', index=index,
                                              reference=reference_raw[index], candidate=candidate_raw[index])), flush=True)
    print(json.dumps(dict(checks=checks, differences=differences)), flush=True)
    assert differences == 0


if __name__ == '__main__':
    main()
