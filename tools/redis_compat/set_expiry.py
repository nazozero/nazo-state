"""Redis set member expiration, set algebra, passive cleanup and durable recovery."""
import argparse
from contextlib import closing
import json
from pathlib import Path
from tempfile import TemporaryDirectory
import time

from hash_expiry import FUTURE
from servers import reference, server
from wire import Connection


def normalize(cmd, value):
    if cmd in ('SMEMBERS', 'SRANDMEMBER', 'SPOP', 'SUNION', 'SINTER', 'SDIFF') and value[0] == '*':
        value[1].sort(key=repr)
    return value


def cases(version):
    key = f'sme{version}/set'
    for command in ('SEXPIRE', 'SPEXPIRE', 'SEXPIREAT', 'SPEXPIREAT', 'STTL', 'SPTTL',
                    'SEXPIRETIME', 'SPEXPIRETIME', 'SPERSIST', 'SADDEX'):
        yield (command,)
        yield (command, key)
    yield ('SADD', key, 'a', 'b', 'c')
    yield ('SPEXPIREAT', key, FUTURE, 'MEMBERS', 4, 'a', 'b', 'missing', 'a')
    yield ('SPEXPIRETIME', key, 'MEMBERS', 4, 'a', 'b', 'c', 'missing')
    yield ('SEXPIRETIME', key, 'MEMBERS', 3, 'a', 'b', 'c')
    for condition in ('NX', 'XX', 'GT', 'LT'):
        for delta in (0, 1, -1):
            yield ('SPEXPIREAT', key, FUTURE + delta, 'MEMBERS', 3, 'a', 'b', 'c', condition)
            yield ('SPEXPIRETIME', key, 'MEMBERS', 3, 'a', 'b', 'c')
    yield ('SPERSIST', key, 'MEMBERS', 4, 'a', 'a', 'b', 'missing')
    yield ('SPEXPIREAT', key, FUTURE, 'NX', 'NX', 'MEMBERS', 1, 'a')
    yield ('SPEXPIREAT', key, FUTURE, 'NX', 'XX', 'MEMBERS', 1, 'a')
    for command in ('SEXPIRE', 'SPEXPIRE', 'SEXPIREAT', 'SPEXPIREAT'):
        for timestamp in ('-1', 'bad', '+1', '01', '9223372036854775808', (1 << 46) - 1, 1 << 46):
            yield (command, key, timestamp, 'MEMBERS', 1, 'missing')
        for extra in [('MEMBERS', 0, 'a'), ('MEMBERS', 1, 'a', 'unknown'),
                      ('MEMBERS', 2, 'a'), ('MEMBERS', 1, 'a', 'MEMBERS', 1, 'b'),
                      ('FIELDS', 1, 'a'), ('NX', 'XX', 'LT')]:
            yield (command, key, FUTURE, *extra)
    for command in ('STTL', 'SPTTL', 'SEXPIRETIME', 'SPEXPIRETIME', 'SPERSIST'):
        for extra in [('FIELDS', 1, 'a'), ('MEMBERS', 0, 'a'), ('MEMBERS', 'bad', 'a'),
                      ('MEMBERS', 2, 'a'), ('MEMBERS', 1, 'a', 'extra')]:
            yield (command, key, *extra)
    yield ('SADD', key, 'a')
    yield ('SPEXPIRETIME', key, 'MEMBERS', 1, 'a')
    yield ('SADDEX', key, 'MEMBERS', 2, 'a', 'new')
    yield ('SADDEX', key, 'MEMBERS', 2, 'a', 'new')
    for flags in [(), ('KEEPTTL',), ('MNX',), ('MXX',), ('PXAT', FUTURE),
                  ('MNX', 'PXAT', FUTURE), ('MXX', 'PXAT', FUTURE + 1)]:
        yield ('SADDEX', key, *flags, 'MEMBERS', 3, 'a', 'new', 'other')
        yield ('SPEXPIRETIME', key, 'MEMBERS', 3, 'a', 'new', 'other')
    for extra in [('MNX', 'MXX', 'MEMBERS', 1, 'a'), ('MXX', 'MXX', 'MEMBERS', 1, 'a'),
                  ('EX', 1, 'PX', 2, 'MEMBERS', 1, 'a'), ('PERSIST', 'MEMBERS', 1, 'a'),
                  ('MEMBERS', 0, 'a'), ('MEMBERS', 1, 'a', 'MEMBERS', 1, 'b'),
                  ('MEMBERS', 1, 'a', 'PX'), ('MEMBERS', 1, 'a', 'MNX', 'MEMBERS'),
                  ('PX', -1, 'MEMBERS', 1, 'a'), ('PXAT', 1 << 46, 'MEMBERS', 1, 'a')]:
        yield ('SADDEX', key, *extra)
    yield ('SADDEX', key, 'PXAT', 0, 'MEMBERS', 4, 'a', 'new', 'missing', 'a')
    yield ('SMEMBERS', key)
    yield ('SADDEX', key, 'MNX', 'MEMBERS', 2, 'a', 'a')
    yield ('SADDEX', key, 'MXX', 'PXAT', FUTURE, 'MEMBERS', 2, 'a', 'a')
    yield ('SPEXPIRETIME', key, 'MEMBERS', 1, 'a')
    yield ('SET', key + '/wrong', 'string')
    yield ('SPEXPIRE', key + '/wrong', 'bad', 'MEMBERS', 1, 'a')
    yield ('SPTTL', key + '/wrong', 'bad', 1, 'a')
    yield ('SADDEX', key + '/wrong', 'bad', 'MEMBERS', 1, 'a')
    yield ('SADDEX', key + '/wrong', 'MEMBERS', 1, 'a')
    yield ('MULTI',)
    yield ('SADDEX', key, 'PX', 10000, 'MEMBERS', 1, 'clock')
    yield ('SPTTL', key, 'MEMBERS', 1, 'clock')
    yield ('STTL', key, 'MEMBERS', 1, 'clock')
    yield ('SPERSIST', key, 'MEMBERS', 1, 'clock')
    yield ('EXEC',)
    yield ('MULTI',)
    yield ('SADDEX', key, 'PXAT', FUTURE, 'MEMBERS', 1, 'exec')
    yield ('SPEXPIRETIME', key, 'MEMBERS', 1, 'exec')
    yield ('EXEC',)
    left, right = key + '/left', key + '/right'
    yield ('SADD', left, 'a', 'b', 'c')
    yield ('SADD', right, 'b', 'c', 'd')
    yield ('SPEXPIREAT', left, FUTURE, 'MEMBERS', 2, 'a', 'b')
    yield ('SPEXPIREAT', right, FUTURE + 1000, 'MEMBERS', 2, 'b', 'c')
    for command in ('SUNION', 'SINTER', 'SDIFF'):
        yield (command, left, right)
        yield (command + 'STORE', key + '/stored', left, right)
        yield ('SPEXPIRETIME', key + '/stored', 'MEMBERS', 4, 'a', 'b', 'c', 'd')
    yield ('SPEXPIREAT', key + '/stored', FUTURE + 2000, 'MEMBERS', 1, 'a')
    yield ('SMOVE', left, key + '/stored', 'a')
    yield ('SPEXPIRETIME', key + '/stored', 'MEMBERS', 1, 'a')
    yield ('SMOVE', key + '/stored', key + '/stored', 'a')
    yield ('SMOVE', left, key + '/wrong', 'absent')
    yield ('SMOVE', key + '/absent', key + '/wrong', 'absent')
    for command in ('ZUNION', 'ZINTER', 'ZDIFF', 'ZINTERCARD'):
        yield (command, 1, left)
    yield ('SPERSIST', left, 'MEMBERS', 1, 'b')
    yield ('ZUNION', 1, left, 'WITHSCORES')
    yield ('SADDEX', key, 'PXAT', FUTURE, 'MEMBERS', 1, 'durable')


