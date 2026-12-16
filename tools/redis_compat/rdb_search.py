"""Search AUX definitions, real full synchronization, promotion and WAL recovery.

RDB rebuilds index facts from DB 0. This deliberately compares the receiver to
a Redis receiver, rather than requiring it to retain its sender's ghost IDs.
Raw replies remain in the output; only documented unordered name collections
are compared without their iteration order.
"""
import argparse
from contextlib import ExitStack, closing
import json
from pathlib import Path
import struct
import tempfile

from matrix import reference, settle_reference_index
from replication_offsets import eventually, info
from streams import server
from wire import Connection, recording


def setup():
    yield ('HSET', 'doc:a', 'title', 'red alpha', 'n', 1, 'tag', 'first')
    yield ('SELECT', 1)
    yield ('HSET', 'doc:before', 'title', 'before', 'n', 2, 'tag', 'before')
    yield ('SELECT', 0)
    yield ('FT.CREATE', 'i', 'PREFIX', 1, 'doc:', 'STOPWORDS', 2, 'some', 'words',
           'SCHEMA', 'title', 'AS', 't', 'TEXT', 'NOSTEM', 'WEIGHT', 2,
           'n', 'NUMERIC', 'SORTABLE', 'tag', 'TAG', 'CASESENSITIVE')
    yield ('FT.CREATE', 'j', 'ON', 'JSON', 'PREFIX', 1, 'json:', 'SCHEMA',
           '$.title', 'AS', 't', 'TEXT', '$.n', 'AS', 'n', 'NUMERIC', 'SORTABLE')
    yield ('JSON.SET', 'json:a', '$', '{"title":"alpha","n":3}')
    for algorithm in ('FLAT', 'HNSW', 'SVS-VAMANA'):
        yield ('FT.CREATE', algorithm, 'PREFIX', 1, 'vec:', 'SCHEMA',
               'v', 'VECTOR', algorithm, 6, 'TYPE', 'FLOAT32', 'DIM', 2,
               'DISTANCE_METRIC', 'L2')
    yield ('HSET', 'vec:a', 'v', struct.pack('<2f', 1, 0))
    yield ('HSET', 'vec:b', 'v', struct.pack('<2f', 0, 1))
    yield ('FT.ALIASADD', 'alias', 'i')
    yield ('FT.SYNUPDATE', 'i', 'colors', 'SKIPINITIALSCAN', 'red', 'blue')
    yield ('FT.DICTADD', 'words', 'hello', 'world')
    yield ('SELECT', 1)
    yield ('HSET', 'doc:late', 'title', 'late', 'n', 4, 'tag', 'late')
    yield ('SELECT', 0)


def queries():
    yield ('FT._LIST',)
    yield ('FT.ALIASLIST', 'i')
    yield ('FT.DICTDUMP', 'words')
    for index, term in (('i', '*'), ('alias', 'blue'), ('i', 'before'), ('i', 'late'), ('j', '*')):
        yield ('FT.SEARCH', index, term, 'NOCONTENT', 'SORTBY', 'n')
    yield ('FT.SEARCH', 'i', '*', 'SORTBY', 'n', 'RETURN', 2, 't', 'n')
    yield ('FT.SEARCH', 'j', '*', 'SORTBY', 'n', 'RETURN', 2, 't', 'n')
    for algorithm in ('FLAT', 'HNSW', 'SVS-VAMANA'):
        yield ('FT.SEARCH', algorithm, '*=>[KNN 2 @v $p]', 'PARAMS', 2, 'p',
               struct.pack('<2f', 1, 0), 'SORTBY', '__v_score', 'RETURN', 1,
               '__v_score', 'DIALECT', 2)
    yield ('JSON.GET', 'json:a', '$')
    yield ('HGET', 'doc:a', 'title')


def canonical(command, reply):
    if command[0] in ('FT._LIST', 'FT.ALIASLIST', 'FT.DICTDUMP'):
        if reply[0] in ('*', '~') and isinstance(reply[1], list):
            return [reply[0], sorted(reply[1], key=repr)]
    return reply


