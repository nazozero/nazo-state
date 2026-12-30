"""Hash field expiration, fixed command clocks, logical key liveness and recovery."""
import argparse
from contextlib import closing, contextmanager
import json
from pathlib import Path
from tempfile import TemporaryDirectory
import time
import socket

from matrix import running
from streams import server
from wire import Connection


FUTURE = 3333333333333


@contextmanager
def reference(args):
    with TemporaryDirectory() as directory, socket.socket() as reservation:
        directory = Path(directory)
        reservation.bind(('127.0.0.1', 0))
        port = reservation.getsockname()[1]
        reservation.close()
        cmd = [args.redis_server, '--bind', '127.0.0.1', '--port', str(port), '--save', '',
               '--enable-debug-command', 'yes', '--logfile', str(directory / 'server.log')]
        with running(cmd, directory, port) as ready:
            yield ready


def passive(port, version):
    rows = []
    operations = [
        ('GET',), ('TYPE',), ('EXISTS',), ('HLEN',), ('HGETALL',), ('HKEYS',), ('HVALS',),
        ('HGET', 'a'), ('HGET', 'missing'), ('HMGET', 'a', 'c'), ('HEXISTS', 'a'), ('HSTRLEN', 'a'),
        ('HDEL', 'a'), ('HDEL', 'missing'), ('HSET', 'a', 3), ('HSET', 'd', 3),
        ('HSETNX', 'a', 3), ('HINCRBY', 'a', 3), ('HINCRBYFLOAT', 'a', .5),
        ('HGETEX', 'FIELDS', 1, 'a'), ('HGETEX', 'PERSIST', 'FIELDS', 1, 'a'),
        ('HGETDEL', 'FIELDS', 1, 'a'), ('HSETEX', 'FIELDS', 1, 'a', 3),
        ('HSETEX', 'KEEPTTL', 'FIELDS', 1, 'a', 3),
        ('HSETEX', 'FXX', 'FIELDS', 2, 'a', 3, 'c', 4),
        ('HSETEX', 'FNX', 'FIELDS', 2, 'a', 3, 'c', 4),
        ('HSETEX', 'FXX', 'FIELDS', 2, 'missing', 3, 'a', 4),
        ('HSETEX', 'FNX', 'FIELDS', 2, 'b', 3, 'a', 4),
        ('HPEXPIREAT', FUTURE, 'FIELDS', 1, 'a'),
        ('HPEXPIREAT', FUTURE, 'NX', 'FIELDS', 1, 'a'),
        ('HPEXPIREAT', FUTURE, 'XX', 'FIELDS', 1, 'a'),
        ('HPEXPIREAT', FUTURE, 'GT', 'FIELDS', 1, 'a'),
        ('HPEXPIREAT', FUTURE, 'LT', 'FIELDS', 1, 'a'),
        ('HPERSIST', 'FIELDS', 1, 'a'), ('HTTL', 'FIELDS', 1, 'a'),
        ('HPTTL', 'FIELDS', 1, 'a'), ('HPEXPIRETIME', 'FIELDS', 1, 'a'),
        ('HRANDFIELD', 100, 'WITHVALUES'), ('HSCAN', 0, 'COUNT', 1000),
    ]
    with closing(Connection(port, version)) as watcher, closing(Connection(port, version)) as writer:
        for layout in ('single', 'partial', 'all'):
            for index, operation in enumerate(operations):
                key = f'hfe{version}/passive/{layout}/{index}'
                writer.request('HSET', key, 'a', 1)
                if layout == 'partial': writer.request('HSET', key, 'b', 2)
                if layout == 'all': writer.request('HSET', key, 'c', 3)
                writer.request('PEXPIREAT', key, FUTURE)
                writer.request('HPEXPIRE', key, 10, 'FIELDS', 2 if layout == 'all' else 1, *(['a', 'c'] if layout == 'all' else ['a']))
                watcher.request('WATCH', key)
                time.sleep(.02)
                cmd = (operation[0], key, *operation[1:])
                result = writer.request(*cmd)
                if operation[0] in ('HKEYS', 'HVALS') and result[0] == '*': result[1].sort(key=repr)
                if operation[0] == 'HGETALL' and result[0] == '*':
                    result[1] = sorted(zip(result[1][::2], result[1][1::2]), key=repr)
                if operation[0] == 'HRANDFIELD' and result[0] == '*':
                    result[1] = sorted(zip(result[1][::2], result[1][1::2]), key=repr) if version == 2 else sorted(result[1], key=repr)
                watcher.request('MULTI')
                watcher.request('PING')
                outcome = [result, writer.request('TYPE', key), writer.request('PEXPIRETIME', key),
                           writer.request('HLEN', key), watcher.request('EXEC')]
                rows.append([layout, operation, outcome])
    return rows