def passive(port, version):
    rows = []
    operations = [
        ('GET',), ('TYPE',), ('EXISTS',), ('SCARD',), ('SMEMBERS',), ('SISMEMBER', 'a'),
        ('SISMEMBER', 'missing'), ('SMISMEMBER', 'a', 'b'), ('SADD', 'a'), ('SADD', 'd'),
        ('SREM', 'a'), ('SREM', 'missing'), ('SADDEX', 'MEMBERS', 1, 'a'),
        ('SADDEX', 'KEEPTTL', 'MEMBERS', 1, 'a'), ('SADDEX', 'MXX', 'MEMBERS', 2, 'a', 'b'),
        ('SADDEX', 'MNX', 'MEMBERS', 2, 'a', 'b'),
        ('SPEXPIREAT', FUTURE, 'MEMBERS', 1, 'a'),
        ('SPERSIST', 'MEMBERS', 1, 'a'), ('STTL', 'MEMBERS', 1, 'a'),
        ('SPTTL', 'MEMBERS', 1, 'a'), ('SPEXPIRETIME', 'MEMBERS', 1, 'a'),
        ('SRANDMEMBER', 0), ('SRANDMEMBER', 100), ('SPOP', 0), ('SPOP', 100),
        ('SSCAN', 0, 'COUNT', 1000), ('SINTER',), ('SUNION',), ('SDIFF',),
        ('SINTERSTORE',), ('SUNIONSTORE',), ('SDIFFSTORE',), ('SMOVE', 'a'),
    ]
    with closing(Connection(port, version)) as watcher, closing(Connection(port, version)) as c:
        c.request('DEBUG', 'SET-ACTIVE-EXPIRE', 0)
        for layout in ('single', 'partial', 'all'):
            for index, operation in enumerate(operations):
                key = f'sme{version}/passive/{layout}/{index}'
                other, dest = key + '/other', key + '/dest'
                c.request('SADD', other, 'a', 'b', 'x')
                c.request('SADD', key, 'a')
                if layout == 'partial': c.request('SADD', key, 'b')
                if layout == 'all': c.request('SADD', key, 'c')
                c.request('PEXPIREAT', key, FUTURE)
                names = ['a', 'c'] if layout == 'all' else ['a']
                c.request('SPEXPIRE', key, 10, 'MEMBERS', len(names), *names)
                watcher.request('WATCH', key)
                time.sleep(.02)
                name = operation[0]
                if name in ('SINTER', 'SUNION', 'SDIFF'): cmd = (name, key, other)
                elif name.endswith('STORE'): cmd = (name, dest, key, other)
                elif name == 'SMOVE': cmd = (name, key, dest, operation[1])
                else: cmd = (name, key, *operation[1:])
                value = normalize(name, c.request(*cmd))
                watcher.request('MULTI')
                watcher.request('PING')
                result = [value, c.request('TYPE', key), c.request('SCARD', key),
                          c.request('PEXPIRETIME', key), watcher.request('EXEC')]
                rows.append([layout, operation, result])
    return rows


