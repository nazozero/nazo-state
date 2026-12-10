"""CONFIG order in EXEC without appendonly changes, plus final fsync policy ACKs.

CONFIG GET order is unspecified; preserve RESP types and sort only its pairs.
For GET *, compare the explicitly exercised settings, retaining both raw replies.
Transactions containing CONFIG SET appendonly remain a separate snapshot case.
"""
import argparse
from contextlib import closing
import json
from pathlib import Path
from tempfile import TemporaryDirectory

from persistence import redis_server
from streams import server
from wire import Connection

SETTINGS = ('appendonly', 'appendfsync', 'shutdown-timeout', 'dbfilename',
            'maxmemory-policy', 'lfu-log-factor', 'lfu-decay-time',
            'bitmap-default-roaring', 'array-slice-size')


def normalize(command, reply, queued=()):
    if (command[0] == 'EXEC' and reply[0] == '*' and reply[1] is not None
            and len(queued) == len(reply[1])):
        return ['*', [normalize(child, value) for child, value in zip(queued, reply[1])]]
    if command[:2] != ('CONFIG', 'GET') or reply[0] not in ('*', '%'):
        return reply
    pairs = list(zip(reply[1][::2], reply[1][1::2])) if reply[0] == '*' else reply[1]
    if '*' in command[2:]:
        names = {name.encode().hex() for name in SETTINGS}
        pairs = [(key, value) for key, value in pairs if key[0] == '$' and key[1] in names]
    pairs = sorted(pairs, key=repr)
    return [reply[0], [part for pair in pairs for part in pair] if reply[0] == '*' else pairs]


def exercise(port, protocol, aof):
    rows, queued = [], []
    with closing(Connection(port, protocol)) as connection:
        def ask(*command, actor=None):
            reply = (actor or connection).request(*command)
            normalized = normalize(command, reply, queued)
            rows.append(dict(command=command, reply=reply, normalized=normalized))
            if command[0] == 'MULTI':
                queued.clear()
            elif command[0] in ('EXEC', 'DISCARD'):
                queued.clear()
            elif reply == ['+', 'QUEUED']:
                queued.append(command)
            return reply

        def transaction(commands):
            ask('MULTI')
            for command in commands:
                ask(*command)
            ask('EXEC')

        ask('CONFIG', 'SET', 'appendfsync', 'no', 'maxmemory-policy', 'allkeys-lru',
            'bitmap-default-roaring', 'no', 'array-slice-size', 256,
            'lfu-log-factor', 0, 'lfu-decay-time', 0)
        transaction([
            ('CONFIG', 'GET', '*'),
            ('CONFIG', 'SET', 'appendfsync', 'no', 'bitmap-default-roaring', 'yes',
             'array-slice-size', 512, 'maxmemory-policy', 'allkeys-lfu'),
            ('CONFIG', 'GET', 'appendf*', 'bitmap-default-roaring', 'array-slice-size', 'maxmemory-policy'),
            ('SETBIT', 'mixed:bitmap', 256, 1), ('TYPE', 'mixed:bitmap'),
            ('ARSET', 'mixed:array', 700, 'value'), ('ARINFO', 'mixed:array'),
            ('SET', 'mixed:frequency', 1), ('OBJECT', 'FREQ', 'mixed:frequency'),
            ('CONFIG', 'SET', 'bitmap-default-roaring', 'no', 'array-slice-size', 1024),
            ('CONFIG', 'GET', '*'),
            ('SETBIT', 'after:bitmap', 256, 1), ('TYPE', 'after:bitmap'),
            ('ARSET', 'after:array', 1200, 'value'), ('ARINFO', 'after:array'),
        ])
        # EVAL forces the all-shard path; its native operations see the same
        # configuration as ordinary children following a mixed CONFIG batch.
        transaction([
            ('CONFIG', 'SET', 'shutdown-timeout', 9, 'bitmap-default-roaring', 'yes', 'array-slice-size', 2048),
            ('EVAL', "redis.call('SETBIT',KEYS[1],256,1); redis.call('ARSET',KEYS[2],2300,'v'); "
             "return {redis.call('TYPE',KEYS[1]),redis.call('ARINFO',KEYS[2])}",
             2, 'script:bitmap', 'script:array'),
            ('CONFIG', 'GET', '*'),
        ])
        transaction([
            ('CONFIG', 'GET', '*'),
            ('CONFIG', 'SET', 'appendfsync', 'always', 'bitmap-default-roaring', 'no',
             'maxmemory-policy', 'not-a-policy'),
            ('CONFIG', 'GET', '*'),
            ('SETBIT', 'invalid:bitmap', 256, 1), ('TYPE', 'invalid:bitmap'),
        ])
        ask('WATCH', 'watched')
        with closing(Connection(port, protocol)) as other:
            ask('SET', 'watched', 1, actor=other)
        transaction([
            ('CONFIG', 'SET', 'appendfsync', 'always', 'bitmap-default-roaring', 'no', 'array-slice-size', 4096),
            ('SET', 'aborted', 1),
        ])
        ask('CONFIG', 'GET', '*')
        ask('GET', 'aborted')
        ask('MULTI')
        ask('CONFIG', 'SET', 'appendfsync', 'always', 'bitmap-default-roaring', 'no')
        ask('DISCARD')
        ask('CONFIG', 'GET', '*')

        if aof:
            # No new data is needed to make a policy-only promotion of an
            # already-written AOF tail durable before its reply.
            for scoped in (False, True):
                ask('CONFIG', 'SET', 'appendfsync', 'no')
                ask('SET', 'old-tail', 'scope' if scoped else 'direct')
                ask('WAITAOF', 1, 0, 1)
                commands = [('CONFIG', 'SET', 'appendfsync', 'always', 'shutdown-timeout', 8),
                            ('CONFIG', 'GET', 'appendfsync', 'shutdown-timeout')]
                if scoped:
                    transaction(commands)
                else:
                    for command in commands:
                        ask(*command)
                ask('WAITAOF', 1, 0, 1000)
            ask('CONFIG', 'SET', 'appendfsync', 'no')
            ask('SET', 'intermediate-policy', 1)
            transaction([('CONFIG', 'SET', 'appendfsync', 'always'),
                         ('CONFIG', 'SET', 'appendfsync', 'no')])
            ask('WAITAOF', 1, 0, 1)
            ask('SET', 'counter', 0)
            transaction([('INCR', 'counter'), ('CONFIG', 'SET', 'appendfsync', 'always'),
                         ('INCR', 'counter'), ('CONFIG', 'GET', 'appendfsync')])
            ask('WAITAOF', 1, 0, 1000)
            ask('GET', 'counter')
            ask('CONFIG', 'SET', 'appendfsync', 'everysec')
            ask('SET', 'everysec-tail', 1)
            transaction([('CONFIG', 'SET', 'appendfsync', 'always'), ('CONFIG', 'GET', 'appendfsync')])
            ask('WAITAOF', 1, 0, 1000)
        ask('SAVE')
    return rows


