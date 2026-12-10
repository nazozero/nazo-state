"""Lua control APIs and command-selective propagation on real replica sockets.

The primary and replica intentionally differ after suppressed writes. A barrier
on a separate key establishes that every earlier replicated effect was applied.
"""
import argparse
from contextlib import ExitStack, closing
import json
from pathlib import Path
from tempfile import TemporaryDirectory

from matrix import reference
from replication_offsets import eventually, info, offset, Replica
from streams import server
from wire import Connection


def api_cases():
    yield 'constants', 'return {redis.REPL_NONE,redis.REPL_AOF,redis.REPL_REPLICA,redis.REPL_SLAVE,redis.REPL_ALL}'
    yield 'eval helpers', "return {redis.replicate_commands(),redis.replicate_commands(1,2),redis.breakpoint(),redis.breakpoint(1),select('#',redis.debug('x',{}))}"
    for args in ['', '1,2', '0', '2', '3', '4', '-1', '-.5', '0.5', '3.9',
                 "'2'", "'invalid'", '{}', 'true', 'nil', '1/0', '0/0', '2147483648']:
        yield 'set_repl ' + args, ('local ok,e=pcall(redis.set_repl' + (',' + args if args else '') +
                                  ');return {ok,e}')
    for args in ['', 'false', "'not-a-command'", "'GET'", "'GET','k','v'", "'SET','k'",
                 "'PING'", "'PING',1,2", "'SCRIPT'", "'SCRIPT','NO'", "'SCRIPT','FLUSH'",
                 "'GET',true", "'MULTI'", "'AUTH','x'", "'CONFIG','GET','a'", "'GET','allowed/k'"]:
        yield 'acl ' + args, ('local ok,e=pcall(redis.acl_check_cmd' + (',' + args if args else '') +
                             ');return {ok,e}')


def apis(port, protocol):
    rows = []
    with closing(Connection(port, protocol)) as client:
        for name, source in api_cases():
            rows.append([name, client.request('EVAL', source, 0)])
        source = ("#!lua name=controlapis\nredis.register_function('controlapis',function(keys,args) "
                  "return {type(redis.replicate_commands),type(redis.debug),type(redis.breakpoint),"
                  "type(redis.set_repl),type(redis.acl_check_cmd),redis.REPL_ALL} end)")
        rows.append(['function load', client.request('FUNCTION', 'LOAD', 'REPLACE', source)])
        rows.append(['function APIs', client.request('FCALL', 'controlapis', 0)])
        assert client.request('ACL', 'SETUSER', 'lua-api-user', 'reset', 'on', '>password',
                              '+eval', '+get', '+subscribe', '~allowed/*', '&topic') == ['+', 'OK']
        with closing(Connection(port, protocol)) as restricted:
            assert restricted.request('AUTH', 'lua-api-user', 'password') == ['+', 'OK']
            for command in ["'GET','allowed/key'", "'GET','denied/key'", "'SET','allowed/key','v'",
                            "'SUBSCRIBE','topic'", "'SUBSCRIBE','denied'"]:
                rows.append(['restricted ' + command,
                             restricted.request('EVAL', 'return redis.acl_check_cmd(' + command + ')', 0)])
        client.request('ACL', 'DELUSER', 'lua-api-user')
    return rows


