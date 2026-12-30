"""Portable RDB snapshots, administration and ordinary transaction controls."""
from server_cases import help_shape
import argparse
from contextlib import closing, contextmanager
import json
from pathlib import Path
import shutil
from tempfile import TemporaryDirectory
import time

from matrix import running, PROFILE_MODULES
from replication_offsets import eventually
from streams import server
from topology import free_port
from wire import Connection


@contextmanager
def redis_server(args, directory, appendonly=False, extra_args=(), *, port=None):
    if port is None:
        port = free_port()
    command = [args.redis_server, '--port', str(port), '--bind', '127.0.0.1', '--protected-mode', 'no',
               '--dir', str(directory), '--save', '', '--appendonly', 'yes' if appendonly else 'no',
               '--appendfsync', 'always', '--repl-diskless-sync-delay', '0']
    for name in PROFILE_MODULES:
        command.extend(['--loadmodule', args.modules / f'{name}.so'])
    command.extend(extra_args)
    with running(command, directory, port) as port:
        yield port


def snapshot_instance(args, kind, directory):
    directory.mkdir(exist_ok=True)
    return redis_server(args, directory) if kind == 'redis' else server(args.nazo_server, directory)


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


def scenario(args, output):
    observations = 0
    def check(label, expected, actual, command=()):
        nonlocal observations
        observations += 1
        row = dict(case=label, expected=expected, actual=actual, equal=help_shape(command, expected) == help_shape(command, actual))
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


    if args.scope in ('all', 'admin', 'transactions', 'scheduling'):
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
                        check(f'RESP{protocol}/{label}', expected, observed, command)
                        return observed

                    if args.scope in ('all', 'admin'):
                        commands = [('MODULE',), ('MODULE', 'LIST', 'extra'), ('MODULE', 'LOAD'),
                                    ('MODULE', 'UNLOAD'), ('MODULE', 'HELP'), ('MODULE', 'missing'),
                                    ('MODULE', 'LOAD', '/absent/module.so'), ('MODULE', 'UNLOAD', 'absent'),
                                    ('SAVE', 'extra'), ('BGSAVE', 'invalid'), ('LASTSAVE', 'extra')]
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
                        pair('WATCH configuration', 'WATCH', 'watch')
                        for port in (reference_port, candidate_port):
                            with closing(Connection(port, protocol)) as other:
                                other.request('SET', 'watch', 1)
                        execute('WATCH aborts controls', [('CONFIG', 'SET', 'shutdown-timeout', 15),
                                                         ('SET', 'aborted', 3)])
                        pair('WATCH configuration remains unchanged', 'CONFIG', 'GET', 'shutdown-timeout')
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
                        execute('CONFIG forward order', [('CONFIG', 'GET', 'shutdown-timeout'),
                                                        ('SET', 'dynamic', 1), ('CONFIG', 'SET', 'shutdown-timeout', 7),
                                                        ('CONFIG', 'GET', 'shutdown-timeout'), ('INCR', 'dynamic'), ('INCR', 'dynamic')])
                        pair('mixed transaction final value', 'GET', 'dynamic')
                        execute('CONFIG change before following writes', [('CONFIG', 'SET', 'shutdown-timeout', 8),
                                                                           ('SET', 'dynamic', 99), ('CONFIG', 'GET', 'shutdown-timeout')])
                        pair('snapshot completed transactions', 'SAVE')
                    if args.scope in ('all', 'scheduling'):
                        def settled(connection):
                            status = persistence_info(connection)
                            return all(status.get(name, '0') == '0' for name in
                                       ('rdb_bgsave_in_progress', 'rdb_bgsave_scheduled'))
                        for connection in (oracle, actual):
                            assert eventually(lambda: settled(connection), 10)
                        pair('BGSAVE/duplicate/MULTI', 'MULTI')
                        pair('BGSAVE/duplicate/first', 'BGSAVE')
                        pair('BGSAVE/duplicate/second', 'BGSAVE')
                        pair('BGSAVE/duplicate/EXEC', 'EXEC')
                        for connection in (oracle, actual):
                            assert eventually(lambda: settled(connection), 10)
                if args.scope in ('all', 'transactions'):
                    for implementation, path in (('redis', reference), ('nazo', candidate)):
                        process = redis_server(args, path) if implementation == 'redis' else server(args.nazo_server, path)
                        with process as port, closing(Connection(port, protocol)) as connection:
                            query(connection, f'RESP{protocol}/{implementation}/complete transaction snapshot recovery', ['$', b'99'.hex()], 'GET', 'dynamic')

    return observations


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--redis-server', required=True)
    parser.add_argument('--modules', type=Path, required=True)
    parser.add_argument('--nazo-server', required=True)
    parser.add_argument('--output', type=Path, required=True)
    parser.add_argument('--scope', choices=('all', 'snapshots', 'admin', 'transactions', 'scheduling'), default='all')
    args = parser.parse_args()
    with args.output.open('w') as output:
        observations = scenario(args, output)
    print(json.dumps(dict(observations=observations, differences=0)), flush=True)


if __name__ == '__main__':
    main()
