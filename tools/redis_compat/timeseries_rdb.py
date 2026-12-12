"""Time-series chunk evolution, retained aggregation state and cross-RDB lifecycle."""
import argparse
from contextlib import ExitStack, closing
import json
from pathlib import Path
import random
import tempfile

from matrix import reference
from replication_offsets import eventually, info as replication_info
from streams import server
from timeseries import info_fields
from wire import Connection

AGGREGATES = ('min', 'max', 'sum', 'avg', 'count', 'first', 'last', 'range',
              'std.p', 'std.s', 'var.p', 'var.s', 'twa', 'countnan', 'countall')


def observable_info(client, key):
    fields = info_fields(client.request('TS.INFO', key, 'DEBUG'))
    # Memory usage describes each implementation's allocation, while capacity,
    # chunk count, initialized samples and continued evolution are observable.
    memory = fields.pop('memoryUsage')
    assert memory[0] == ':' and int(memory[1]) > 0, memory
    return fields


def chunks_and_imports(reference_port, candidate_port, version, check):
    rng = random.Random(812009)
    with closing(Connection(reference_port, version)) as left, closing(Connection(candidate_port, version)) as right:
        for encoding in ('compressed', 'uncompressed'):
            for capacity in (48, 128, 512):
                for count in (0, 1, 20, 200):
                    for retention in (0, 50):
                        key = f'chunk:{encoding}:{capacity}:{count}:{retention}'
                        command = ('TS.CREATE', key, 'ENCODING', encoding, 'CHUNK_SIZE', capacity,
                                   'RETENTION', retention, 'DUPLICATE_POLICY', 'LAST', 'LABELS', 'kind', encoding)
                        check(key + '/create', left.request(*command), right.request(*command))
                        timestamp = 0
                        for _ in range(count):
                            timestamp += rng.choice((1, 5, 9, 17, 10000))
                            value = rng.choice((rng.gauss(0, 100), 0.0, -0.0, 'nan', 7.5))
                            command = ('TS.ADD', key, timestamp, value)
                            check(key + '/add', left.request(*command), right.request(*command))
                        for command in [('TS.RANGE', key, '-', '+'), ('TS.GET', key)]:
                            check(key + '/' + command[0], left.request(*command), right.request(*command))
                        check(key + '/info', observable_info(left, key), observable_info(right, key))
                        # Import a foreign representation in both directions.
                        for source, target, label in ((left, right, 'redis-native'), (right, left, 'native-redis')):
                            dumped = source.request('DUMP', key)
                            assert dumped[0] == '$', dumped
                            check(key + '/' + label, ['+', 'OK'], target.request('RESTORE', key, 0, bytes.fromhex(dumped[1]), 'REPLACE'))
                        for index in range(7):
                            timestamp += index + 1
                            command = ('TS.ADD', key, timestamp, index * 3.5)
                            check(key + '/after-import/add', left.request(*command), right.request(*command))
                        # Exercise existing chunks, split decisions, and retention
                        # after both serializers have participated in the history.
                        for offset in (1, 2, 3, 4, 6, 8):
                            command = ('TS.ADD', key, max(0, timestamp - offset), offset * 0.25)
                            check(key + '/backfill', left.request(*command), right.request(*command))
                        command = ('TS.DEL', key, max(0, timestamp - 4), max(0, timestamp - 2))
                        check(key + '/delete', left.request(*command), right.request(*command))
                        check(key + '/continued-range', left.request('TS.RANGE', key, '-', '+'), right.request('TS.RANGE', key, '-', '+'))
                        check(key + '/continued-info', observable_info(left, key), observable_info(right, key))
        for key in ('default', 'default-uncompressed'):
            command = ('TS.CREATE', key) if key == 'default' else ('TS.CREATE', key, 'ENCODING', 'uncompressed')
            check(key + '/create', left.request(*command), right.request(*command))
            check(key + '/info', observable_info(left, key), observable_info(right, key))
            command = ('TS.ALTER', key, 'ENCODING', 'uncompressed' if key == 'default' else 'compressed', 'CHUNK_SIZE', 128)
            check(key + '/alter', left.request(*command), right.request(*command))
            check(key + '/alter-info', observable_info(left, key), observable_info(right, key))


