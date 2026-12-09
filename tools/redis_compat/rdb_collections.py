"""Array/CMS cross-DUMP and actual bidirectional replication, including recovery."""
import argparse
from contextlib import ExitStack, closing
import json
from pathlib import Path
import tempfile

from matrix import reference
from replication_offsets import eventually, info
from streams import server
from wire import Connection


def jsonable(value):
    if isinstance(value, bytes):
        return {"hex": value.hex()}
    if isinstance(value, (list, tuple)):
        return [jsonable(item) for item in value]
    if isinstance(value, dict):
        return {key: jsonable(item) for key, item in value.items()}
    return value


def fixtures():
    key = 'rdb:array'
    yield key, [
        ('ARSET', key, 0, '7', '-9', '1.0', '1.5', '-0.0', 'hello', b'\x00\xff'),
        ('ARSET', key, 4294967296, 'far'), ('ARSEEK', key, 1337),
    ], [
        ('ARCOUNT', key), ('ARLEN', key), ('ARNEXT', key),
        ('ARMGET', key, 0, 1, 2, 3, 4, 5, 6, 1337, 4294967296),
    ], [('ARINSERT', key, 'inserted', 'next'), ('ARDEL', key, 1)]
    for size in (1, 2, 4, 8):
        key = f'rdb:cms:{size}'
        yield key, [
            ('CMS.INITBYDIM', key, 8, 3, 'CELL_SIZE', size),
            ('CMS.INCRBY', key, 'alpha', 5, 'beta', 7, 'alpha', 2),
        ], [('CMS.QUERY', key, 'alpha', 'beta', 'absent'), ('CMS.INFO', key)], [
            ('CMS.INCRBY', key, 'alpha', 3, 'beta', -2),
        ]


def flow(primary_port, replica_port, protocol, primary_redis=False, case_fixtures=fixtures):
    rows = []
    with ExitStack() as stack:
        primary = stack.enter_context(closing(Connection(primary_port, protocol)))
        replica = stack.enter_context(closing(Connection(replica_port, protocol)))
        watcher = stack.enter_context(closing(Connection(replica_port, protocol)))
        def observe(label, reply):
            rows.append([label, reply])
            return reply
        if primary_redis:
            assert primary.request('CONFIG', 'SET', 'repl-diskless-sync-delay', 0) == ['+', 'OK']
        for connection in (primary, replica, watcher):
            assert connection.request('SELECT', 3) == ['+', 'OK']
        for key, setup, queries, mutations in case_fixtures():
            for command in setup:
                observe(key + '/setup', primary.request(*command))
            dumped = primary.request('DUMP', key)
            assert dumped[0] == '$', (key, dumped)
            raw = bytes.fromhex(dumped[1])
            observe(key + '/cross restore', replica.request('RESTORE', key, 4000000000000, raw, 'ABSTTL'))
            observe(key + '/ttl', replica.request('PEXPIRETIME', key))
            for command in queries:
                observe(key + '/cross query ' + command[0], replica.request(*command))
            # Bad checksum and truncated payload must not mutate an existing
            # watched key, its contents, or its absolute deadline.
            watcher.request('WATCH', key)
            observe(key + '/failed restore', replica.request('RESTORE', key, 0, raw[:-1], 'REPLACE'))
            watcher.request('MULTI')
            watcher.request('PING')
            observe(key + '/failed restore keeps WATCH', watcher.request('EXEC'))
            observe(key + '/failed restore keeps ttl', replica.request('PEXPIRETIME', key))
            watcher.request('WATCH', key)
            observe(key + '/valid replacement', replica.request('RESTORE', key, 0, raw, 'REPLACE'))
            watcher.request('MULTI')
            watcher.request('PING')
            observe(key + '/replacement invalidates WATCH', watcher.request('EXEC'))
            # The receiver's native representation must produce a payload the
            # original sender can import again, including the array cursor.
            returned = replica.request('DUMP', key)
            assert returned[0] == '$', (key, returned)
            observe(key + '/reverse restore', primary.request('RESTORE', key, 0, bytes.fromhex(returned[1]), 'REPLACE'))
            for command in queries:
                observe(key + '/reverse query ' + command[0], primary.request(*command))
            primary.request('PEXPIREAT', key, 4000000000000)
        observe('follow accepted', replica.request('REPLICAOF', '127.0.0.1', primary_port))
        assert eventually(lambda: info(replica).get('master_link_status') == 'up', 8), info(replica)

        def sync():
            assert primary.request('SET', 'rdb:barrier', len(rows)) == ['+', 'OK']
            assert primary.request('WAIT', 1, 5000) == [':', '1']
            expected = primary.request('GET', 'rdb:barrier')
            assert eventually(lambda: replica.request('GET', 'rdb:barrier') == expected, 5)

        sync()
        for key, setup, queries, mutations in case_fixtures():
            for command in queries:
                observe(key + '/full query ' + command[0], replica.request(*command))
            observe(key + '/full ttl', replica.request('PEXPIRETIME', key))
        primary.request('MULTI')
        for key, setup, queries, mutations in case_fixtures():
            for command in mutations:
                primary.request(*command)
        observe('transaction mutation', primary.request('EXEC'))
        sync()
        for key, setup, queries, mutations in case_fixtures():
            for command in queries:
                observe(key + '/incremental query ' + command[0], replica.request(*command))
        observe('promote', replica.request('REPLICAOF', 'NO', 'ONE'))
        for key, setup, queries, mutations in case_fixtures():
            for command in mutations:
                observe(key + '/promoted mutation', replica.request(*command))
        # Queries such as TDIGEST.QUANTILE publish a representation update.
        # Capture the final live state after the observation pass, so the reopen
        # comparison does not use metadata sampled before its own later queries.
        for key, setup, queries, mutations in case_fixtures():
            for command in queries:
                replica.request(*command)
        recovery = [[list(command), replica.request(*command)]
                    for key, setup, queries, mutations in case_fixtures() for command in queries]
        return rows, recovery


