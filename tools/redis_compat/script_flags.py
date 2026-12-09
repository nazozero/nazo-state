"""Lua capabilities, OOM, replica stale serving and dynamic cluster slots.

Every response is retained verbatim, including error codes and source locations.
Owned, disposable loopback servers are used for all roles and cluster changes.
"""
import argparse
from contextlib import ExitStack, closing
import hashlib
import json
from pathlib import Path
import socket
from tempfile import TemporaryDirectory
import time

from matrix import reference
from streams import server
from wire import Connection

FLAGS = [None, '', 'no-writes', 'allow-oom', 'allow-stale', 'no-cluster',
         'allow-cross-slot-keys', 'no-writes,allow-stale',
         'allow-oom,allow-stale', 'no-writes,allow-oom,allow-stale']
BODIES = ['return 1', "return redis.call('GET','key')", "return redis.call('SET','key','value')",
          "return redis.pcall('SET','key','value')", "return redis.call('SET')",
          "return redis.call('MGET','a','b')"]


def source(flags, body):
    return body if flags is None else '#!lua' + (' flags=' + flags if flags else '') + '\n' + body


def library():
    lines = ['#!lua name=capabilities']
    for index, flags in enumerate(FLAGS[1:]):
        names = ','.join(repr(flag) for flag in flags.split(',') if flag)
        lines.append("redis.register_function{function_name='f%d',flags={%s},callback=function(keys,args) "
                     "if args[1]=='get' then return redis.call('GET','key') "
                     "elseif args[1]=='set' then return redis.call('SET','key','value') "
                     "elseif args[1]=='cross' then redis.call('SET','a','a'); return redis.call('SET','b','b') "
                     "else return 1 end end}" % (index, names))
    return '\n'.join(lines)


def ordinary_cases():
    yield ['FLUSHALL']
    yield ['SET', 'key', 'value']
    yield ['FUNCTION', 'LOAD', 'REPLACE', library()]
    for flags in FLAGS:
        for body in BODIES:
            program = source(flags, body)
            yield ['SCRIPT', 'LOAD', program]
            for command in ['EVAL', 'EVAL_RO', 'EVALSHA', 'EVALSHA_RO']:
                yield [command, hashlib.sha1(program.encode()).hexdigest() if 'SHA' in command else program, 0]
    for bad in ['#!lua', '#!lua flags=no-writes', '#!python\nreturn 1',
                '#!lua flags=unknown\nreturn 1', '#!lua name=x\nreturn 1',
                '#!lua flags=,no-writes\nreturn 1', '#!lua flags=no-writes,\nreturn 1',
                '#!lua flags=NO-WRITES\nreturn 1']:
        yield ['EVAL', bad, 0]
        yield ['SCRIPT', 'LOAD', bad]
    for program in ['#!lua flags=\nreturn 1', '#!lua\tflags=no-writes\r\nreturn 1',
                    '#!lua flags=allow-oom flags=no-writes\nreturn 1']:
        yield ['EVAL_RO', program, 0]
    for body in ["error('OOM user supplied')", "redis.call('LPUSH','wrongtype','v')",
                 "return redis.call('not_a_command')", "return redis.pcall('not_a_command')"]:
        yield ['SET', 'wrongtype', 'x']
        yield ['EVAL', body, 0]
    yield from function_cases()


def function_cases():
    for index, _ in enumerate(FLAGS[1:]):
        for mode in ['constant', 'get', 'set', 'cross']:
            for command in ['FCALL', 'FCALL_RO']:
                yield [command, 'f' + str(index), 0, mode]


def admission_cases():
    for flags in FLAGS:
        for body in BODIES[:5]:
            for command in ['EVAL', 'EVAL_RO']:
                yield [command, source(flags, body), 0]
    yield ['EVALSHA', '0' * 40, 0]
    yield ['FCALL', 'absent_function', 0]
    yield from function_cases()


def cluster_cases():
    yield ['FUNCTION', 'LOAD', 'REPLACE', library()]
    for flags in FLAGS:
        for body in ['return 1', "redis.call('SET','a','a'); return redis.call('SET','b','b')",
                     "return redis.call('MGET','a','b')",
                     "return redis.call('MSET','{one}:a','a','{one}:b','b')",
                     "return redis.call('GET','b')"]:
            yield ['EVAL', source(flags, body), 0]
            yield ['EVAL', source(flags, body), 1, 'a']
    yield from function_cases()