def recovered(port, protocol):
    with closing(Connection(port, protocol)) as connection:
        return [dict(command=command, reply=connection.request(*command)) for command in [
            ('GETBIT', 'mixed:bitmap', 256), ('ARGET', 'mixed:array', 700),
            ('GETBIT', 'script:bitmap', 256), ('ARGET', 'script:array', 2300),
            ('GET', 'aborted'), ('GET', 'counter'), ('GET', 'old-tail'), ('GET', 'everysec-tail'),
        ]]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--redis-server', required=True)
    parser.add_argument('--modules', required=True, type=Path)
    parser.add_argument('--candidate')
    parser.add_argument('--output', required=True, type=Path)
    args = parser.parse_args()
    checks = differences = 0
    with args.output.open('w') as output:
        for protocol in (2, 3):
            for aof in (False, True):
                with TemporaryDirectory() as directory:
                    path = Path(directory)
                    with redis_server(args, path, aof) as port:
                        expected = exercise(port, protocol, aof)
                    with redis_server(args, path, aof) as port:
                        expected_recovery = recovered(port, protocol)
                modes = (None, 'write-group', 'sync-group') if args.candidate else (None,)
                for mode in modes:
                    if args.candidate:
                        with TemporaryDirectory() as directory:
                            path = Path(directory)
                            extra = ('--appendonly', 'yes' if aof else 'no', '--appendfsync', 'always')
                            with server(args.candidate, path, mode, extra_args=extra) as port:
                                actual = exercise(port, protocol, aof)
                            with server(args.candidate, path, mode, extra_args=extra) as port:
                                actual_recovery = recovered(port, protocol)
                    else:
                        actual, actual_recovery = expected, expected_recovery
                    assert len(expected) == len(actual)
                    for phase, first, second in [('commands', expected, actual),
                                                  ('recovery', expected_recovery, actual_recovery)]:
                        for index, (reference, candidate) in enumerate(zip(first, second)):
                            equal = (reference['command'] == candidate['command']
                                     and reference.get('normalized', reference['reply'])
                                     == candidate.get('normalized', candidate['reply']))
                            row = dict(protocol=protocol, aof=aof, mode=mode or 'memory', phase=phase,
                                       index=index, reference=reference, candidate=candidate, equal=equal)
                            checks += 1
                            differences += not equal
                            output.write(json.dumps(row, separators=(',', ':')) + '\n')
                            if not equal and differences <= 20:
                                print(json.dumps(row), flush=True)
    print(json.dumps(dict(checks=checks, differences=differences)))
    raise SystemExit(bool(differences))


if __name__ == '__main__':
    main()