def active(port, version, *, peer='server'):
    rows = []
    controls = []

    def require(key, phase, actual, expected):
        observation = {'key': key, 'phase': phase, 'expected': expected, 'actual': actual}
        controls.append(observation)
        if actual != expected:
            print(json.dumps({'resp': version, 'port': port, 'peer': peer,
                              'active_watch_precondition_failed': observation,
                              'observations': rows}), flush=True)
            raise AssertionError(('active WATCH precondition failed', observation))

    with closing(Connection(port, version)) as watcher, closing(Connection(port, version)) as writer:
        for complete in (False, True):
            key = f'hfe{version}/active/{complete}'
            # A durable acknowledgement or scheduler delay can outlast the TTL.
            # Keep the physical hash until WATCH has registered; setting the
            # TTL after WATCH would itself invalidate it and mask expiry bugs.
            require(key, 'disable active expiry',
                    writer.request('DEBUG', 'SET-ACTIVE-EXPIRE', 0), ['+', 'OK'])
            rows.append(writer.request('HSET', key, 'short', 1))
            if not complete: rows.append(writer.request('HSET', key, 'long', 2))
            rows.append(writer.request('HPEXPIRE', key, 40, 'FIELDS', 1, 'short'))
            rows.append(watcher.request('WATCH', key))
            require(key, 'WATCH registered', rows[-1], ['+', 'OK'])
            require(key, 'physical fields after WATCH', writer.request('HLEN', key),
                    [':', '1' if complete else '2'])
            require(key, 'enable active expiry',
                    writer.request('DEBUG', 'SET-ACTIVE-EXPIRE', 1), ['+', 'OK'])
            # Only active expiry may mutate this key from here through EXEC.
            until = time.monotonic() + 3
            expected = [':', '0' if complete else '1']
            while time.monotonic() < until:
                result = writer.request('HLEN', key)
                if result == expected: break
                time.sleep(.02)
            else: raise AssertionError(('active expiry timed out', key, result, expected))
            key_type = writer.request('TYPE', key)
            rows += [result, key_type, watcher.request('MULTI'),
                     watcher.request('PING'), watcher.request('EXEC')]
            controls.append({'key': key, 'phase': 'expiry after WATCH',
                             'expected': ['*', None] if version == 2 else ['_', ''],
                             'actual': rows[-1]})
            if complete:
                require(key, 'absent before new WATCH', key_type, ['+', 'none'])
                # No recreation or TTL write: watching the already absent key
                # must not inherit the preceding generation's invalidation.
                controls.append({'key': key, 'phase': 'WATCH after complete expiry',
                                 'expected': [['+', 'OK'], ['+', 'OK'], ['+', 'QUEUED'],
                                              ['*', [['+', 'PONG']]]],
                                 'actual': [watcher.request('WATCH', key), watcher.request('MULTI'),
                                            watcher.request('PING'), watcher.request('EXEC')]})
    return rows, controls


