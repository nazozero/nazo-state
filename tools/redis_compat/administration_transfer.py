"""Actual key transfer, HLL inspection, and unassigned cluster-slot cleanup."""
import argparse
from contextlib import closing
import hashlib
import json
from pathlib import Path
import socket
from tempfile import TemporaryDirectory

from persistence import redis_server, plain
from replication_offsets import eventually
from streams import server
from wire import Connection


def compact(value):
    encoded = json.dumps(value, sort_keys=True).encode()
    return value if len(encoded) < 3000 else {'bytes': len(encoded), 'sha256': hashlib.sha256(encoded).hexdigest()}


def run(args, output):
    count = 0
    failed = 0
    def check(label, expected, actual):
        nonlocal count, failed
        count += 1
        equal = expected == actual
        failed += not equal
        output.write(json.dumps(dict(case=label, equal=equal, expected=compact(expected), actual=compact(actual))) + '\n')
        output.flush()

    def instance(kind, directory, extra=()):
        directory.mkdir(exist_ok=True)
        return redis_server(args, directory, extra_args=extra) if kind == 'redis' else server(args.nazo_server, directory, args.mode, extra_args=extra)

    if args.scope in ('all', 'hll'):
        with TemporaryDirectory() as temporary:
            root = Path(temporary)
            with instance('redis', root/'reference') as rp, instance('nazo', root/'candidate') as np:
                for version in (2, 3):
                    with closing(Connection(rp, version)) as r, closing(Connection(np, version)) as n:
                        def query(*command):
                            check(f'hll/RESP{version}/' + '/'.join(str(v) for v in command[:3]), r.request(*command), n.request(*command))
                        query('FLUSHDB')
                        for sub in ('ENCODING', 'GETREG', 'DECODE', 'TODENSE', 'unknown'):
                            query('PFDEBUG', sub, 'missing')
                        query('SET', 'wrong', 'not-hll')
                        query('PFDEBUG', 'ENCODING', 'wrong')
                        query('LPUSH', 'list', 'a')
                        query('PFDEBUG', 'GETREG', 'list')
                        query('PFADD', 'h')
                        query('PFDEBUG', 'DECODE', 'h')
                        for values in (('a',), ('b', 'c', 'd'), tuple('item:' + str(i) for i in range(50))):
                            query('PFADD', 'h', *values)
                            query('PFDEBUG', 'ENCODING', 'h')
                            query('PFDEBUG', 'DECODE', 'h')
                        query('PFCOUNT', 'h')
                        query('PEXPIREAT', 'h', 4102444800000)
                        query('BLESS', 'SET', 'h', 'NO-EVICT')
                        query('PFDEBUG', 'GETREG', 'h')
                        query('PEXPIRETIME', 'h')
                        query('BLESS', 'GET', 'h')
                        query('PFDEBUG', 'ENCODING', 'h')
                        query('PFDEBUG', 'TODENSE', 'h')
                        query('PFDEBUG', 'DECODE', 'h')
                        query('PFCOUNT', 'h')
                        query('PFDEBUG', 'unknown', 'h')
                        for raw in (b'HYLL\x01' + b'\0'*11 + b'\x5f\xff'*2,
                                    b'HYLL\x01' + b'\0'*11 + b'\x7f\xff'):
                            query('SET', 'synthetic', raw)
                            query('PFDEBUG', 'DECODE', 'synthetic')
                            query('PFDEBUG', 'TODENSE', 'synthetic')
                            query('PFDEBUG', 'GETREG', 'synthetic')
                        query('MULTI')
                        query('PFDEBUG', 'TODENSE', 'h')
                        query('EXEC')
                        query('EVAL', "return redis.call('PFDEBUG','GETREG','h')[1]", 0)
                        for value in ('OFF', 'ON', 'invalid'):
                            query('PFDEBUG', 'SIMD', value)
                            if value == 'invalid':
                                check(f'hll/RESP{version}/SIMD second status frame', r.read(), n.read())
                        query('PFDEBUG')
                        query('PFDEBUG', 'GETREG', 'h', 'extra')

    if args.scope in ('all', 'migrate'):
        def scenario(source, target, directory, version):
            observations = []
            with instance(source, directory/'source') as sp, instance(target, directory/'target') as tp:
                with closing(Connection(sp, version)) as s, closing(Connection(tp, version)) as t:
                    def q(c, label, *command):
                        observations.append((label, c.request(*command)))
                    def move(label, key, db=0, *options):
                        q(s, label, 'MIGRATE', '127.0.0.1', tp, key, db, 1000, *options)
                    def state(label, *keys):
                        q(s, label+'/source', 'MGET', *keys)
                        q(t, label+'/target', 'MGET', *keys)
                    q(s, 'seed', 'MSET', 'a', '1', 'b', '2', 'c', '3')
                    move('move one', 'a'); state('moved', 'a')
                    move('copy one', 'b', 0, 'COPY'); state('copied', 'b')
                    move('busy target', 'b'); state('busy retained', 'b')
                    q(s, 'change source', 'SET', 'b', 'new')
                    move('replace target', 'b', 0, 'REPLACE'); state('replaced', 'b')
                    q(s, 'missing target-independent', 'MIGRATE', '127.0.0.1', 1, 'missing', 100, 1)
                    q(s, 'missing list', 'MIGRATE', '127.0.0.1', 1, '', 100, 1, 'KEYS')
                    q(s, 'invalid timeout', 'MIGRATE', '127.0.0.1', tp, 'c', 0, 'bad')
                    move('invalid options', 'c', 0, 'BAD')
                    move('KEYS must use empty key', 'c', 0, 'KEYS', 'c')
                    move('invalid target DB', 'c', -1)
                    state('DB failure retained', 'c')
                    q(s, 'partial seed', 'MSET', 'x', 'x', 'y', 'y', 'z', 'z')
                    q(t, 'partial conflict', 'SET', 'y', 'old')
                    move('partial errors continue', '', 0, 'KEYS', 'x', 'y', 'z')
                    state('partial acknowledgements', 'x', 'y', 'z')
                    q(s, 'duplicate seed', 'SET', 'duplicate', 'v')
                    move('duplicate key', '', 0, 'KEYS', 'duplicate', 'duplicate')
                    state('duplicate acknowledgement', 'duplicate')
                    q(s, 'DB seed', 'SET', 'db3', 'third')
                    move('nonzero DB', 'db3', 3)
                    q(t, 'select DB3', 'SELECT', 3)
                    q(t, 'DB3 result', 'GET', 'db3')
                    q(t, 'select DB0', 'SELECT', 0)
                    q(s, 'auth seed', 'SET', 'secure', 'ok')
                    q(t, 'set target password', 'ACL', 'SETUSER', 'default', '>secret')
                    move('invalid AUTH', 'secure', 0, 'AUTH', 'wrong')
                    q(s, 'AUTH failure retains', 'GET', 'secure')
                    move('AUTH succeeds', 'secure', 0, 'COPY', 'AUTH', 'secret')
                    move('AUTH2 succeeds', 'secure', 0, 'REPLACE', 'AUTH2', 'default', 'secret')
                    q(t, 'clear target password', 'ACL', 'SETUSER', 'default', 'nopass')
                    state('authenticated move', 'secure')
                    many = [f'many:{i}' for i in range(70)]
                    q(s, 'large transaction seed', 'MSET', *sum(([key, str(i)] for i, key in enumerate(many)), []))
                    move('large transaction move', '', 0, 'KEYS', *many)
                    state('large transaction results', *many)
                    q(s, 'absolute ttl seed', 'SET', 'expiry', 'v', 'PXAT', 4102444800000)
                    move('expiry move', 'expiry')
                    # DUMP's clock and the peer's processing interval may differ
                    # by a few milliseconds; absence/preservation is exact.
                    ttl = plain(t.request('PEXPIRETIME', 'expiry'))
                    observations.append(('expiry retained within transit window', abs(ttl-4102444800000) < 1000))
                    modules = [
                        (('JSON.SET', 'json', '$', '{"v":1}'), ('JSON.GET', 'json')),
                        (('BF.ADD', 'bloom', 'member'), ('BF.EXISTS', 'bloom', 'member')),
                        (('TS.ADD', 'series', 7, 2.5), ('TS.RANGE', 'series', '-', '+')),
                        (('VADD', 'vector', 'VALUES', 2, 1, 0, 'm'), ('VEMB', 'vector', 'm')),
                        (('LPUSH', 'list', 'a', 'b', 'c'), ('LRANGE', 'list', 0, -1)),
                    ]
                    for seed, read in modules:
                        q(s, 'module seed/'+seed[0], *seed)
                        move('module migrate/'+seed[0], seed[1])
                        q(t, 'module target/'+seed[0], *read)
                        q(s, 'module source absent/'+seed[0], 'EXISTS', seed[1])
                    q(s, 'transaction seed', 'SET', 'tx', 'yes')
                    q(s, 'MULTI', 'MULTI')
                    move('queued migrate', 'tx')
                    q(s, 'EXEC', 'EXEC')
                    state('transaction transferred', 'tx')
            return observations
        for version in (2, 3):
            with TemporaryDirectory() as temporary:
                root = Path(temporary)
                reference = root/'reference'; reference.mkdir()
                expected = scenario('redis', 'redis', reference, version)
                for source, target in (('nazo', 'redis'), ('redis', 'nazo'), ('nazo', 'nazo')):
                    directory = root/(source+'-'+target); directory.mkdir()
                    actual = scenario(source, target, directory, version)
                    for e, a in zip(expected, actual, strict=True):
                        check(f'migrate/{source}-{target}/RESP{version}/{e[0]}', e, a)

    if args.scope in ('all', 'trim'):
        def cluster(kind, root, version):
            with socket.socket() as sock:
                sock.bind(('127.0.0.1', 0)); bus = sock.getsockname()[1]
            extra = ('--cluster-enabled', 'yes', '--cluster-port', str(bus),
                     '--cluster-config-file', str(root/'nodes.conf'), '--cluster-bus-port-protected-mode', 'no')
            observations = []
            with instance(kind, root, extra) as port, closing(Connection(port, version)) as c:
                def q(*command):
                    value = c.request(*command); observations.append((command, value)); return value
                q('CLUSTER', 'ADDSLOTSRANGE', 0, 16383)
                assert eventually(lambda: 'cluster_state:ok' in plain(c.request('CLUSTER', 'INFO')), 5)
                q('SET', 'trim:key', 'value')
                slot = plain(q('CLUSTER', 'KEYSLOT', 'trim:key'))
                for command in [('TRIMSLOTS',), ('TRIMSLOTS', 'BAD', 1, 0, 1),
                                ('TRIMSLOTS', 'RANGES', 0, 0, 1), ('TRIMSLOTS', 'RANGES', 'bad', 0, 1),
                                ('TRIMSLOTS', 'RANGES', 1, -1, 0), ('TRIMSLOTS', 'RANGES', 1, 8, 7),
                                ('TRIMSLOTS', 'RANGES', 2, 1, 3, 3, 4), ('TRIMSLOTS', 'RANGES', 1, slot, slot)]:
                    q(*command)
                q('DBSIZE')
                q('CLUSTER', 'DELSLOTS', slot)
                q('TRIMSLOTS', 'RANGES', 1, slot, slot)
                assert eventually(lambda: plain(c.request('DBSIZE')) == 0, 5)
                q('DBSIZE')
                q('TRIMSLOTS', 'RANGES', 1, slot, slot)
                q('CLUSTER', 'ADDSLOTS', slot)
                q('MULTI'); q('TRIMSLOTS', 'RANGES', 1, slot, slot); q('EXEC')
            return observations
        for version in (2, 3):
            with TemporaryDirectory() as temporary:
                root = Path(temporary)
                expected = cluster('redis', root/'reference', version)
                actual = cluster('nazo', root/'candidate', version)
                for index, (e, a) in enumerate(zip(expected, actual, strict=True)):
                    check(f'trim/RESP{version}/{index}', e, a)
    return dict(observations=count, differences=failed, mode=args.mode, scope=args.scope)


if __name__ == '__main__':
    parser = argparse.ArgumentParser()
    parser.add_argument('--nazo-server', type=Path, required=True)
    parser.add_argument('--redis-server', type=Path, required=True)
    parser.add_argument('--modules', type=Path, required=True)
    parser.add_argument('--output', type=Path, required=True)
    parser.add_argument('--scope', choices=('all', 'hll', 'migrate', 'trim'), default='all')
    parser.add_argument('--mode', choices=('sync', 'write', 'sync-published', 'write-published'))
    args = parser.parse_args()
    with args.output.open('w') as output:
        result = run(args, output)
    print(json.dumps(result, sort_keys=True))
    if result['differences']:
        raise SystemExit(1)
