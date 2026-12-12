"""Vector graph cross-DUMP, bidirectional replication and durable recovery."""
import argparse
from contextlib import ExitStack, closing
import json
from pathlib import Path
import random
import struct
import tempfile

from matrix import reference
from replication_offsets import eventually, info
from streams import server
from wire import Connection


def fixtures():
    rng = random.Random(812000)
    for quant in ('NOQUANT', 'Q8', 'BIN'):
        for dimension, reduce in ((3, None), (17, 8)):
            key = f'vector:rdb:{quant}:{dimension}'
            members = [b'a\x00', b'b\xff', b'c', b'last']
            setup = []
            vectors = []
            for index, member in enumerate(members):
                values = [rng.uniform(-3, 3) for _ in range(dimension)]
                raw = struct.pack('<' + 'f' * dimension, *values)
                vectors.append(raw)
                command = ['VADD', key]
                if reduce is not None:
                    command += ['REDUCE', reduce]
                command += ['FP32', raw, member, quant, 'M', 4]
                if index % 2 == 0:
                    command += ['SETATTR', b'{"n":' + str(index).encode() + b'}']
                setup.append(command)
            yield key, members, setup, vectors[0]


def jsonable(value):
    if isinstance(value, bytes):
        return {'hex': value.hex()}
    if isinstance(value, (list, tuple)):
        return [jsonable(item) for item in value]
    return value


def fields(reply):
    if reply[0] == '%':
        pairs = reply[1]
    else:
        assert reply[0] == '*' and len(reply[1]) % 2 == 0, reply
        pairs = zip(reply[1][::2], reply[1][1::2])
    return {(bytes.fromhex(k[1]).decode() if k[0] == '$' else k[1]): v for k, v in pairs}


def graph(reply):
    assert reply[0] == '*', reply
    out = []
    for layer in reply[1]:
        if layer[0] == '%':
            pairs = layer[1]
        else:
            assert layer[0] == '*' and len(layer[1]) % 2 == 0, layer
            pairs = list(zip(layer[1][::2], layer[1][1::2]))
        # RESTORE itself sorts node IDs, so an in-memory adjacency order need
        # not survive. Preserve every level, neighbor and exact score value.
        out.append(sorted([[a, b] for a, b in pairs], key=repr))
    return out


def ranking(reply):
    if reply[0] == '%':
        return reply
    assert reply[0] == '*' and len(reply[1]) % 2 == 0, reply
    groups = []
    for member, score in zip(reply[1][::2], reply[1][1::2]):
        if not groups or groups[-1][0] != score:
            groups.append([score, []])
        groups[-1][1].append(member)
    for score, members in groups:
        members.sort(key=repr)
    # Only consecutive exactly equal scores may exchange order. Different
    # scores, rank order, membership, precision and RESP tags remain intact.
    return ['*', groups]


def queries(key, members, query):
    yield ('TYPE', key)
    yield ('VCARD', key)
    yield ('VDIM', key)
    yield ('VRANGE', key, '-', '+')
    yield ('VSIM', key, 'FP32', query, 'COUNT', 20, 'WITHSCORES', 'TRUTH')
    for member in members:
        yield ('VEMB', key, member)
        yield ('VEMB', key, member, 'RAW')
        yield ('VGETATTR', key, member)


