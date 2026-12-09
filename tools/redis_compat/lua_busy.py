"""Bounded Lua execution, BUSY admission and WATCH ordering on real sockets."""
import argparse
from concurrent.futures import ThreadPoolExecutor
from contextlib import closing
from copy import deepcopy
import json
from pathlib import Path
from tempfile import TemporaryDirectory
import time

from hash_expiry import reference
from streams import server
from wire import Connection


def delay(seconds=.35):
    # Every program terminates by itself. os.clock advances while Redis keeps
    # command-visible wall time fixed for the enclosing script.
    return f"local deadline=os.clock()+{seconds};repeat until os.clock()>=deadline;"


def as_map(value):
    if value[0] == '%':
        return {bytes.fromhex(k[1]).decode(): v for k, v in value[1]}
    assert value[0] == '*', value
    return {bytes.fromhex(k[1]).decode(): v for k, v in zip(value[1][::2], value[1][1::2])}


def flow(port, version):
    rows = []
    with closing(Connection(port, version)) as control, closing(Connection(port, version)) as worker, \
            closing(Connection(port, version)) as watcher, ThreadPoolExecutor(max_workers=2) as pool:
        def query(client, *args):
            reply = client.request(*args)
            rows.append([list(args), reply])
            return reply

        def busy(command, duration=1):
            future = pool.submit(worker.request, *command)
            deadline = time.monotonic() + duration + 2
            while time.monotonic() < deadline:
                value = control.request('PING')
                if value[0] == '-' and value[1].startswith('BUSY '):
                    rows.append(['entered BUSY', value])
                    return future
                assert not future.done(), ('no BUSY admission', future.result(), value)
                time.sleep(.002)
            raise AssertionError('no bounded BUSY transition')

        def completed(future, label):
            value = future.result(timeout=4)
            rows.append([label, value])
            return value

        query(control, 'FLUSHDB')
        query(control, 'FUNCTION', 'FLUSH')
        query(control, 'CONFIG', 'SET', 'lua-time-limit', 15)
        query(control, 'CONFIG', 'GET', 'lua-time-limit', 'busy-reply-threshold')
        source = delay(1) + 'return 42'
        pending = busy(('EVAL', source, 0))
        for command in [('GET', 'busy:key'), ('GET',), ('NO_SUCH_COMMAND',),
                        ('CLIENT', 'PAUSE', 10), ('CLIENT', 'UNPAUSE'),
                        ('FUNCTION', 'STATS'), ('FUNCTION', 'KILL')]:
            query(control, *command)
        query(watcher, 'WATCH', 'busy:key')
        query(watcher, 'UNWATCH')
        query(watcher, 'MULTI')
        query(watcher, 'GET', 'busy:key')
        query(watcher, 'EXEC')
        query(watcher, 'DISCARD')
        query(control, 'SCRIPT', 'KILL')
        killed = completed(pending, 'read-only EVAL killed')
        assert killed[0] == '-' and 'Script killed by user with SCRIPT KILL' in killed[1], killed
        query(control, 'PING')

        # A finite write script remains running after an UNKILLABLE response.
        source = "redis.call('SET','busy:written','kept');" + delay(.3) + 'return 7'
        pending = busy(('EVAL', source, 0))
        query(control, 'SCRIPT', 'KILL')
        completed(pending, 'write EVAL completed')
        query(control, 'GET', 'busy:written')

        # WATCH's registration point lies between earlier and later Lua writes.
        for label, before, after in [
            ('earlier write', "redis.call('SET',KEYS[1],'same');", ''),
            ('later write', '', "redis.call('SET',KEYS[1],'later');"),
            ('later identical write', '', "redis.call('SET',KEYS[1],'same');"),
            ('later absent delete', '', "redis.call('DEL',KEYS[2]);"),
            ('later expiry', '', "redis.call('PEXPIRE',KEYS[1],100000);"),
        ]:
            query(control, 'SET', 'busy:watch', 'same')
            query(control, 'DEL', 'busy:absent')
            source = before + delay(.25) + after + 'return 9'
            pending = busy(('EVAL', source, 2, 'busy:watch', 'busy:absent'))
            query(watcher, 'WATCH', 'busy:watch', 'busy:absent')
            completed(pending, label + ' finished')
            query(watcher, 'MULTI')
            query(watcher, 'GET', 'busy:watch')
            query(watcher, 'EXEC')

        query(control, 'SET', 'busy:expiry', 'alive', 'PX', 80)
        pending = busy(('EVAL', delay(.22) + 'return 1', 0))
        time.sleep(.09)
        query(watcher, 'WATCH', 'busy:expiry')
        completed(pending, 'frozen script clock')
        query(watcher, 'MULTI')
        query(watcher, 'PING')
        query(watcher, 'EXEC')

        # FCALL exposes its real active command and library counts without
        # acquiring the running function VM or its keyspace locks.
        library = "#!lua name=busy_lib\nredis.register_function('busy_function',function(keys,args) " + delay(1) + 'return 13 end)'
        query(control, 'FUNCTION', 'LOAD', library)
        call = ('FCALL', 'busy_function', 1, 'busy:key', 'argument')
        pending = busy(call)
        raw_stats = query(control, 'FUNCTION', 'STATS')
        stats = as_map(raw_stats)
        running = as_map(stats['running_script'])
        assert running['name'] == ['$', b'busy_function'.hex()], raw_stats
        assert running['command'] == ['*', [['$', str(v).encode().hex()] for v in call]], raw_stats
        duration = running['duration_ms']
        assert duration[0] == ':' and 0 <= int(duration[1]) < 5000, raw_stats
        # Retain the raw duration in the transcript; only comparison treats
        # the measured time as a range, not an exact cross-process value.
        query(control, 'SCRIPT', 'KILL')
        query(control, 'FUNCTION', 'KILL')
        completed(pending, 'read-only FCALL killed')
        query(control, 'FUNCTION', 'STATS')

        # Threshold zero suppresses BUSY replies; it does not cancel scripts.
        query(control, 'CONFIG', 'SET', 'busy-reply-threshold', 0)
        pending = pool.submit(worker.request, 'EVAL', delay(.12) + 'return 21', 0)
        time.sleep(.03)
        query(control, 'PING')
        completed(pending, 'zero threshold finite script')
        query(control, 'CONFIG', 'SET', 'lua-time-limit', 15)
        source = "#!lua name=load_timeout\nlocal n=0;for i=1,200000000 do n=n+i end;redis.register_function('never',function() return n end)"
        query(control, 'FUNCTION', 'LOAD', source)
        query(control, 'PING')
        query(control, 'CONFIG', 'SET', 'lua-time-limit', 5000)
        pending = pool.submit(worker.request, 'EVAL', delay(.12) + 'return 29', 0)
        time.sleep(.025)
        query(control, 'SCRIPT', 'KILL')
        completed(pending, 'KILL before threshold waits for finite completion')
    return rows