def exercise(oracle, candidate, record, cluster=False):
    def both(*command, phase):
        expected = oracle.request(*command)
        actual = candidate.request(*command) if candidate else expected
        record(dict(phase=phase, request_hex=[(value if isinstance(value, bytes) else str(value).encode()).hex()
                                            for value in command], reference=expected, candidate=actual,
                    equal=expected == actual))
        return expected

    if cluster:
        for connection in [oracle, candidate]:
            if connection is None:
                continue
            result = connection.request('CLUSTER', 'ADDSLOTSRANGE', 0, 16383)
            if result != ['+', 'OK']:
                raise AssertionError(('slot setup', result))
            deadline = time.monotonic() + 6
            while connection.request('SET', 'key', 'value') != ['+', 'OK']:
                if time.monotonic() > deadline:
                    raise AssertionError('cluster did not become ready')
                time.sleep(.05)
        for command in cluster_cases():
            both(*command, phase='cluster')
        return

    for command in ordinary_cases():
        both(*command, phase='ordinary')
    both('CONFIG', 'SET', 'maxmemory-policy', 'noeviction', phase='oom-setup')
    both('CONFIG', 'SET', 'maxmemory', 1, phase='oom-setup')
    for command in admission_cases():
        both(*command, phase='oom')
    both('EVAL', "redis.call('DEL','absent'); return redis.call('SET','first-write','x')", 0, phase='oom')
    both('CONFIG', 'SET', 'maxmemory', 0, phase='oom-end')
    both('REPLICAOF', '127.0.0.1', 1, phase='replica-setup')
    for serve in ['yes', 'no']:
        both('CONFIG', 'SET', 'replica-serve-stale-data', serve, phase='replica-setup')
        for command in [['GET', 'key'], ['SET', 'key', 'v'], ['PING'], ['CONFIG', 'GET', 'slave-serve-stale-data'],
                        ['CONFIG', 'GET', 'replica-serve-stale-data'], *admission_cases()]:
            both(*command, phase='replica-' + serve)
    both('CONFIG', 'SET', 'slave-serve-stale-data', 'yes', phase='replica-end')
    both('CONFIG', 'GET', 'replica-serve-stale-data', phase='replica-end')
    both('CONFIG', 'SET', 'replica-serve-stale-data', 'perhaps', phase='replica-end')
    both('CONFIG', 'SET', 'slave-serve-stale-data', 'no', 'replica-serve-stale-data', 'yes', phase='replica-end')
    both('REPLICAOF', 'NO', 'ONE', phase='replica-end')


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--redis-server', required=True)
    parser.add_argument('--modules', required=True, type=Path)
    parser.add_argument('--candidate')
    parser.add_argument('--output', required=True, type=Path)
    parser.add_argument('--only', choices=['standalone', 'cluster'])
    args = parser.parse_args()
    totals = {'observations': 0, 'differences': 0}
    with args.output.open('w') as output:
        for cluster in [False, True]:
            if args.only and cluster != (args.only == 'cluster'):
                continue
            for protocol in [2, 3]:
                for mode in ([None, 'sync-group'] if args.candidate else [None]):
                    with TemporaryDirectory() as directory, ExitStack() as stack:
                        oracle = stack.enter_context(closing(Connection(stack.enter_context(
                            reference(args, 'cluster' if cluster else 'distribution')), protocol)))
                        extra = []
                        if cluster:
                            with socket.socket() as reservation:
                                reservation.bind(('127.0.0.1', 0))
                                bus_port = reservation.getsockname()[1]
                            extra = ['--cluster-enabled', 'yes', '--cluster-port', str(bus_port),
                                     '--cluster-bus-port-protected-mode', 'no', '--cluster-config-file',
                                     str(Path(directory) / 'nodes.conf')]
                        candidate = stack.enter_context(closing(Connection(stack.enter_context(
                            server(args.candidate, Path(directory), mode, extra)), protocol))) if args.candidate else None
                        def record(row):
                            totals['observations'] += 1
                            totals['differences'] += not row['equal']
                            output.write(json.dumps(dict(protocol=protocol, mode=mode or 'memory', **row)) + '\n')
                            output.flush()
                        exercise(oracle, candidate, record, cluster)
    print(json.dumps(totals), flush=True)
    if totals['differences']:
        raise SystemExit(1)


if __name__ == '__main__':
    main()