def active(port, version):
    rows = []
    with closing(Connection(port, version)) as watcher, closing(Connection(port, version)) as c:
        c.request('DEBUG', 'SET-ACTIVE-EXPIRE', 1)
        for complete in (False, True):
            key = f'sme{version}/active/{complete}'
            rows.append(c.request('SADD', key, 'short'))
            if not complete: rows.append(c.request('SADD', key, 'long'))
            # Sync may finish after a short TTL. Prove the member is still live
            # after WATCH, without disabling active expiry or mutating the key.
            rows.append(c.request('SPEXPIRE', key, 250, 'MEMBERS', 1, 'short'))
            rows.append(watcher.request('WATCH', key))
            ttl = c.request('SPTTL', key, 'MEMBERS', 1, 'short')
            if (rows[-1] != ['+', 'OK'] or ttl[0] != '*' or len(ttl[1]) != 1
                    or ttl[1][0][0] != ':' or int(ttl[1][0][1]) <= 0):
                raise AssertionError(('WATCH requires a live member', port, key, rows[-1], ttl))
            until = time.monotonic() + 3
            expected = [':', '0' if complete else '1']
            while time.monotonic() < until:
                value = c.request('SCARD', key)
                if value == expected: break
                time.sleep(.02)
            else: raise AssertionError(('active member expiry timed out', key, value))
            rows += [value, c.request('TYPE', key), watcher.request('MULTI'),
                     watcher.request('PING'), watcher.request('EXEC')]
            aborted = ['*', None] if version == 2 else ['_', '']
            if rows[-1] != aborted:
                raise AssertionError(('expiry did not invalidate WATCH', port, key, ttl, rows[-1]))
            if complete:
                # A new WATCH on the absent key must not inherit invalidation.
                after = [watcher.request('WATCH', key), watcher.request('MULTI'),
                         watcher.request('PING'), watcher.request('EXEC')]
                if after != [['+', 'OK'], ['+', 'OK'], ['+', 'QUEUED'], ['*', [['+', 'PONG']]]]:
                    raise AssertionError(('WATCH after expiry', port, key, after))
    return rows


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ('redis-server', 'nazo-server'):
        parser.add_argument('--' + name, required=True, type=lambda p: Path(p).resolve())
    args = parser.parse_args()
    failures = []
    with reference(args, 'bare', debug=True) as rp, TemporaryDirectory() as directory:
        directory = Path(directory)
        with server(args.nazo_server, directory, 'sync', ['--enable-debug-command', 'yes']) as np:
            for version in (2, 3):
                checks = 0
                with closing(Connection(rp, version)) as a, closing(Connection(np, version)) as b:
                    for cmd in cases(version):
                        expected, actual = normalize(cmd[0], a.request(*cmd)), normalize(cmd[0], b.request(*cmd))
                        checks += 1
                        if expected != actual: failures.append([version, cmd, expected, actual])
                print(json.dumps({'resp': version, 'checks': checks, 'differences': sum(f[0] == version for f in failures)}), flush=True)
            for version in (2, 3):
                expected, actual = passive(rp, version), passive(np, version)
                count = 0
                for left, right in zip(expected, actual, strict=True):
                    if left != right: failures.append([version, ['passive', left[0], left[1]], left[2], right[2]])
                    else: count += 1
                print(json.dumps({'resp': version, 'active_expire': False, 'matched': count, 'checks_per_case': 5}), flush=True)
            for version in (2, 3):
                expected, actual = active(rp, version), active(np, version)
                if expected != actual: failures.append([version, ['active'], expected, actual])
                print(json.dumps({'resp': version, 'active_expire': True, 'matched': len(expected) if expected == actual else 0}), flush=True)
        with server(args.nazo_server, directory, 'sync') as np:
            checked = 0
            for version in (2, 3):
                key = f'sme{version}/set'
                with closing(Connection(rp, version)) as a, closing(Connection(np, version)) as b:
                    for cmd in [('SMEMBERS', key), ('SPEXPIRETIME', key, 'MEMBERS', 4, 'a', 'exec', 'clock', 'durable'),
                                ('TYPE', key), ('SCARD', key), ('SPEXPIRETIME', key + '/stored', 'MEMBERS', 1, 'a')]:
                        expected, actual = normalize(cmd[0], a.request(*cmd)), normalize(cmd[0], b.request(*cmd))
                        checked += 1
                        if expected != actual: failures.append(['reopen', cmd, expected, actual])
    print(json.dumps({'sync_reopen_checks': checked, 'differences': len(failures)}))
    for row in failures: print(json.dumps(row))
    raise SystemExit(bool(failures))


if __name__ == '__main__':
    main()
