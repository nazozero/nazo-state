"""Real persistence files, selective AOF recovery, immutable backups and fsync ACKs."""
import argparse
from contextlib import closing, contextmanager
import json
from pathlib import Path
import shutil
import socket
from tempfile import TemporaryDirectory
import time

from matrix import running, PROFILE_MODULES
from replication_offsets import eventually, info
from streams import server
from wire import Connection


@contextmanager
def redis_server(args, directory, appendonly=False):
    with socket.socket() as temporary:
        temporary.bind(('127.0.0.1', 0))
        port = temporary.getsockname()[1]
    command = [args.redis_server, '--port', str(port), '--bind', '127.0.0.1', '--protected-mode', 'no',
               '--dir', str(directory), '--save', '', '--appendonly', 'yes' if appendonly else 'no',
               '--appendfsync', 'always', '--repl-diskless-sync-delay', '0']
    for name in PROFILE_MODULES:
        command.extend(['--loadmodule', args.modules / f'{name}.so'])
    with running(command, directory, port) as port:
        yield port


def plain(frame):
    tag, value = frame
    if tag in ('$', '='):
        if tag == '=' and value is not None:
            return bytes.fromhex(value).decode().split(':', 1)[1]
        return bytes.fromhex(value).decode() if value is not None else None
    if tag == ':':
        return int(value)
    if tag in ('*', '~'):
        return [plain(item) for item in value] if value is not None else None
    if tag == '%':
        return {plain(key): plain(item) for key, item in value}
    return value


def persistence_info(connection):
    return dict(line.split(':', 1) for line in plain(connection.request('INFO', 'PERSISTENCE')).splitlines()
                if ':' in line and not line.startswith('#'))


def backup_info(connection):
    value = plain(connection.request('BACKUP', 'STATUS'))
    return dict(zip(value[::2], value[1::2])) if isinstance(value, list) else value