def propagation(args, port, protocol, configure_reference=False):
    rows = []
    with ExitStack() as stack:
        writer = stack.enter_context(closing(Connection(port, protocol)))
        if configure_reference:
            assert writer.request('CONFIG', 'SET', 'repl-diskless-sync-delay', 0) == ['+', 'OK']
            assert writer.request('CONFIG', 'SET', 'repl-ping-replica-period', 3600) == ['+', 'OK']
        follower_port = stack.enter_context(reference(args, 'bare'))
        follower = stack.enter_context(closing(Connection(follower_port, protocol)))
        assert follower.request('REPLICAOF', '127.0.0.1', port) == ['+', 'OK']
        assert eventually(lambda: info(follower).get('master_link_status') == 'up', 8)
        downstream = stack.enter_context(closing(Replica(port)))
        source = ("#!lua name=selectiverepl\nredis.register_function('selectiverepl',function(keys,args) "
                  "redis.set_repl(tonumber(args[1]));redis.call('SET',keys[1],10);"
                  "redis.call('INCR',keys[1]);redis.call('PUBLISH',keys[1],'message');"
                  "return redis.call('GET',keys[1]) end)")
        assert writer.request('FUNCTION', 'LOAD', 'REPLACE', source)[0] != '-'
        downstream.consume(offset(writer))
        marker = 0

        def finish(key):
            nonlocal marker
            frames = downstream.consume(offset(writer))
            marker += 1
            value = str(marker)
            assert writer.request('SET', 'selective/barrier', value) == ['+', 'OK']
            assert eventually(lambda: follower.request('GET', 'selective/barrier') == ['$', value.encode().hex()])
            downstream.consume(offset(writer))
            useful = [frame for frame in frames if frame[0].upper() not in (b'SELECT', b'MULTI', b'EXEC', b'REPLCONF')]
            return [writer.request('GET', key), follower.request('GET', key),
                    [frame[0].decode().upper() for frame in useful if frame[0].upper() != b'DEL'],
                    any(frame[0].upper() == b'PUBLISH' for frame in useful)]

        for function in (False, True):
            for mask in (0, 2, 3):
                key = f'selective/{protocol}/{function}/{mask}'
                if function:
                    command = ('FCALL', 'selectiverepl', 1, key, mask)
                else:
                    body = ("redis.set_repl(tonumber(ARGV[1]));redis.call('SET',KEYS[1],10);"
                            "redis.call('INCR',KEYS[1]);redis.call('PUBLISH',KEYS[1],'message');"
                            "return redis.call('GET',KEYS[1])")
                    command = ('EVAL', body, 1, key, mask)
                reply = writer.request(*command)
                rows.append([function, mask, reply, finish(key)])
        key = f'selective/{protocol}/mixed'
        mixed = ("redis.set_repl(0);redis.call('SET',KEYS[1],10);redis.set_repl(3);"
                 "redis.call('INCR',KEYS[1]);redis.set_repl(0);redis.call('INCRBY',KEYS[1],20);"
                 "redis.set_repl(2);redis.call('INCR',KEYS[1]);return redis.call('GET',KEYS[1])")
        rows.append(['mixed key', writer.request('EVAL', mixed, 1, key), finish(key)])
        key = f'selective/{protocol}/reset'
        writer.request('EVAL', 'redis.set_repl(0);return 1', 0)
        rows.append(['reset at invocation', writer.request('EVAL', "return redis.call('SET',KEYS[1],5)", 1, key), finish(key)])
        key = f'selective/{protocol}/error'
        body = "redis.set_repl(0);redis.call('SET',KEYS[1],8);redis.set_repl(3);redis.call('INCR',KEYS[1]);return redis.call('UNKNOWN')"
        error = writer.request('EVAL', body, 1, key)
        rows.append(['effects before script error', error[0] == '-', finish(key)])
    return rows


def primary_state(port, protocol):
    # Lua's network-propagation mask never selects which native WAL writes are
    # durable. Check every locally committed result after reopening Write/Sync.
    keys = [f'selective/{protocol}/{function}/{mask}'
            for function in (False, True) for mask in (0, 2, 3)]
    keys += [f'selective/{protocol}/{suffix}' for suffix in ('mixed', 'reset', 'error')]
    with closing(Connection(port, protocol)) as connection:
        return connection.request('MGET', *keys)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--redis-server', required=True)
    parser.add_argument('--nazo-server')
    parser.add_argument('--output', type=Path)
    args = parser.parse_args()
    checked = differences = 0
    with ExitStack() as stack:
        output = stack.enter_context(args.output.open('w')) if args.output else None
        for protocol in (2, 3):
            with reference(args, 'bare') as port:
                expected = [apis(port, protocol), propagation(args, port, protocol, True)]
            for mode in (None, 'write-group', 'sync-group') if args.nazo_server else (None,):
                actual = None
                if args.nazo_server:
                    with TemporaryDirectory() as directory:
                        with server(args.nazo_server, Path(directory), mode) as port:
                            actual = [apis(port, protocol), propagation(args, port, protocol)]
                            live = primary_state(port, protocol) if mode else None
                        if mode:
                            with server(args.nazo_server, Path(directory), mode) as port:
                                restored = primary_state(port, protocol)
                            checked += 1
                            differences += live != restored
                            if output:
                                output.write(json.dumps(dict(protocol=protocol, mode=mode,
                                    case='native recovery includes all local script writes',
                                    live=live, restored=restored, equal=live == restored)) + '\n')
                                output.flush()
                            if live != restored:
                                print(json.dumps(dict(protocol=protocol, mode=mode,
                                    case='native Lua recovery', live=live, restored=restored)), flush=True)
                scope = dict(protocol=protocol, mode=mode or 'memory')
                if output:
                    output.write(json.dumps(dict(scope=scope, reference=expected, candidate=actual)) + '\n')
                    output.flush()
                if actual is not None:
                    for group, (left, right) in enumerate(zip(expected, actual, strict=True)):
                        for index, (a, b) in enumerate(zip(left, right, strict=True)):
                            checked += 1
                            differences += a != b
                            if a != b:
                                print(json.dumps(dict(scope=scope, group=group, index=index, reference=a, candidate=b)), flush=True)
    print(json.dumps(dict(checks=checked, differences=differences)))
    raise SystemExit(bool(differences))


if __name__ == '__main__':
    main()