def main(case_fixtures=fixtures, description=__doc__, profile="distribution"):
    parser = argparse.ArgumentParser(description=description)
    parser.add_argument('--redis-server', required=True)
    parser.add_argument('--modules', type=Path, required=profile == 'distribution')
    parser.add_argument('--nazo-server')
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    observations = differences = 0
    with args.output.open('w') as output:
        def record(protocol, mode, direction, expected, actual):
            nonlocal observations, differences
            assert len(expected) == len(actual), (len(expected), len(actual))
            for (label, left), (other, right) in zip(expected, actual, strict=True):
                assert label == other
                same = left == right
                observations += 1
                differences += not same
                output.write(json.dumps(jsonable(dict(resp=protocol, mode=mode, direction=direction,
                    case=label, expected=left, actual=right, equal=same))) + '\n')
            output.flush()
        for protocol in (2, 3):
            with reference(args, profile) as left, reference(args, profile) as right:
                expected, recovery = flow(left, right, protocol, True, case_fixtures)
            if not args.nazo_server:
                record(protocol, 'reference', 'redis', expected, expected)
                continue
            for mode in (None, 'sync'):
                for direction in ('from-redis', 'to-redis', 'native'):
                    with tempfile.TemporaryDirectory() as folder, ExitStack() as stack:
                        directory = Path(folder)
                        first, second = directory / 'first', directory / 'second'
                        first.mkdir(); second.mkdir()
                        if direction == 'from-redis':
                            left = stack.enter_context(reference(args, profile))
                            right = stack.enter_context(server(args.nazo_server, second, mode))
                        elif direction == 'to-redis':
                            left = stack.enter_context(server(args.nazo_server, first, mode))
                            right = stack.enter_context(reference(args, profile))
                        else:
                            left = stack.enter_context(server(args.nazo_server, first, mode))
                            right = stack.enter_context(server(args.nazo_server, second, mode))
                        actual, saved = flow(left, right, protocol, direction == 'from-redis', case_fixtures)
                        record(protocol, mode or 'memory', direction, expected, actual)
                        record(protocol, mode or 'memory', direction + '/post promotion', recovery, saved)
                        stack.close()
                        if mode and direction != 'to-redis':
                            with server(args.nazo_server, second, mode) as reopened, closing(Connection(reopened, protocol)) as client:
                                client.request('SELECT', 3)
                                observed = [[command, client.request(*command)] for command, reply in recovery]
                                record(protocol, mode, direction + '/durable reopen', recovery, observed)
    print(json.dumps(dict(observations=observations, differences=differences)), flush=True)
    assert differences == 0


if __name__ == '__main__':
    main()
