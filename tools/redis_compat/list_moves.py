"""Same-key moves retain the surviving object's expiry, protection and access state."""
import argparse
from contextlib import closing
import json
from pathlib import Path
from tempfile import TemporaryDirectory

from search_indexed_expiry import reference
from streams import server
from wire import Connection


def commands(key, length):
    yield ('RPOPLPUSH', key, key)
    yield ('BRPOPLPUSH', key, key, 1)
    for source, target in (('LEFT', 'RIGHT'), ('RIGHT', 'LEFT'), ('LEFT', 'LEFT'), ('RIGHT', 'RIGHT')):
        yield ('LMOVE', key, key, source, target)
        yield ('BLMOVE', key, key, source, target, 1)
    for order in ('OBO', 'BULK'):
        yield ('LMOVEM', key, key, 'LEFT', 'RIGHT', 'EXACTLY', length, order)
        yield ('BLMOVEM', key, key, 'RIGHT', 'LEFT', 1, 'COUNT', length, order)


def exercise(port, protocol):
    result = []
    with closing(Connection(port, protocol)) as c:
        def q(*command):
            reply = c.request(*command)
            result.append([list(command), reply])
            return reply

        assert q('CONFIG', 'SET', 'maxmemory-policy', 'allkeys-lfu', 'lfu-log-factor', 0,
                 'lfu-decay-time', 0) == ['+', 'OK']
        for scope in ('direct', 'lua', 'exec'):
            for length in (1, 4):
                for index, command in enumerate(commands('move:key', length)):
                    q('DEL', 'move:key')
                    q('RPUSH', 'move:key', *[f'value-{i}' for i in range(length)])
                    q('PEXPIREAT', 'move:key', 1900000000000)
                    q('BLESS', 'SET', 'move:key', 'NO-EVICT')
                    for _ in range(7):
                        c.request('LLEN', 'move:key')
                    q('OBJECT', 'FREQ', 'move:key')
                    if scope == 'direct':
                        q(*command)
                    elif scope == 'lua':
                        q('EVAL', 'return redis.call(unpack(ARGV))', 0, *command)
                    else:
                        q('MULTI')
                        q(*command)
                        q('EXEC')
                    q('OBJECT', 'FREQ', 'move:key')
                    q('PEXPIRETIME', 'move:key')
                    q('BLESS', 'GET', 'move:key')
                    q('LRANGE', 'move:key', 0, -1)
        # The source can be a private value introduced earlier in the scope.
        q('EVAL', "redis.call('DEL','move:new');redis.call('RPUSH','move:new','x');"
          "redis.call('PEXPIREAT','move:new',1900000000000);"
          "redis.call('BLESS','SET','move:new','NO-EVICT');"
          "for i=1,7 do redis.call('LLEN','move:new') end;"
          "local before=redis.call('OBJECT','FREQ','move:new');"
          "redis.call('LMOVE','move:new','move:new','LEFT','RIGHT');"
          "return {before,redis.call('OBJECT','FREQ','move:new'),"
          "redis.call('PEXPIRETIME','move:new'),redis.call('BLESS','GET','move:new')}", 0)
        state = [c.request('LRANGE', 'move:key', 0, -1), c.request('PEXPIRETIME', 'move:key'),
                 c.request('BLESS', 'GET', 'move:key'), c.request('LRANGE', 'move:new', 0, -1),
                 c.request('PEXPIRETIME', 'move:new'), c.request('BLESS', 'GET', 'move:new')]
    return result, state


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--redis-server', required=True)
    parser.add_argument('--modules', type=Path, required=True)
    parser.add_argument('--nazo-server')
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    checks = differences = 0
    with args.output.open('w') as output:
        for protocol in (2, 3):
            with reference(args) as port:
                expected, state = exercise(port, protocol)
            output.write(json.dumps(dict(implementation='redis', protocol=protocol,
                                         observations=expected, state=state)) + '\n')
            output.flush()
            if not args.nazo_server:
                continue
            for mode in (None, 'write-group', 'sync-group'):
                with TemporaryDirectory() as directory:
                    root = Path(directory)
                    with server(args.nazo_server, root, mode) as port:
                        actual, actual_state = exercise(port, protocol)
                    assert len(expected) == len(actual)
                    diff = [dict(index=i, reference=left, candidate=right)
                            for i, (left, right) in enumerate(zip(expected, actual)) if left != right]
                    checks += len(actual)
                    differences += len(diff)
                    output.write(json.dumps(dict(implementation=mode or 'memory', protocol=protocol,
                                                 observations=actual, differences=diff)) + '\n')
                    output.flush()
                    assert state == actual_state, (protocol, mode, state, actual_state)
                    if mode:
                        with server(args.nazo_server, root, mode) as port, closing(Connection(port, protocol)) as c:
                            reopened = [c.request('LRANGE', 'move:key', 0, -1), c.request('PEXPIRETIME', 'move:key'),
                                        c.request('BLESS', 'GET', 'move:key'), c.request('LRANGE', 'move:new', 0, -1),
                                        c.request('PEXPIRETIME', 'move:new'), c.request('BLESS', 'GET', 'move:new')]
                        assert state == reopened, (protocol, mode, state, reopened)
                        checks += len(state)
        print(json.dumps(dict(checks=checks, differences=differences)), flush=True)
    raise SystemExit(bool(differences))


if __name__ == '__main__':
    main()