def flow(first, second, version, first_redis, check):
    with ExitStack() as stack:
        primary = stack.enter_context(closing(Connection(first, version)))
        replica = stack.enter_context(closing(Connection(second, version)))
        watcher = stack.enter_context(closing(Connection(second, version)))
        if first_redis:
            assert primary.request('CONFIG', 'SET', 'repl-diskless-sync-delay', 0) == ['+', 'OK']
        for client in (primary, replica, watcher):
            assert client.request('SELECT', 3) == ['+', 'OK']
        datasets = list(fixtures())
        def compare(stage, key, members, query, with_graph=False, reference_conflict=False):
            for command in queries(key, members, query):
                check(stage + '/' + key + '/' + command[0], primary.request(*command), replica.request(*command),
                      ranking if command[0] == 'VSIM' else lambda x: x,
                      reference_conflict and command[0] == 'VGETATTR' and command[2] == members[0])
            left = fields(primary.request('VINFO', key))
            right = fields(replica.request('VINFO', key))
            for name in ('quant-type', 'hnsw-m', 'vector-dim', 'projection-input-dim',
                         'size', 'attributes-count', 'hnsw-max-node-uid'):
                check(stage + '/' + key + '/VINFO/' + name, left[name], right[name],
                      reference_conflict=reference_conflict and name == 'hnsw-max-node-uid')
            if with_graph:
                check(stage + '/' + key + '/VINFO/max-level', left['max-level'], right['max-level'])
                for member in members:
                    command = ('VLINKS', key, member, 'WITHSCORES')
                    check(stage + '/' + key + '/VLINKS/' + member.hex(),
                          primary.request(*command), replica.request(*command), graph)
        for key, members, setup, query in datasets:
            for command in setup:
                assert primary.request(*command) in ([':', '1'], ['#', 't'])
            dumped = primary.request('DUMP', key)
            assert dumped[0] == '$', (key, dumped)
            payload = bytes.fromhex(dumped[1])
            check('cross-restore/' + key, ['+', 'OK'], replica.request('RESTORE', key, 4000000000000, payload, 'ABSTTL'))
            check('cross-ttl/' + key, [':', '4000000000000'], replica.request('PEXPIRETIME', key))
            compare('cross', key, members, query, True)
            watcher.request('WATCH', key)
            failed = replica.request('RESTORE', key, 0, payload[:-1], 'REPLACE')
            check('incomplete-rejected/' + key, '-', failed[0])
            watcher.request('MULTI'); watcher.request('PING')
            check('incomplete-keeps-WATCH/' + key, ['*', [['+', 'PONG']]], watcher.request('EXEC'))
            check('incomplete-keeps-TTL/' + key, [':', '4000000000000'], replica.request('PEXPIRETIME', key))
            returned = replica.request('DUMP', key)
            assert returned[0] == '$', returned
            check('reverse-restore/' + key, ['+', 'OK'], primary.request('RESTORE', key, 0, bytes.fromhex(returned[1]), 'REPLACE'))
            compare('reverse', key, members, query, True)
            primary.request('PEXPIREAT', key, 4000000000000)
        check('follow', ['+', 'OK'], replica.request('REPLICAOF', '127.0.0.1', first))
        assert eventually(lambda: info(replica).get('master_link_status') == 'up', 8), info(replica)
        serial = 0
        def sync():
            nonlocal serial
            serial += 1
            assert primary.request('SET', 'vector:barrier', serial) == ['+', 'OK']
            assert primary.request('WAIT', 1, 5000) == [':', '1']
            wanted = primary.request('GET', 'vector:barrier')
            assert eventually(lambda: replica.request('GET', 'vector:barrier') == wanted, 5)
        sync()
        identities = {}
        for key, members, setup, query in datasets:
            compare('full', key, members, query, True)
            identities[key] = fields(replica.request('VINFO', key))['vset-uid']
            check('full-TTL/' + key, [':', '4000000000000'], replica.request('PEXPIRETIME', key))
        primary.request('MULTI')
        for key, members, setup, query in datasets:
            primary.request('VSETATTR', key, members[0], b'{"changed":true}')
        assert primary.request('EXEC')[0] == '*'
        sync()
        for key, members, setup, query in datasets:
            compare('incremental-attributes', key, members, query)
            now = fields(replica.request('VINFO', key))['vset-uid']
            check('incremental-retains-object-identity/' + key, identities[key], now)
        primary.request('MULTI')
        for key, members, setup, query in datasets:
            primary.request('VREM', key, members[-1])
        assert primary.request('EXEC')[0] == '*'
        sync()
        for key, members, setup, query in datasets:
            compare('incremental-delete', key, members[:-1], query)
            check('delete-retains-object-identity/' + key, identities[key],
                  fields(replica.request('VINFO', key))['vset-uid'])
        # Replacing existing embeddings after import exercises retained REDUCE
        # coefficients and IDs. The new graph may choose random levels.
        prior_replace = {
            key: (replica.request('VGETATTR', key, members[0]),
                  fields(replica.request('VINFO', key))['hnsw-max-node-uid'])
            for key, members, setup, query in datasets
        } if first_redis else {}
        primary.request('MULTI')
        for key, members, setup, query in datasets:
            primary.request(*setup[0])
        assert primary.request('EXEC')[0] == '*'
        sync()
        for key, members, setup, query in datasets:
            if first_redis:
                old_attribute, old_uid = prior_replace[key]
                check('upstream-omitted-replacement-keeps-attribute/' + key,
                      old_attribute, replica.request('VGETATTR', key, members[0]))
                check('upstream-omitted-replacement-keeps-node-id/' + key,
                      old_uid, fields(replica.request('VINFO', key))['hnsw-max-node-uid'])
            # Redis 8.12's VADD implementation only propagates when a member
            # was newly added. A replacement changes its primary but leaves
            # its replica unchanged. Keep those raw observations as an
            # explicit reference/acknowledged-write-contract conflict. Nazo
            # primaries remain subject to complete write propagation here.
            compare('incremental-replace', key, members[:-1], query,
                    reference_conflict=first_redis)
            check('replacement-retains-object-identity/' + key, identities[key],
                  fields(replica.request('VINFO', key))['vset-uid'])
        check('promote', ['+', 'OK'], replica.request('REPLICAOF', 'NO', 'ONE'))
        saved = [(command, replica.request(*command)) for key, members, setup, query in datasets
                 for command in queries(key, members[:-1], query)]
        return saved


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--redis-server', required=True, type=lambda p: str(Path(p).resolve()))
    parser.add_argument('--nazo-server', type=lambda p: str(Path(p).resolve()))
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    observations = differences = reference_conflicts = 0
    with args.output.open('w') as output:
        for version in (2, 3):
            plans = [('reference', None)] if not args.nazo_server else [
                (direction, mode) for mode in (None, 'sync-group')
                for direction in ('from-redis', 'to-redis', 'native')]
            for direction, mode in plans:
                def check(case, expected, actual, canonical=lambda x: x, reference_conflict=False):
                    nonlocal observations, differences, reference_conflicts
                    equal = canonical(expected) == canonical(actual)
                    observations += 1
                    if reference_conflict:
                        reference_conflicts += not equal
                    else:
                        differences += not equal
                    output.write(json.dumps(dict(resp=version, mode=mode or 'memory', direction=direction,
                        case=case, expected=jsonable(expected), actual=jsonable(actual), equal=equal,
                        reference_contract_conflict=reference_conflict)) + '\n')
                with tempfile.TemporaryDirectory() as directory, ExitStack() as stack:
                    root = Path(directory)
                    first, second = root / 'first', root / 'second'
                    first.mkdir(); second.mkdir()
                    left = stack.enter_context(reference(args, 'core') if direction in ('reference', 'from-redis')
                                               else server(args.nazo_server, first, mode))
                    right = stack.enter_context(reference(args, 'core') if direction in ('reference', 'to-redis')
                                                else server(args.nazo_server, second, mode))
                    saved = flow(left, right, version, direction in ('reference', 'from-redis'), check)
                    stack.close()
                    if mode and direction != 'to-redis':
                        with server(args.nazo_server, second, mode) as port, closing(Connection(port, version)) as reopened:
                            reopened.request('SELECT', 3)
                            for command, expected in saved:
                                check('durable-reopen/' + command[0], expected, reopened.request(*command))
                output.flush()
    print(json.dumps(dict(vector_rdb_observations=observations, differences=differences,
                          reference_contract_conflicts=reference_conflicts)), flush=True)
    assert differences == 0


if __name__ == '__main__':
    main()