def flow(first, second, protocol, first_redis):
    rows = []
    with closing(Connection(first, protocol)) as primary, closing(Connection(second, protocol)) as replica:
        def request(client, phase, command):
            reply = client.request(*command)
            rows.append((phase, command, reply))
            return reply
        if first_redis:
            assert primary.request('CONFIG', 'SET', 'repl-diskless-sync-delay', 0) == ['+', 'OK']
        for command in setup():
            reply = request(primary, 'setup', command)
            if first_redis:
                settle_reference_index(primary, command, reply)
        # A successful replacement must retire the old receiver's catalog too.
        assert replica.request('HSET', 'stale:doc', 'old', 'old') == [':', '1']
        assert replica.request('FT.CREATE', 'stale', 'PREFIX', 1, 'stale:', 'SCHEMA', 'old', 'TEXT') == ['+', 'OK']
        request(replica, 'follow', ('REPLICAOF', '127.0.0.1', first))
        if not eventually(lambda: info(replica).get('master_link_status') == 'up', 8):
            raise AssertionError(('full synchronization did not finish', info(replica)))
        # Both importers publish the schema before exposing the completed load;
        # Redis additionally has an asynchronous initial document scan.
        for index in ('i', 'j', 'FLAT', 'HNSW', 'SVS-VAMANA'):
            settle_reference_index(replica, ('FT.CREATE', index), ['+', 'OK'])
        def barrier():
            assert primary.request('SET', 'aux:barrier', len(rows)) == ['+', 'OK']
            request(primary, 'barrier', ('WAIT', 1, 5000))
            expected = primary.request('GET', 'aux:barrier')
            assert eventually(lambda: replica.request('GET', 'aux:barrier') == expected, 5)
        barrier()
        for command in queries():
            request(replica, 'full synchronization', command)
        # No catalog mutation is involved: each actual value edit must reach
        # the existing receiver and update its freshly reconstructed indexes.
        for command in [
            ('HSET', 'doc:a', 'title', 'changed red'),
            ('HSET', 'doc:new', 'title', 'added', 'n', 5),
            ('JSON.SET', 'json:a', '$.title', '"changed"'),
            ('HSET', 'vec:b', 'v', struct.pack('<2f', 2, 0)),
        ]:
            request(primary, 'incremental data', command)
        barrier()
        for command in queries():
            request(replica, 'after incremental data', command)
        request(replica, 'promotion', ('REPLICAOF', 'NO', 'ONE'))
        for command in [
            ('FT.ALTER', 'i', 'SCHEMA', 'ADD', 'extra', 'TEXT'),
            ('HSET', 'doc:new', 'extra', 'promoted'),
            ('FT.ALIASUPDATE', 'alias', 'i'),
            ('FT.SYNUPDATE', 'i', 'colors', 'red', 'blue', 'crimson'),
            ('FT.DICTADD', 'words', 'promoted'),
        ]:
            reply = request(replica, 'promoted mutation', command)
            settle_reference_index(replica, command, reply)
        recovery = []
        for command in [*queries(), ('FT.SEARCH', 'i', '@extra:promoted', 'NOCONTENT')]:
            recovery.append((command, request(replica, 'promoted state', command)))
    return rows, recovery


def encoded(command):
    return [(value if isinstance(value, bytes) else str(value).encode()).hex() for value in command]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--redis-server', required=True)
    parser.add_argument('--modules', type=Path, required=True)
    parser.add_argument('--nazo-server')
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    total = differences = 0
    with args.output.open('w') as output:
        def compare(scope, expected, actual):
            nonlocal total, differences
            for left, right in zip(expected, actual, strict=True):
                phase, command, reference_reply = left
                assert right[0] == phase
                if command[:2] == ('REPLICAOF', '127.0.0.1'):
                    assert right[1][:2] == command[:2]
                else:
                    assert right[1] == command
                candidate_reply = right[2]
                equal = canonical(command, reference_reply) == canonical(command, candidate_reply)
                total += 1
                differences += not equal
                output.write(json.dumps(dict(scope=scope, phase=phase, request_hex=encoded(command),
                    candidate_request_hex=encoded(right[1]),
                    reference=reference_reply, candidate=candidate_reply, equal=equal)) + '\n')
            output.flush()
        for protocol in (2, 3):
            with reference(args, 'distribution') as first, reference(args, 'distribution') as second:
                expected, recovery = flow(first, second, protocol, True)
            if not args.nazo_server:
                compare(dict(protocol=protocol, mode='reference', direction='redis'), expected, expected)
                continue
            for mode in (None, 'sync'):
                for direction in ('from-redis', 'to-redis', 'native'):
                    scope = dict(protocol=protocol, mode=mode or 'memory', direction=direction)
                    with tempfile.TemporaryDirectory() as directory, ExitStack() as stack:
                        path = Path(directory)
                        first_dir, second_dir = path/'first', path/'second'
                        first_dir.mkdir(); second_dir.mkdir()
                        first = stack.enter_context(reference(args, 'distribution') if direction == 'from-redis'
                                                    else server(args.nazo_server, first_dir, mode))
                        second = stack.enter_context(reference(args, 'distribution') if direction == 'to-redis'
                                                     else server(args.nazo_server, second_dir, mode))
                        with recording() as raw:
                            try:
                                actual, saved = flow(first, second, protocol, direction == 'from-redis')
                            finally:
                                output.write(json.dumps(dict(scope=scope, raw_observations=raw))+'\n')
                                output.flush()
                        compare(scope, expected, actual)
                        stack.close()
                        if mode and direction != 'to-redis':
                            with server(args.nazo_server, second_dir, mode) as port, closing(Connection(port, protocol)) as client:
                                left = [('reopen', command, reply) for command, reply in recovery]
                                right = [('reopen', command, client.request(*command)) for command, _ in recovery]
                                compare(scope, left, right)
        output.write(json.dumps(dict(observations=total, differences=differences))+'\n')
    print(json.dumps(dict(observations=total, differences=differences)), flush=True)
    raise SystemExit(bool(differences))


if __name__ == '__main__':
    main()
