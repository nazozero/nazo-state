"""Check explicit Redis AOF rejection and the authoritative native durability path."""
import argparse
from contextlib import closing
import hashlib
import json
from pathlib import Path
import shutil
from tempfile import TemporaryDirectory

from persistence import plain
from streams import server
from wire import Connection


AOF_REASON = 'Redis AOF persistence is not supported; use native Nazo-State persistence'
AOF_ERROR = ['-', 'ERR ' + AOF_REASON]
AOF_CONFIG_CASES = (
    ('appendonly', 'yes'),
    ('appendfsync', 'always'), ('appendfsync', 'everysec'), ('appendfsync', 'no'),
    ('aof-load-truncated', 'no'),
    ('aof-load-corrupt-tail-max-size', 0),
    ('aof-rewrite-incremental-fsync', 'yes'),
    ('no-appendfsync-on-rewrite', 'no'),
    ('aof-use-rdb-preamble', 'yes'),
    ('aof-timestamp-enabled', 'no'),
    ('aof-disable-auto-gc', 'no'),
    ('aof-rewrite-cpulist', '0'), ('aof_rewrite_cpulist', '0'),
    ('auto-aof-rewrite-percentage', 100), ('auto-aof-rewrite-min-size', '64mb'),
    ('appendfilename', 'custom.aof'), ('appenddirname', 'appendonlydir'),
)


def config_error(name, mode):
    if mode and name in ('appendonly', 'appendfsync'):
        return ['-', f"ERR CONFIG SET failed (possibly related to argument '{name}') - native WAL policy is immutable at runtime"]
    return ['-', f"ERR CONFIG SET failed (possibly related to argument '{name}') - {AOF_REASON}"]


def fields(client, *command):
    reply = plain(client.request(*command))
    return reply if isinstance(reply, dict) else dict(zip(reply[::2], reply[1::2]))


def foreign_artifacts(state):
    # Enumerate anew each time: hashing a saved path list misses files created
    # by an accidental Redis writer, including files in nested directories.
    paths = [state/'dump.rdb', *(state/'appendonlydir').rglob('*')]
    return {str(path.relative_to(state)): hashlib.sha256(path.read_bytes()).hexdigest()
            for path in sorted(paths) if path.is_file()}


