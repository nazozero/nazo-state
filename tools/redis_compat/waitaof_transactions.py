"""EXEC WAITAOF checks the invoking client's previously completed write prefix."""
import argparse
from contextlib import closing
import json
from pathlib import Path
from tempfile import TemporaryDirectory

from persistence import redis_server
from streams import server
from wire import Connection


def exercise(port, protocol):
    rows = []
    with closing(Connection(port, protocol)) as owner, closing(Connection(port, protocol)) as other:
        def ask(connection, actor, *command):
            reply = connection.request(*command)
            rows.append(dict(actor=actor, command=command, reply=reply))
            return reply

        def transaction(connection, actor, commands):
            ask(connection, actor, 'MULTI')
            for command in commands:
                ask(connection, actor, *command)
            ask(connection, actor, 'EXEC')

        # A later unflushed write by another client must not replace this
        # client's already durable target with the latest global sequence.
        ask(owner, 'owner', 'SET', 'durable', 1)
        ask(owner, 'owner', 'WAITAOF', 1, 0, 1000)
        ask(owner, 'owner', 'CONFIG', 'SET', 'appendfsync', 'no')
        ask(other, 'other', 'SET', 'pending', 1)
        ask(other, 'other', 'WAITAOF', 1, 0, 1)
        transaction(owner, 'owner', [
            ('WAITAOF', 1, 0, 1), ('SET', 'owner-in-exec', 1), ('WAITAOF', 1, 0, 1),
        ])
        # Its old prefix remains unflushed. Current EXEC children do not advance
        # the target used by an earlier/later WAITAOF within that same EXEC.
        transaction(other, 'other', [
            ('WAITAOF', 1, 0, 1), ('SET', 'other-in-exec', 1), ('WAITAOF', 1, 0, 1),
        ])
        ask(owner, 'owner', 'WAITAOF', 1, 0, 1)
        ask(other, 'other', 'WAITAOF', 1, 0, 1)
        with closing(Connection(port, protocol)) as fresh:
            transaction(fresh, 'fresh', [
                ('WAITAOF', 1, 0, 1), ('SET', 'fresh-in-exec', 1), ('WAITAOF', 1, 0, 1),
            ])
            ask(fresh, 'fresh', 'WAITAOF', 1, 0, 1)
        for key in ['durable', 'pending', 'owner-in-exec', 'other-in-exec', 'fresh-in-exec']:
            ask(owner, 'owner', 'GET', key)
    return rows


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--redis-server', required=True)
    parser.add_argument('--modules', type=Path, required=True)
    parser.add_argument('--candidate')
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    checks = differences = 0
    with args.output.open('w') as output:
        for protocol in (2, 3):
            with TemporaryDirectory() as directory, redis_server(args, Path(directory), True) as port:
                expected = exercise(port, protocol)
            for mode in ((None, 'write-group', 'sync-group') if args.candidate else (None,)):
                if args.candidate:
                    with TemporaryDirectory() as directory, server(
                        args.candidate, Path(directory), mode,
                        extra_args=('--appendonly', 'yes', '--appendfsync', 'always'),
                    ) as port:
                        actual = exercise(port, protocol)
                else:
                    actual = expected
                assert len(expected) == len(actual)
                for index, (reference, candidate) in enumerate(zip(expected, actual)):
                    equal = reference == candidate
                    row = dict(protocol=protocol, mode=mode or 'memory', index=index,
                               reference=reference, candidate=candidate, equal=equal)
                    checks += 1
                    differences += not equal
                    output.write(json.dumps(row, separators=(',', ':')) + '\n')
                    if not equal:
                        print(json.dumps(row), flush=True)
    print(json.dumps(dict(checks=checks, differences=differences)))
    raise SystemExit(bool(differences))


if __name__ == '__main__':
    main()