def compact_flow(primary_port, replica_port, version, primary_redis=True, database=0):
    rows = []
    with closing(Connection(primary_port, version)) as primary, closing(Connection(replica_port, version)) as replica:
        if primary_redis:
            assert primary.request('CONFIG', 'SET', 'repl-diskless-sync-delay', 0) == ['+', 'OK']
        primary.request('SELECT', database)
        replica.request('SELECT', database)
        keys = []
        for encoding in ('compressed', 'uncompressed'):
            for retention in (0, 6):
                key = f'compact:{encoding}:{retention}'
                keys.append(key)
                assert primary.request('TS.CREATE', key, 'ENCODING', encoding, 'RETENTION', retention,
                                       'CHUNK_SIZE', 48, 'DUPLICATE_POLICY', 'LAST') == ['+', 'OK']
                for agg in AGGREGATES:
                    assert primary.request('TS.CREATE', key + ':' + agg) == ['+', 'OK']
                    assert primary.request('TS.CREATERULE', key, key + ':' + agg, 'AGGREGATION', agg, 100) == ['+', 'OK']
                for timestamp in range(1, 81):
                    assert primary.request('TS.ADD', key, timestamp, 'nan' if timestamp % 9 == 0 else timestamp) == [':', str(timestamp)]

        def observe(client, stage):
            for key in keys:
                rows.append((stage + '/' + key + '/source', client.request('TS.RANGE', key, '-', '+')))
                for agg in AGGREGATES:
                    destination = key + ':' + agg
                    for command in [('TS.RANGE', destination, '-', '+', 'LATEST'), ('TS.GET', destination, 'LATEST')]:
                        rows.append((stage + '/' + destination + '/' + command[0], client.request(*command)))

        observe(primary, 'primary-open')
        assert replica.request('REPLICAOF', '127.0.0.1', primary_port) == ['+', 'OK']
        assert eventually(lambda: replication_info(replica).get('master_link_status') == 'up', 10), replication_info(replica)
        serial = 0
        def sync():
            nonlocal serial
            serial += 1
            assert primary.request('SET', 'timeseries:barrier', serial) == ['+', 'OK']
            assert eventually(lambda: replica.request('GET', 'timeseries:barrier') == ['$', str(serial).encode().hex()], 5)
        sync()
        observe(replica, 'replica-open')
        # Mutations span ordinary commands, EXEC, and Lua; the native compactors
        # must carry the open state even when source retention removed its rows.
        for stage, timestamp in (('ordinary', 99), ('exec', 101), ('lua', 201)):
            if stage == 'exec':
                assert primary.request('MULTI') == ['+', 'OK']
            for key in keys:
                if stage == 'lua':
                    reply = primary.request('EVAL', "return redis.call('TS.ADD',KEYS[1],ARGV[1],ARGV[2])", 1, key, timestamp, timestamp)
                else:
                    reply = primary.request('TS.ADD', key, timestamp, timestamp)
                if stage != 'exec':
                    rows.append((stage + '/' + key + '/write', reply))
            if stage == 'exec':
                rows.append((stage + '/writes', primary.request('EXEC')))
            sync()
            observe(primary, stage + '/primary')
            observe(replica, stage + '/replica')
        assert replica.request('REPLICAOF', 'NO', 'ONE') == ['+', 'OK']
        for key in keys:
            rows.append(('promote/' + key, replica.request('TS.ADD', key, 301, 301)))
        observe(replica, 'promoted')
        recovery = [(('TS.RANGE', key + ':' + agg, '-', '+', 'LATEST'), replica.request('TS.RANGE', key + ':' + agg, '-', '+', 'LATEST')) for key in keys for agg in AGGREGATES]
        return rows, recovery


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--redis-server', required=True)
    parser.add_argument('--modules', type=Path, required=True)
    parser.add_argument('--nazo-server', required=True)
    parser.add_argument('--output', type=Path, required=True)
    parser.add_argument('--database', type=int, default=0)
    parser.add_argument('--scope', choices=('all', 'chunks', 'replication'), default='all')
    args = parser.parse_args()
    observations = differences = 0
    with args.output.open('w') as output:
        def check(case, expected, actual):
            nonlocal observations, differences
            equal = expected == actual
            observations += 1
            differences += not equal
            output.write(json.dumps(dict(case=case, expected=expected, actual=actual, equal=equal)) + '\n')
            if not equal:
                output.flush()
        for version in (2, 3):
            if args.scope in ('all', 'chunks'):
                with reference(args, 'distribution') as rp, tempfile.TemporaryDirectory() as folder, server(args.nazo_server, Path(folder), None) as np:
                    chunks_and_imports(rp, np, version, lambda name, expected, actual: check(f'RESP{version}/' + name, expected, actual))
            if args.scope in ('all', 'replication'):
                with reference(args, 'distribution') as left, reference(args, 'distribution') as right:
                    expected, recovery = compact_flow(left, right, version, database=args.database)
                for mode in (None, 'sync'):
                    for direction in ('from-redis', 'to-redis', 'native'):
                        with tempfile.TemporaryDirectory() as folder, ExitStack() as stack:
                            first, second = Path(folder) / 'first', Path(folder) / 'second'
                            first.mkdir(); second.mkdir()
                            left = stack.enter_context(reference(args, 'distribution')) if direction == 'from-redis' else stack.enter_context(server(args.nazo_server, first, mode))
                            right = stack.enter_context(reference(args, 'distribution')) if direction == 'to-redis' else stack.enter_context(server(args.nazo_server, second, mode))
                            actual, saved = compact_flow(left, right, version, direction == 'from-redis', args.database)
                            for (label, ref), (other, val) in zip(expected, actual, strict=True):
                                assert label == other
                                check(f'RESP{version}/{mode}/{direction}/' + label, ref, val)
                            stack.close()
                            if mode and direction != 'to-redis':
                                with server(args.nazo_server, second, mode) as reopened, closing(Connection(reopened, version)) as connection:
                                    connection.request('SELECT', args.database)
                                    for command, ref in recovery:
                                        check(f'RESP{version}/{direction}/reopen/' + command[1], ref, connection.request(*command))
    print(json.dumps(dict(observations=observations, differences=differences)), flush=True)
    raise SystemExit(bool(differences))


if __name__ == '__main__':
    main()
