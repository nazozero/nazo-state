"""Sorted moves observe source then destination, including expiry and LFU state."""
import argparse
from contextlib import closing
import json
from pathlib import Path
from tempfile import TemporaryDirectory

from hash_expiry import reference
from streams import server
from tracking_expiry import KEY, suite
from wire import Connection


SCOPES = ('direct', 'exec', 'lua', 'exec-lua')
GROUPS = ('missing', 'wrongtype', 'source', 'same-key', 'target', 'no-match', 'xx')


def moves(source, target):
    return [
        ('ZMOVE', source, target, 'MIN'),
        ('ZMOVE', source, target, 'BYSCORE', 0, 10),
        ('ZMOVEMEMBER', source, target, 'MEMBERS', 1, 'one'),
        ('BZMOVE', source, target, 'MIN', '.001'),
    ]


def plan(group):
    source = KEY if group in ('source', 'same-key') else 'move:source'
    target = 'move:target' if group == 'source' else KEY
    commands = moves(source, target)
    setup = []
    if group == 'wrongtype':
        setup = [('SET', source, 'wrongtype')]
    elif group in ('target', 'no-match', 'xx'):
        setup = [('EVAL', "redis.call('ZADD',KEYS[1],1,'one',2,'two');return {ok='OK'}", 1, source)]
        if group == 'no-match':
            commands = [('ZMOVE', source, target, 'BYSCORE', 90, 99),
                        ('ZMOVEMEMBER', source, target, 'MEMBERS', 1, 'absent')]
        elif group == 'xx':
            commands = [('ZMOVEMEMBER', source, target, 'XX', 'MEMBERS', 1, 'one')]
    return setup, [(scope, command) for command in commands for scope in SCOPES]


def metadata_cases():
    states = [('live', 'live', False), ('missing', 'live', False),
              ('wrongtype', 'live', False), ('live', 'wrongtype', False),
              ('live', 'missing', False), ('live', 'live', True),
              ('wrongtype', 'wrongtype', True)]
    commands = [('ZMOVE', 'source', 'target', 'MIN'),
                ('ZMOVE', 'source', 'target', 'BYSCORE', 50, 60),
                ('ZMOVEMEMBER', 'source', 'target', 'MEMBERS', 1, 'none'),
                ('BZMOVE', 'source', 'target', 'MIN', '.001')]
    for scope in SCOPES:
        for source, target, same in states:
            for command in commands:
                command = tuple('source' if same and word == 'target' else word for word in command)
                yield scope, source, target, same, command


def metadata(port, version, cases):
    rows = []
    with closing(Connection(port, version)) as client:
        assert client.request('CONFIG', 'SET', 'maxmemory-policy', 'allkeys-lfu',
                              'lfu-log-factor', 0, 'lfu-decay-time', 0) == ['+', 'OK']
        for scope, source, target, same, command in cases:
            client.request('FLUSHALL')
            for key, kind in [('source', source), ('target', target)]:
                if kind == 'live':
                    client.request('ZADD', key, 1, 'one', 2, 'two', 3, 'three')
                elif kind == 'wrongtype':
                    client.request('SET', key, 'wrongtype')
            keys = ('source',) if same else ('source', 'target')
            for key in keys:
                for _ in range(7):
                    client.request('EXISTS', key)
            before = [client.request('OBJECT', 'FREQ', key) for key in keys]
            if scope in ('exec', 'exec-lua'):
                client.request('MULTI')
            if scope in ('direct', 'exec'):
                reply = client.request(*command)
            else:
                reply = client.request('EVAL', 'return redis.pcall(unpack(ARGV))', 0, *command)
            if scope in ('exec', 'exec-lua'):
                reply = client.request('EXEC')
            after = [client.request('OBJECT', 'FREQ', key) for key in keys]
            delta = [int(b[1]) - int(a[1]) if a[0] == b[0] == ':' else [a, b]
                     for a, b in zip(before, after)]
            rows.append(dict(scope=scope, source=source, target=target, same=same,
                             command=list(command), before=before, reply=reply, after=after, delta=delta))
    return rows


def label(record):
    return (record['scope'], record['source'], record['target'], record['same'],
            tuple(record['command']))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--redis-server', required=True)
    parser.add_argument('--nazo-server')
    parser.add_argument('--reference-json', type=Path, action='append', default=[])
    parser.add_argument('--protocols', default='2,3')
    parser.add_argument('--modes', default='memory,write-group,sync-group')
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    versions = [int(v) for v in args.protocols.split(',')]
    cached = {}
    for path in args.reference_json:
        for line in path.read_text().splitlines():
            row = json.loads(line)
            if row['implementation'] != 'redis':
                continue
            group = row.get('group', row.get('source'))
            cached[row['protocol'], group] = row['observations']
    expected = {}
    missing = []
    for version in versions:
        old = {label(row): row for row in cached.get((version, 'metadata'), [])}
        wanted = list(metadata_cases())
        expected[version, 'metadata'] = old
        pending = [case for case in wanted if case not in old]
        if pending:
            missing.append((version, 'metadata', pending))
        for group in GROUPS:
            old = {}
            for row in cached.get((version, group), []):
                key = row[0][0], tuple(row[0][1])
                old.setdefault(key, []).append(row)
            expected[version, group] = old
            pending = [case for case in plan(group)[1] if case not in old]
            if pending:
                missing.append((version, group, pending))
    if missing:
        with reference(args) as port:
            for version, group, pending in missing:
                if group == 'metadata':
                    expected[version, group].update((label(row), row)
                                                    for row in metadata(port, version, pending))
                else:
                    setup, _ = plan(group)
                    rows = suite(port, version, setup=setup, test_cases=pending)
                    for row in rows:
                        key = row[0][0], tuple(row[0][1])
                        expected[version, group].setdefault(key, []).append(row)
    for version in versions:
        expected[version, 'metadata'] = [expected[version, 'metadata'][case] for case in metadata_cases()]
        for group in GROUPS:
            expected[version, group] = [row for case in plan(group)[1]
                                       for row in expected[version, group][case]]
            assert all(bool(row[2]) == (group not in ('missing', 'wrongtype'))
                       for row in expected[version, group] if row[1] == 'expiry publication')
    checks = differences = 0
    with args.output.open('w') as output:
        for (version, group), rows in expected.items():
            print(json.dumps(dict(implementation='redis', protocol=version, group=group,
                                  observations=rows)), file=output, flush=True)
        if args.nazo_server:
            for mode in args.modes.split(','):
                with TemporaryDirectory() as directory, server(
                        args.nazo_server, Path(directory), None if mode == 'memory' else mode,
                        ['--enable-debug-command', 'yes']) as port:
                    for version in versions:
                        for group in ('metadata', *GROUPS):
                            if group == 'metadata':
                                rows = metadata(port, version, metadata_cases())
                            else:
                                setup, cases = plan(group)
                                rows = suite(port, version, setup=setup, test_cases=cases)
                            diff = [dict(reference=want, candidate=got)
                                    for want, got in zip(expected[version, group], rows, strict=True)
                                    if want != got]
                            checks += len(rows)
                            differences += len(diff)
                            print(json.dumps(dict(implementation=mode, protocol=version, group=group,
                                                  observations=rows, differences=diff)), file=output, flush=True)
        print(json.dumps(dict(checks=checks, differences=differences)), flush=True)
    raise SystemExit(bool(differences))


if __name__ == '__main__':
    main()