def long_running(port):
    with closing(Connection(port)) as connection:
        connection.sock.settimeout(12)
        assert connection.request('CONFIG', 'SET', 'lua-time-limit', 15) == ['+', 'OK']
        reply = connection.request('EVAL', delay(5.1) + 'return 51', 0)
        assert reply == [':', '51'], reply
        return reply


def comparable(rows):
    rows = deepcopy(rows)
    for command, reply in rows:
        if command == ['CONFIG', 'GET', 'lua-time-limit', 'busy-reply-threshold'] and reply[0] == '*':
            # CONFIG GET's RESP2 array encodes a map. Independent Redis starts
            # return these same entries in either hash iteration order.
            reply[1] = sorted(zip(reply[1][::2], reply[1][1::2]), key=repr)
        if command == ['FUNCTION', 'STATS'] and reply[0] in ('*', '%'):
            running = as_map(reply)['running_script']
            if running[0] in ('*', '%'):
                value = as_map(running)['duration_ms']
                value[1] = 'validated elapsed milliseconds'
    return rows


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--redis-server', required=True, type=lambda p: Path(p).resolve())
    parser.add_argument('--nazo-server', type=lambda p: Path(p).resolve())
    args = parser.parse_args()
    checks = differences = 0
    with reference(args) as port:
        expected = {version: flow(port, version) for version in (2, 3)}
        reference_long = long_running(port)
    if args.nazo_server is None:
        print(json.dumps({'reference': expected, 'finite_5_second_script': reference_long}), flush=True)
        return
    for mode in (None, 'sync-group'):
        with TemporaryDirectory() as folder, server(args.nazo_server, Path(folder), mode) as candidate:
            actual_long = long_running(candidate)
            checks += 1
            differences += actual_long != reference_long
            print(json.dumps({'mode': mode or 'memory', 'case': 'finite 5 second script', 'reference': reference_long, 'candidate': actual_long, 'equal': actual_long == reference_long}), flush=True)
            for version in (2, 3):
                actual = flow(candidate, version)
                left, right = comparable(expected[version]), comparable(actual)
                assert len(left) == len(right)
                for i, (a, b) in enumerate(zip(left, right)):
                    checks += 1
                    differences += a != b
                    print(json.dumps({'mode': mode or 'memory', 'resp': version, 'case': i,
                                      'reference': expected[version][i], 'candidate': actual[i],
                                      'equal': a == b}), flush=True)
    print(json.dumps({'lua_busy_observations': checks, 'differences': differences}), flush=True)
    assert differences == 0


if __name__ == '__main__':
    main()