def scenario(args, output):
    observations = 0
    def check(label, expected, actual):
        nonlocal observations
        observations += 1
        row = dict(case=label, expected=expected, actual=actual, equal=expected == actual)
        output.write(json.dumps(row) + '\n'); output.flush()
        assert row['equal'], row

    def query(c, label, expected, *command):
        reply = c.request(*command)
        check(label, expected, reply)
        return reply

    if args.scope in ('all', 'snapshots'):
        with TemporaryDirectory() as temporary:
            directory = Path(temporary)
            saved = directory / 'saved'; saved.mkdir()
            with server(args.nazo_server, saved) as port, closing(Connection(port, 3)) as c:
                for command in [('SET', 's', 'hello'), ('HSET', 'h', 'field', 'value'),
                                ('TS.CREATE', 'ts'), ('TS.ADD', 'ts', 1, 2),
                                ('BF.ADD', 'b', 'v'), ('JSON.SET', 'j', '$', '{"a":1}')]:
                    assert c.request(*command)[0] != '-'
                query(c, 'save', ['+', 'OK'], 'SAVE')
                check('RDB exists', b'REDIS'.hex(), (saved / 'dump.rdb').read_bytes()[:5].hex())
                saved_time = plain(c.request('LASTSAVE'))
                check('LASTSAVE timestamp', True, abs(saved_time - int(time.time())) <= 3)
                c.request('SET', 's', 'after-background')
                query(c, 'bgsave starts', ['+', 'Background saving started'], 'BGSAVE')
                assert eventually(lambda: persistence_info(c).get('rdb_bgsave_in_progress') == '0', 10)
                check('bgsave successful', 'ok', persistence_info(c).get('rdb_last_bgsave_status'))
            expected = [('GET', 's'), ('HGETALL', 'h'), ('TS.RANGE', 'ts', '-', '+'),
                        ('BF.EXISTS', 'b', 'v'), ('JSON.GET', 'j')]
            with server(args.nazo_server, saved) as port, closing(Connection(port, 3)) as c:
                values = [c.request(*command) for command in expected]
                check('memory restart RDB', 'after-background', plain(values[0]))
            foreign = directory / 'redis'; foreign.mkdir()
            shutil.copyfile(saved / 'dump.rdb', foreign / 'dump.rdb')
            with redis_server(args, foreign) as port, closing(Connection(port, 3)) as c:
                for command, value in zip(expected, values, strict=True):
                    check('Redis reads Nazo RDB/' + command[0], value, c.request(*command))

    if args.scope in ('all', 'aof'):
        for mode in (None, 'sync'):
            for policy in ('always', 'everysec', 'no'):
                with TemporaryDirectory() as temporary:
                    directory = Path(temporary)
                    extra = ('--appendonly', 'yes', '--appendfsync', policy)
                    with server(args.nazo_server, directory, mode, extra_args=extra) as port, closing(Connection(port, 3)) as c:
                        script = ("redis.set_repl(redis.REPL_NONE);redis.call('SET','counter',10);"
                                  "redis.set_repl(redis.REPL_ALL);redis.call('INCR','counter');"
                                  "redis.set_repl(redis.REPL_AOF);redis.call('INCRBY','counter',20);"
                                  "redis.set_repl(redis.REPL_REPLICA);redis.call('INCR','counter');"
                                  "return redis.call('GET','counter')")
                        query(c, f'{mode}/{policy}/live', ['$', b'32'.hex()], 'EVAL', script, 0)
                        result = plain(c.request('WAITAOF', 1, 0, 2500 if policy != 'no' else 10))
                        check(f'{mode}/{policy}/local fsync', [0 if policy == 'no' else 1, 0], result)
                    with server(args.nazo_server, directory, mode, extra_args=extra) as port, closing(Connection(port, 3)) as c:
                        query(c, f'{mode}/{policy}/selective recovery', ['$', b'21'.hex()], 'GET', 'counter')
                        query(c, f'{mode}/{policy}/rewrite', ['+', 'Background append only file rewriting started'], 'BGREWRITEAOF')
                        assert eventually(lambda: persistence_info(c).get('aof_rewrite_in_progress') == '0', 10)
                        check('rewrite status', 'ok', persistence_info(c).get('aof_last_bgrewrite_status'))
                        c.request('INCR', 'counter')
                    with server(args.nazo_server, directory, mode, extra_args=extra) as port, closing(Connection(port, 3)) as c:
                        query(c, f'{mode}/{policy}/rewritten prefix plus suffix', ['$', b'22'.hex()], 'GET', 'counter')
                    foreign = directory / 'foreign'; foreign.mkdir()
                    shutil.copytree(directory / 'appendonlydir', foreign / 'appendonlydir')
                    with redis_server(args, foreign, True) as port, closing(Connection(port, 3)) as c:
                        query(c, f'{mode}/{policy}/Redis loads Nazo AOF', ['$', b'22'.hex()], 'GET', 'counter')

    if args.scope in ('all', 'backup'):
        for aof in (False, True):
            with TemporaryDirectory() as temporary:
                directory = Path(temporary)
                with server(args.nazo_server, directory, extra_args=('--appendonly', 'yes' if aof else 'no')) as port, closing(Connection(port, 3)) as c:
                    check('backup initial', 'idle', backup_info(c)['state'])
                    c.request('SET', 'k', 'base')
                    query(c, 'backup start', ['+', 'OK'], 'BACKUP', 'START')
                    assert eventually(lambda: backup_info(c)['state'] == 'incrementing', 10), backup_info(c)
                    first = plain(c.request('BACKUP', 'LIST'))
                    check('one immutable base', 1, len(first))
                    c.request('SET', 'k', 'increment')
                    c.request('MULTI'); c.request('INCR', 'tx'); c.request('INCR', 'tx'); c.request('EXEC')
                    query(c, 'backup seal', ['+', 'OK'], 'BACKUP', 'SEAL')
                    check('sealed state', 'sealed', backup_info(c)['state'])
                    paths = [Path(path) for path in plain(c.request('BACKUP', 'LIST'))]
                    check('three immutable files', 3, len(paths))
                    contents = [path.read_bytes() for path in paths]
                    c.request('SET', 'k', 'after-seal')
                    check('sealed files immutable', [b.hex() for b in contents], [path.read_bytes().hex() for path in paths])
                    for implementation in ('nazo', 'redis'):
                        destination = directory / ('restore-' + implementation); destination.mkdir()
                        (destination / 'appendonlydir').mkdir()
                        for path in paths: shutil.copyfile(path, destination / 'appendonlydir' / path.name)
                        process = server(args.nazo_server, destination, extra_args=('--appendonly', 'yes')) if implementation == 'nazo' else redis_server(args, destination, True)
                        with process as restored, closing(Connection(restored, 3)) as reader:
                            query(reader, implementation + '/restored backup value', ['$', b'increment'.hex()], 'GET', 'k')
                            query(reader, implementation + '/restored backup transaction', ['$', b'2'.hex()], 'GET', 'tx')
                    query(c, 'cleanup', ['+', 'OK'], 'BACKUP', 'CLEANUP')
                    check('cleanup removes artifacts', [], plain(c.request('BACKUP', 'LIST')))

    if args.scope in ('all', 'waits'):
        with TemporaryDirectory() as temporary:
            directory = Path(temporary)
            first = directory / 'first'; second = directory / 'second'; first.mkdir(); second.mkdir()
            with server(args.nazo_server, first, extra_args=('--appendonly', 'yes', '--appendfsync', 'always')) as p, redis_server(args, second, True) as r, closing(Connection(p, 3)) as primary, closing(Connection(r, 3)) as replica:
                assert replica.request('REPLICAOF', '127.0.0.1', p) == ['+', 'OK']
                assert eventually(lambda: info(replica).get('master_link_status') == 'up', 10)
                primary.request('SET', 'ack', '1')
                query(primary, 'Redis replica durable FACK', ['*', [[':', '1'], [':', '1']]], 'WAITAOF', 1, 1, 3000)
            first = directory / 'foreign-primary'; second = directory / 'native-replica'; first.mkdir(); second.mkdir()
            with redis_server(args, first, True) as p, server(args.nazo_server, second, extra_args=('--appendonly', 'yes', '--appendfsync', 'always')) as r, closing(Connection(p, 3)) as primary, closing(Connection(r, 3)) as replica:
                assert replica.request('REPLICAOF', '127.0.0.1', p) == ['+', 'OK']
                assert eventually(lambda: info(replica).get('master_link_status') == 'up', 10)
                primary.request('SET', 'ack', '1')
                query(primary, 'Nazo replica durable FACK', ['*', [[':', '1'], [':', '1']]], 'WAITAOF', 1, 1, 3000)
                check('replica rejects WAITAOF', True, replica.request('WAITAOF', 0, 0, 1)[1].startswith('ERR WAITAOF cannot be used with replica instances.'))

    if args.scope in ('all', 'admin', 'transactions'):
        for protocol in (2, 3):
            with TemporaryDirectory() as temporary:
                directory = Path(temporary)
                reference = directory / 'reference'; reference.mkdir()
                candidate = directory / 'candidate'; candidate.mkdir()
                with redis_server(args, reference) as reference_port, server(args.nazo_server, candidate) as candidate_port, \
                        closing(Connection(reference_port, protocol)) as oracle, closing(Connection(candidate_port, protocol)) as actual:
                    def pair(label, *command):
                        expected = oracle.request(*command)
                        observed = actual.request(*command)
                        check(f'RESP{protocol}/{label}', expected, observed)
                        return observed

                    if args.scope in ('all', 'admin'):
                        commands = [('MODULE',), ('MODULE', 'LIST', 'extra'), ('MODULE', 'LOAD'),
                                    ('MODULE', 'UNLOAD'), ('MODULE', 'HELP'), ('MODULE', 'missing'),
                                    ('MODULE', 'LOAD', '/absent/module.so'), ('MODULE', 'UNLOAD', 'absent'),
                                    ('BACKUP',), ('BACKUP', 'STATUS', 'extra'), ('BACKUP', 'STATUS'),
                                    ('BACKUP', 'LIST'), ('BACKUP', 'HELP'), ('BACKUP', 'missing'),
                                    ('BACKUP', 'SEAL'), ('BACKUP', 'ABORT'), ('BACKUP', 'CLEANUP'),
                                    ('SAVE', 'extra'), ('BGSAVE', 'invalid'), ('BGREWRITEAOF', 'extra'),
                                    ('LASTSAVE', 'extra'), ('WAITAOF', 2, 0, 1), ('WAITAOF', 1, 0, 1),
                                    ('WAITAOF', 0, 0, 1)]
                        for command in commands: pair('/'.join(map(str, command)), *command)
                        def capabilities(connection):
                            values = plain(connection.request('MODULE', 'LIST'))
                            rows = [dict(zip(row[::2], row[1::2])) if isinstance(row, list) else row for row in values]
                            # Linked Rust capabilities have no .so filesystem path.
                            return sorted((row['name'], row['ver'], row['args']) for row in rows)
                        check(f'RESP{protocol}/native module capabilities', capabilities(oracle), capabilities(actual))

                    if args.scope in ('all', 'transactions'):
                        def execute(label, commands):
                            pair(label + '/MULTI', 'MULTI')
                            for index, command in enumerate(commands): pair(f'{label}/queue{index}', *command)
                            return pair(label + '/EXEC', 'EXEC')

                        execute('SAVE forbidden', [('SET', 'aborted', 1), ('SAVE',), ('SET', 'aborted', 2)])
                        pair('queue error aborts data', 'GET', 'aborted')
                        execute('BGSAVE deferred', [('SET', 'snapshot', 1), ('BGSAVE',), ('INCR', 'snapshot')])
                        for connection in (oracle, actual):
                            assert eventually(lambda: persistence_info(connection).get('rdb_bgsave_in_progress') == '0', 10)
                        pair('BGSAVE includes complete transaction', 'GET', 'snapshot')
                        execute('rewrite deferred', [('SET', 'rewrite', 1), ('BGREWRITEAOF',), ('INCR', 'rewrite')])
                        for connection in (oracle, actual):
                            assert eventually(lambda: persistence_info(connection).get('aof_rewrite_in_progress') == '0', 10)
                        execute('BACKUP pending', [('BACKUP', 'START'), ('BACKUP', 'STATUS'), ('SET', 'backup-tx', 2)])
                        for connection in (oracle, actual):
                            assert eventually(lambda: backup_info(connection)['state'] == 'incrementing', 10)
                        pair('seal transaction backup', 'BACKUP', 'SEAL')
                        pair('cleanup transaction backup', 'BACKUP', 'CLEANUP')
                        pair('WATCH backup', 'WATCH', 'watch')
                        for port in (reference_port, candidate_port):
                            with closing(Connection(port, protocol)) as other: other.request('SET', 'watch', 1)
                        execute('WATCH aborts backup', [('BACKUP', 'START'), ('SET', 'aborted', 3)])
                        pair('WATCH backup remains idle', 'BACKUP', 'STATUS')
                        pair('WATCH data remains absent', 'GET', 'aborted')
                        for connection, port in ((oracle, reference_port), (actual, candidate_port)):
                            with closing(Connection(port, protocol)) as victim:
                                identifier = plain(victim.request('CLIENT', 'ID'))
                                connection.request('MULTI')
                                connection.request('SET', 'kill-tx', 'committed')
                                connection.request('CLIENT', 'KILL', 'ID', identifier)
                                observed = connection.request('EXEC')
                                check(f'RESP{protocol}/CLIENT KILL in EXEC/{port}', ['*', [['+', 'OK'], [':', '1']]], observed)
                                try: victim.request('PING'); disconnected = False
                                except (OSError, EOFError): disconnected = True
                                check(f'RESP{protocol}/killed client disconnected/{port}', True, disconnected)
                        pair('CLIENT KILL preserved data', 'GET', 'kill-tx')
                        # The default SKIPME applies to the executing connection in EXEC.
                        for connection, label in ((oracle, 'reference'), (actual, 'candidate')):
                            identifier = plain(connection.request('CLIENT', 'ID'))
                            connection.request('MULTI'); connection.request('CLIENT', 'KILL', 'ID', identifier)
                            check(f'RESP{protocol}/CLIENT KILL SKIPME/{label}', ['*', [[':', '0']]], connection.request('EXEC'))
                            query(connection, 'current client stays connected', ['+', 'PONG'], 'PING')
                        execute('CONFIG forward order', [('CONFIG', 'GET', 'appendonly'),
                                                        ('SET', 'dynamic', 1), ('CONFIG', 'SET', 'appendonly', 'yes'),
                                                        ('CONFIG', 'GET', 'appendonly'), ('INCR', 'dynamic'), ('INCR', 'dynamic')])
                        for connection in (oracle, actual):
                            assert eventually(lambda: persistence_info(connection).get('aof_rewrite_in_progress') == '0', 10)
                            connection.request('WAITAOF', 1, 0, 2500)
                        pair('AOF enabled transaction final', 'GET', 'dynamic')
                        execute('CONFIG disable before following writes', [('CONFIG', 'SET', 'appendonly', 'no'),
                                                                           ('SET', 'dynamic', 99), ('CONFIG', 'GET', 'appendonly')])
                if args.scope in ('all', 'transactions'):
                    for implementation, path in (('redis', reference), ('nazo', candidate)):
                        process = redis_server(args, path, True) if implementation == 'redis' else server(args.nazo_server, path, extra_args=('--appendonly', 'yes'))
                        with process as port, closing(Connection(port, protocol)) as connection:
                            query(connection, f'RESP{protocol}/{implementation}/dynamic AOF recovery', ['$', b'3'.hex()], 'GET', 'dynamic')
    return observations


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--redis-server', required=True)
    parser.add_argument('--modules', type=Path, required=True)
    parser.add_argument('--nazo-server', required=True)
    parser.add_argument('--output', type=Path, required=True)
    parser.add_argument('--scope', choices=('all', 'snapshots', 'aof', 'backup', 'waits', 'admin', 'transactions'), default='all')
    args = parser.parse_args()
    with args.output.open('w') as output:
        observations = scenario(args, output)
    print(json.dumps(dict(observations=observations, differences=0)), flush=True)


if __name__ == '__main__':
    main()