def run(args, output):
    checks = 0

    def check(mode, protocol, case, actual, expected, **details):
        nonlocal checks
        checks += 1
        row = dict(mode=mode or 'memory', protocol=protocol, case=case,
                   actual=actual, expected=expected, equal=actual == expected, **details)
        output.write(json.dumps(row) + '\n'); output.flush()
        assert row['equal'], row

    def unsupported(mode, protocol, client, command, expected=AOF_ERROR):
        check(mode, protocol, 'explicit rejection/' + ' '.join(map(str, command)),
              client.request(*command), expected)

    def info(client, section):
        return dict(line.split(':', 1) for line in plain(client.request('INFO', section)).splitlines()
                    if ':' in line and not line.startswith('#'))

    def backlog(client):
        return info(client, 'REPLICATION')['repl_backlog_active']

    for mode in (None, 'write', 'sync'):
      for protocol in (2, 3):
        with TemporaryDirectory() as temporary:
            root = Path(temporary); state = root/'state'; state.mkdir()
            with server(args.nazo_server, state, mode) as port, closing(Connection(port, protocol)) as client:
                check(mode, protocol, 'initial write', client.request('SET', 'counter', 1), ['+', 'OK'])
                check(mode, protocol, 'history initially inactive', backlog(client), '0')
                for command in [('BGREWRITEAOF',),
                                ('WAITAOF', 0, 0, 1), ('WAITAOF', 1, 0, 1)]:
                    unsupported(mode, protocol, client, command)
                unsupported(mode, protocol, client, ('CONFIG', 'REWRITE'),
                            ['-', 'ERR The server is running without a config file'])
                for name, value in AOF_CONFIG_CASES:
                    unsupported(mode, protocol, client, ('CONFIG', 'SET', name, value), config_error(name, mode))
                check(mode, protocol, 'disabled setting', client.request('CONFIG', 'SET', 'appendonly', 'no'),
                      config_error('appendonly', mode) if mode else ['+', 'OK'])
                pair = [['$', b'appendonly'.hex()], ['$', (b'yes' if mode else b'no').hex()]]
                check(mode, protocol, 'native WAL enabled only with a directory', client.request('CONFIG', 'GET', 'appendonly'),
                      ['*', pair] if protocol == 2 else ['%', [pair]])
                check(mode, protocol, 'AOF runtime remains disabled', info(client, 'PERSISTENCE')['aof_enabled'], '0')
                check(mode, protocol, 'rejection does not activate history', backlog(client), '0')
                check(mode, protocol, 'transaction begins', client.request('MULTI'), ['+', 'OK'])
                for command in [('INCR', 'counter'), ('CONFIG', 'SET', 'appendonly', 'yes'), ('INCR', 'counter')]:
                    check(mode, protocol, 'queued/' + command[0], client.request(*command), ['+', 'QUEUED'])
                result = client.request('EXEC')
                check(mode, protocol, 'ordinary transaction effects and exact AOF error', result,
                      ['*', [[':', '2'], config_error('appendonly', mode), [':', '3']]])
                check(mode, protocol, "native increment", client.request("INCR", "counter"), [":", "4"])
                client.sock.sendall(b'*2\r\n$4\r\nINCR\r\n$7\r\ncounter\r\n' * 16)
                check(mode, protocol, 'native pipeline after rejected AOF commands',
                      [client.read() for _ in range(16)], [[':', str(n)] for n in range(5, 21)])
                check(mode, protocol, 'history remains inactive after native changes', backlog(client), '0')
                if mode is not None:
                    check(mode, protocol, 'native prefix barrier', client.request('NZSYNC'), ['+', 'OK'])
                    check(mode, protocol, 'native checkpoint', client.request('NZCHECKPOINT'), ['+', 'OK'])
                check(mode, protocol, 'no Redis AOF directory created', (state/'appendonlydir').exists(), False)
            # Check the native files separately from the AOF rejection controls.
            config = root/'nazo.conf'
            config.touch()
            extra = ['--config', str(config)]
            source = root/'source'
            source.mkdir()
            restore = root/'restore'
            restore.mkdir()
            with server(args.nazo_server, source, mode, extra_args=extra) as port, closing(Connection(port, protocol)) as client:
                def expect(command, expected=['+', 'OK']):
                    check(mode, protocol, ' '.join(command), client.request(*command), expected)

                def status(expected):
                    check(mode, protocol, 'backup state', fields(client, 'BACKUP', 'STATUS')['state'], expected)

                expect(('CONFIG', 'SET', 'timeout', '123'))
                expect(('CONFIG', 'SET', 'backup-sealed-ttl', '60'))
                expect(('CONFIG', 'SET', 'backupdirname', 'other'),
                       ['-', "ERR CONFIG SET failed (possibly related to argument 'backupdirname') - can't set immutable config"])
                expect(('CONFIG', 'REWRITE'))
                check(mode, protocol, 'timeout written', 'timeout 123' in config.read_text().splitlines(), True)
                status('idle')
                help_lines = plain(client.request('BACKUP', 'HELP'))
                check(mode, protocol, 'backup help', isinstance(help_lines, list) and 'SEAL' in help_lines, True)
                expect(('BACKUP', 'ABORT'), ['-', 'ERR No backup in progress'])
                expect(('BACKUP', 'START'))
                expect(('BACKUP', 'CLEANUP'), ['-', 'ERR Backup is in progress'])
                expect(('BACKUP', 'ABORT'))
                status('failed')
                expect(('BACKUP', 'CLEANUP'))
                expect(('SET', 'backup-probe', 'before'))
                expect(('BACKUP', 'START'))
                status('incrementing')
                base, = map(Path, plain(client.request('BACKUP', 'LIST')))
                check(mode, protocol, 'backup base', (base.is_absolute(), base.name, base.is_file()),
                      (True, 'base.rdb', True))
                expect(('SET', 'backup-probe', 'after'))
                expect(('BACKUP', 'SEAL'))
                status('sealed')
                paths = list(map(Path, plain(client.request('BACKUP', 'LIST'))))
                check(mode, protocol, 'sealed files', sorted(str(path) for path in paths if path.is_file()),
                      sorted(str(base.parent/name) for name in ('base.rdb', 'final.rdb', 'backup.manifest')))
                shutil.copyfile(base.parent/'final.rdb', restore/'dump.rdb')
                expect(('BACKUP', 'CLEANUP'))
                status('idle')
                check(mode, protocol, 'backup files removed', any(path.exists() for path in paths), False)
            with server(args.nazo_server, source, mode, extra_args=extra) as port, closing(Connection(port, protocol)) as client:
                check(mode, protocol, 'rewritten timeout on startup', fields(client, 'CONFIG', 'GET', 'timeout'), {'timeout': '123'})
                check(mode, protocol, 'rewritten backup ttl', fields(client, 'CONFIG', 'GET', 'backup-sealed-ttl'),
                      {'backup-sealed-ttl': '60'})
            with server(args.nazo_server, restore) as port, closing(Connection(port, protocol)) as client:
                check(mode, protocol, 'restore sealed value', plain(client.request('GET', 'backup-probe')), 'after')
            if mode is None:
                continue
            # Make a valid but stale RDB independently. A native reopen must ignore it.
            foreign = root/'foreign'; foreign.mkdir()
            with server(args.nazo_server, foreign) as port, closing(Connection(port, protocol)) as client:
                check(mode, protocol, 'foreign snapshot value', client.request('SET', 'counter', 999), ['+', 'OK'])
                check(mode, protocol, 'independent snapshot export', client.request('SAVE'), ['+', 'OK'])
            shutil.copyfile(foreign/'dump.rdb', state/'dump.rdb')
            aof = state/'appendonlydir'; aof.mkdir()
            (aof/'appendonly.aof.manifest').write_bytes(b'foreign artifact: not a native recovery root\n')
            (aof/'foreign.incr.aof').write_bytes(b'*3\r\n$3\r\nSET\r\n$7\r\ncounter\r\n$3\r\n999\r\n')
            before = foreign_artifacts(state)
            with server(args.nazo_server, state, mode) as port, closing(Connection(port, protocol)) as client:
                check(mode, protocol, 'native checkpoint remains authoritative', client.request('GET', 'counter'), ['$', b'20'.hex()])
                check(mode, protocol, 'reopen does not activate history', backlog(client), '0')
                check(mode, protocol, 'native writes remain healthy', client.request('INCR', 'counter'), [':', '21'])
                check(mode, protocol, 'new native prefix', client.request('NZSYNC'), ['+', 'OK'])
            check(mode, protocol, 'foreign artifacts untouched after checkpoint reopen', foreign_artifacts(state), before)
            with server(args.nazo_server, state, mode) as port, closing(Connection(port, protocol)) as client:
                check(mode, protocol, 'native WAL tail survives a second reopen', client.request('GET', 'counter'), ['$', b'21'.hex()])
                check(mode, protocol, 'second reopen does not activate history', backlog(client), '0')
                check(mode, protocol, 'second reopen leaves AOF disabled', info(client, 'PERSISTENCE')['aof_enabled'], '0')
            check(mode, protocol, 'foreign artifacts untouched after WAL reopen', foreign_artifacts(state), before)
    return dict(checks=checks, failures=0)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--nazo-server', required=True, type=Path)
    parser.add_argument('--output', required=True, type=Path)
    args = parser.parse_args()
    with args.output.open('w') as output:
        result = run(args, output)
    print(json.dumps(result, sort_keys=True))