def cases(version):
    key = f'hfe{version}/h'
    for cmd in ('HEXPIRE', 'HPEXPIRE', 'HEXPIREAT', 'HPEXPIREAT', 'HTTL', 'HPTTL',
                'HEXPIRETIME', 'HPEXPIRETIME', 'HPERSIST', 'HGETEX', 'HSETEX', 'HGETDEL'):
        yield (cmd,)
        yield (cmd, key)
    yield ('HSET', key, 'a', 1, 'b', 2, 'c', 3)
    yield ('HPEXPIREAT', key, FUTURE, 'FIELDS', 4, 'a', 'b', 'no', 'a')
    yield ('HPEXPIRETIME', key, 'FIELDS', 4, 'a', 'b', 'c', 'no')
    yield ('HEXPIRETIME', key, 'FIELDS', 3, 'a', 'b', 'c')
    yield ('HGETEX', key, 'FIELDS', 4, 'a', 'b', 'c', 'a')
    yield ('HGETEX', key, 'PERSIST', 'FIELDS', 2, 'a', 'no')
    yield ('HPEXPIRETIME', key, 'FIELDS', 3, 'a', 'b', 'c')
    for condition in ('NX', 'XX', 'GT', 'LT'):
        for delta in (0, 1, -1):
            yield ('HPEXPIREAT', key, FUTURE + delta, 'FIELDS', 3, 'a', 'b', 'c', condition)
            yield ('HPEXPIRETIME', key, 'FIELDS', 3, 'a', 'b', 'c')
    yield ('HPERSIST', key, 'FIELDS', 4, 'a', 'a', 'b', 'no')
    yield ('HPEXPIREAT', key, FUTURE, 'NX', 'NX', 'FIELDS', 1, 'a')
    yield ('HPEXPIREAT', key, FUTURE, 'FIELDS', 1, 'b', 'GT', 'XX')
    yield ('HINCRBY', key, 'a', 2)
    yield ('HINCRBYFLOAT', key, 'a', .5)
    yield ('HPEXPIRETIME', key, 'FIELDS', 1, 'a')
    yield ('HSETNX', key, 'a', 'no')
    yield ('HSET', key, 'a', 7)
    yield ('HPEXPIRETIME', key, 'FIELDS', 1, 'a')
    yield ('HSETEX', key, 'PXAT', FUTURE, 'FIELDS', 2, 'a', 10, 'b', 11)
    yield ('HSETEX', key, 'KEEPTTL', 'FIELDS', 1, 'a', 12)
    yield ('HPEXPIRETIME', key, 'FIELDS', 2, 'a', 'b')
    yield ('HSETEX', key, 'FXX', 'FIELDS', 2, 'a', 8, 'missing', 9)
    yield ('HSETEX', key, 'FNX', 'FIELDS', 2, 'fresh', 8, 'a', 9)
    yield ('HMGET', key, 'a', 'b', 'fresh', 'missing')
    yield ('HSETEX', key, 'FNX', 'FIELDS', 2, 'fresh', 8, 'fresh', 9)
    yield ('HSETEX', key, 'FIELDS', 2, 'a', 20, 'b', 21, 'FXX')
    yield ('HPEXPIRETIME', key, 'FIELDS', 3, 'a', 'b', 'fresh')
    yield ('HGETEX', key, 'FIELDS', 3, 'a', 'a', 'b', 'PX', 0)
    yield ('HGETDEL', key, 'FIELDS', 4, 'fresh', 'fresh', 'c', 'a')
    yield ('TYPE', key)
    yield ('HSETEX', key, 'PX', 0, 'FIELDS', 1, 'a', 1)
    yield ('EXISTS', key)
    yield ('HSET', key, 'a', 1, 'b', 2, 'c', 3)
    yield ('HPEXPIRE', key, 0, 'FIELDS', 3, 'a', 'a', 'missing')
    yield ('HMGET', key, 'a', 'b', 'c')
    yield ('HPEXPIRE', key, -1, 'FIELDS', 1, 'b')
    yield ('HPEXPIREAT', key, 1 << 46, 'FIELDS', 1, 'b')
    yield ('HEXPIREAT', key, ((1 << 46) - 1) // 1000, 'FIELDS', 1, 'b')
    yield ('HEXPIREAT', key, ((1 << 46) - 1) // 1000 + 1, 'FIELDS', 1, 'b')
    yield ('HPEXPIREAT', key, (1 << 46) - 1, 'FIELDS', 1, 'c')
    yield ('HEXPIRETIME', key, 'FIELDS', 2, 'b', 'c')
    for cmd in ('HEXPIRE', 'HPEXPIRE', 'HEXPIREAT', 'HPEXPIREAT'):
        for opts in [('FIELDS', 0, 'a'), ('FIELDS', 'bad', 'a'), ('FIELDS', 3, 'a'),
                     ('FIELDS', 1, 'a', 'FIELDS', 1, 'a'), ('NX', 'XX', 'GT'),
                     ('FIELDS', 1, 'a', 'BAD'), ('XX', 'FIELDS')]:
            yield (cmd, key, 12, *opts)
    for cmd in ('HTTL', 'HPTTL', 'HEXPIRETIME', 'HPEXPIRETIME', 'HPERSIST', 'HGETDEL'):
        for opts in [('bad', 1, 'b'), ('FIELDS', 0, 'b'), ('FIELDS', 2, 'b'),
                     ('FIELDS', 'bad', 'b'), ('FIELDS', 1, 'b', 'c')]:
            yield (cmd, key, *opts)
    for cmd in ('HGETEX', 'HSETEX'):
        fields = ('FIELDS', 1, 'b', 'value') if cmd == 'HSETEX' else ('FIELDS', 1, 'b')
        for opts in [('EX', -1), ('PX', 1 << 46), ('EX', 'bad'), ('XX',),
                     ('EX',), ('EX', 10, 'PX', 20), ('FIELDS',), ('FIELDS', 0, 'a')]:
            yield (cmd, key, *fields, *opts)
    bad = key + '/wrong'
    yield ('SET', bad, 'string')
    for cmd in ('HEXPIRE', 'HPEXPIRE', 'HEXPIREAT', 'HPEXPIREAT'):
        yield (cmd, bad, 'wrong', 'FIELDS', 1, 'a')
    for cmd in ('HTTL', 'HPTTL', 'HEXPIRETIME', 'HPEXPIRETIME', 'HPERSIST', 'HGETDEL', 'HGETEX'):
        yield (cmd, bad, 'BAD', 'x', 'y')
    yield ('HSETEX', bad, 'BAD', 'x', 'y', 'z')
    yield ('HSETEX', bad, 'FIELDS', 1, 'a', 'value')
    yield ('MULTI',)
    yield ('HSET', key, 'clock', 1)
    yield ('HPEXPIRE', key, 1234, 'FIELDS', 1, 'clock')
    yield ('HPTTL', key, 'FIELDS', 1, 'clock')
    yield ('HTTL', key, 'FIELDS', 1, 'clock')
    yield ('HGETEX', key, 'PX', 0, 'FIELDS', 2, 'clock', 'clock')
    yield ('HGET', key, 'clock')
    yield ('EXEC',)
    yield ('MULTI',)
    yield ('HSET', key, 'clock', 'v')
    yield ('HPEXPIRE', key, 1234, 'FIELDS', 1, 'clock')
    yield ('HPTTL', key, 'FIELDS', 1, 'clock')
    yield ('HTTL', key, 'FIELDS', 1, 'clock')
    yield ('EXEC',)
    yield ('HSETEX', key, 'PXAT', FUTURE, 'FIELDS', 2, 'persisted', 'ok', 'clock', 'done')
    yield ('MULTI',)
    yield ('HPERSIST', key, 'FIELDS', 1, 'persisted')
    yield ('HSETEX', key, 'PXAT', FUTURE + 1000, 'FIELDS', 1, 'durable', 'batch')
    yield ('EXEC',)


@contextmanager
def live_field_setup(key):
    # A synchronous commit can outlast a short field TTL. WATCH and PEXPIRE
    # must see the live hash, even when active expiration is running.
    ttl_ms = 250
    started = time.monotonic()
    yield ttl_ms
    elapsed = time.monotonic() - started
    if elapsed >= ttl_ms / 1000:
        raise AssertionError(('setup exceeded field TTL', key, elapsed))
    time.sleep(ttl_ms / 1000 + .05)


def timed(port, version):
    rows = []
    key = f'hfe{version}/timed'
    with closing(Connection(port, version)) as watcher, closing(Connection(port, version)) as writer:
        def q(*cmd):
            reply = writer.request(*cmd)
            rows.append(reply)
            return reply
        for partial in (False, True):
            watched_key = key + '/watch/' + str(partial)
            q('HSET', watched_key, 'short', 'soon')
            if partial: q('HSET', watched_key, 'long', 'permanent')
            with live_field_setup(watched_key) as ttl_ms:
                q('HPEXPIRE', watched_key, ttl_ms, 'FIELDS', 1, 'short')
                rows.append(watcher.request('WATCH', watched_key))
            q('HGET', watched_key, 'short')
            rows += [watcher.request('MULTI'), watcher.request('PING'), watcher.request('EXEC')]
        q('HSET', key, 'expired', 1, 'permanent', 2)
        with live_field_setup(key) as ttl_ms:
            q('HPEXPIRE', key, ttl_ms, 'FIELDS', 1, 'expired')
            rows.append(watcher.request('WATCH', key))
        q('HMGET', key, 'expired', 'permanent')
        q('HLEN', key)
        q('HEXISTS', key, 'expired')
        q('HSTRLEN', key, 'expired')
        q('HGETDEL', key, 'FIELDS', 1, 'expired')
        q('HSETNX', key, 'expired', 3)
        q('HGET', key, 'expired')
        rows += [watcher.request('MULTI'), watcher.request('PING'), watcher.request('EXEC')]
        with live_field_setup(key) as ttl_ms:
            q('HPEXPIRE', key, ttl_ms, 'FIELDS', 2, 'expired', 'permanent')
            q('PEXPIRE', key, 60000)
            rows.append(watcher.request('WATCH', key))
        q('HMGET', key, 'expired', 'permanent')
        for cmd in [('GET', key), ('TYPE', key), ('EXISTS', key), ('HGET', key, 'permanent'),
                    ('HPTTL', key, 'FIELDS', 1, 'permanent'), ('PTTL', key), ('PERSIST', key),
                    ('PEXPIRE', key, 60000), ('DEL', key), ('SETNX', key, 'fresh'), ('PTTL', key)]:
            q(*cmd)
        rows += [watcher.request('MULTI'), watcher.request('PING'), watcher.request('EXEC')]
        q('DEL', key)
        with live_field_setup(key) as ttl_ms:
            q('HSETEX', key, 'PX', ttl_ms, 'FIELDS', 1, 'a', 'old')
            q('PEXPIRE', key, 60000)
        q('HGET', key, 'a')
        q('HSET', key, 'a', 'new')
        q('PTTL', key)
        q('HPTTL', key, 'FIELDS', 1, 'a')
    return rows


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ('redis-server', 'modules', 'nazo-server'):
        parser.add_argument('--' + name, required=True, type=lambda p: Path(p).resolve())
    args = parser.parse_args()
    failures = []
    with reference(args) as rp, TemporaryDirectory() as directory:
        directory = Path(directory)
        with server(args.nazo_server, directory, 'sync', ['--enable-debug-command', 'yes']) as np:
            for version in (2, 3):
                matched = 0
                with closing(Connection(rp, version)) as a, closing(Connection(np, version)) as b:
                    for cmd in cases(version):
                        try:
                            expected, actual = a.request(*cmd), b.request(*cmd)
                        except Exception:
                            print(json.dumps({'fatal_request': cmd}), flush=True)
                            for log in directory.glob('*.log'):
                                print(log.read_text(), flush=True)
                            raise
                        if expected != actual:
                            failures.append([version, cmd, expected, actual])
                        else:
                            matched += 1
                expected, actual = timed(rp, version), timed(np, version)
                for i, (x, y) in enumerate(zip(expected, actual, strict=True)):
                    if x != y: failures.append([version, ['timed', i], x, y])
                    else: matched += 1
                print(json.dumps({'resp': version, 'matched': matched, 'differences': sum(f[0] == version for f in failures)}), flush=True)
            with closing(Connection(rp)) as reference_client:
                assert reference_client.request('DEBUG', 'SET-ACTIVE-EXPIRE', 0) == ['+', 'OK']
            with closing(Connection(np)) as candidate_client:
                assert candidate_client.request('DEBUG', 'SET-ACTIVE-EXPIRE', 0) == ['+', 'OK']
            for version in (2, 3):
                expected, actual = passive(rp, version), passive(np, version)
                matched = 0
                for x, y in zip(expected, actual, strict=True):
                    if x != y: failures.append([version, ['passive', x[0], x[1]], x[2], y[2]])
                    else: matched += 1
                print(json.dumps({'resp': version, 'active_expire': False, 'matched': matched, 'checks_per_case': 5}), flush=True)
            for version in (2, 3):
                expected, reference_controls = active(rp, version, peer='reference')
                actual, candidate_controls = active(np, version, peer='candidate')
                if expected != actual: failures.append([version, ['active expiry and WATCH'], expected, actual])
                print(json.dumps({'resp': version, 'active_expire': True, 'matched': len(expected) if expected == actual else 0}), flush=True)
                for peer, controls in [('reference', reference_controls), ('candidate', candidate_controls)]:
                    print(json.dumps({'resp': version, 'active_watch_controls': peer,
                                      'observations': controls}), flush=True)
                    for control in controls:
                        if control['actual'] != control['expected']:
                            failures.append([version, ['active WATCH control', peer, control['key'], control['phase']],
                                             control['expected'], control['actual']])
        with server(args.nazo_server, directory, 'sync') as np:
            checked = 0
            for version in (2, 3):
                key = f'hfe{version}/h'
                with closing(Connection(rp, version)) as a, closing(Connection(np, version)) as b:
                    for cmd in [('HMGET', key, 'persisted', 'clock', 'durable'),
                                ('HPEXPIRETIME', key, 'FIELDS', 3, 'persisted', 'clock', 'durable'),
                                ('TYPE', key), ('HLEN', key)]:
                        expected, actual = a.request(*cmd), b.request(*cmd)
                        checked += 1
                        if expected != actual: failures.append(['reopen', cmd, expected, actual])
    print(json.dumps({'sync_reopen_checks': checked, 'differences': len(failures)}))
    for row in failures: print(json.dumps(row))
    raise SystemExit(bool(failures))


if __name__ == '__main__':
    main()
