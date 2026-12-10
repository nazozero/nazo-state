"""CONFIG appendonly order, toggle history, and AOF-only EXEC recovery.

Retain raw RESP2/3 replies. CONFIG GET pairs are unordered; INFO compares only
the deterministic AOF lifecycle fields. Recovery copies only AOF files into a
fresh directory, so a native WAL cannot hide a missing or replayed AOF effect.
"""
import argparse
from contextlib import closing
import json
from pathlib import Path
import shutil
from tempfile import TemporaryDirectory

from config_transactions import normalize as config_normalize
from persistence import backup_info, persistence_info, plain, redis_server
from replication_offsets import eventually
from streams import server
from wire import Connection


CASES = [
    ('off unchanged', False, ('no',)),
    ('on unchanged', True, ('yes',)),
    ('enable', False, ('yes',)),
    ('disable', True, ('no',)),
    ('cancel enable', False, ('yes', 'no')),
    ('restart', True, ('no', 'yes')),
    ('restart then disable', True, ('no', 'yes', 'no')),
    ('enable cancel retry', False, ('yes', 'no', 'yes')),
]
INFO_FIELDS = ('aof_enabled', 'aof_rewrite_in_progress', 'aof_rewrite_scheduled')


def normalize(command, reply, queued=()):
    if (command[0] == 'EXEC' and reply[0] == '*' and reply[1] is not None
            and len(reply[1]) == len(queued)):
        return ['*', [normalize(child, value) for child, value in zip(queued, reply[1])]]
    if command == ('INFO', 'persistence') and reply[0] in ('$', '='):
        fields = dict(line.split(':', 1) for line in plain(reply).splitlines()
                      if ':' in line and not line.startswith('#'))
        return [reply[0], {name: fields[name] for name in INFO_FIELDS}]
    return config_normalize(command, reply)


class Recorder:
    def __init__(self, connection):
        self.connection, self.rows, self.queued = connection, [], []

    def ask(self, *command, actor=None):
        reply = (actor or self.connection).request(*command)
        self.rows.append(dict(command=command, reply=reply,
                              normalized=normalize(command, reply, self.queued)))
        if command[0] == 'MULTI':
            self.queued.clear()
        elif command[0] in ('EXEC', 'DISCARD'):
            self.queued.clear()
        elif reply == ['+', 'QUEUED']:
            self.queued.append(command)
        return reply

    def transaction(self, commands):
        self.ask('MULTI')
        for command in commands:
            self.ask(*command)
        self.ask('EXEC')


def exercise(port, protocol, initial, toggles):
    with closing(Connection(port, protocol)) as connection:
        recorder = Recorder(connection)
        ask, transaction = recorder.ask, recorder.transaction
        ask('SET', 'counter', 0)
        ask('SELECT', 1)
        ask('SET', 'other', 40)
        ask('SELECT', 0)
        ask('CONFIG', 'SET', 'bitmap-default-roaring', 'no', 'array-slice-size', 256)

        # Invalid mixed batches, WATCH aborts and DISCARD cannot initiate a
        # physical AOF transition or partially install a validated CONFIG batch.
        opposite = 'no' if initial else 'yes'
        transaction([
            ('CONFIG', 'SET', 'appendonly', opposite, 'bitmap-default-roaring', 'yes',
             'maxmemory-policy', 'invalid-policy'),
            ('CONFIG', 'GET', 'appendonly', 'bitmap-default-roaring'),
        ])
        ask('WATCH', 'watched')
        with closing(Connection(port, protocol)) as other:
            ask('SET', 'watched', 1, actor=other)
        transaction([('CONFIG', 'SET', 'appendonly', opposite), ('SET', 'aborted', 1)])
        ask('CONFIG', 'GET', 'appendonly')
        ask('GET', 'aborted')
        ask('MULTI')
        ask('CONFIG', 'SET', 'appendonly', opposite)
        ask('DISCARD')
        ask('CONFIG', 'GET', 'appendonly')

        commands = [('INFO', 'persistence'), ('WAITAOF', 1, 0, 1)]
        for index, toggle in enumerate(toggles):
            commands.extend([
                ('INCR', 'counter'),
                ('CONFIG', 'SET', 'appendonly', toggle, 'bitmap-default-roaring', 'yes',
                 'array-slice-size', 512 << index),
                ('CONFIG', 'GET', 'appendonly', 'bitmap-default-roaring', 'array-slice-size'),
                ('SETBIT', f'bitmap:{index}', 256, 1), ('TYPE', f'bitmap:{index}'),
                ('ARSET', f'array:{index}', 700, 'value'), ('ARINFO', f'array:{index}'),
                ('INFO', 'persistence'), ('WAITAOF', 1, 0, 1),
            ])
        # A restart's final snapshot includes effects explicitly excluded from
        # command propagation. A steady AOF preserves the selective history.
        commands.extend([
            ('EVAL', "redis.set_repl(redis.REPL_NONE);redis.call('SET','not-propagated','snapshot');"
             "return redis.call('INCR','counter')", 0),
            ('SELECT', 1), ('INCR', 'other'), ('SELECT', 0), ('INCR', 'counter'),
        ])
        transaction(commands)
        if toggles[-1] == 'yes':
            assert eventually(lambda: all(persistence_info(connection).get(name) == '0'
                                          for name in INFO_FIELDS[1:]), 10)
            ask('WAITAOF', 1, 0, 1000)
        for command in [('GET', 'counter'), ('GET', 'not-propagated'),
                        ('SELECT', 1), ('GET', 'other'), ('SELECT', 0)]:
            ask(*command)
        return recorder.rows


def recovered(port, protocol, toggles):
    with closing(Connection(port, protocol)) as connection:
        recorder = Recorder(connection)
        commands = [('GET', 'counter'), ('GET', 'not-propagated'), ('GET', 'aborted'),
                    ('SELECT', 1), ('GET', 'other'), ('SELECT', 0)]
        for index in range(len(toggles)):
            commands.extend([('GETBIT', f'bitmap:{index}', 256),
                             ('ARGET', f'array:{index}', 700)])
        for command in commands:
            recorder.ask(*command)
        return recorder.rows


def backup_stop(port, protocol):
    with closing(Connection(port, protocol)) as connection:
        recorder = Recorder(connection)
        recorder.ask('SET', 'backup-counter', 0)
        recorder.ask('BACKUP', 'START')
        assert eventually(lambda: backup_info(connection)['state'] == 'incrementing', 10)
        recorder.transaction([
            ('INCR', 'backup-counter'), ('CONFIG', 'SET', 'appendonly', 'no'),
            ('INCR', 'backup-counter'), ('CONFIG', 'SET', 'appendonly', 'yes'),
            ('INCR', 'backup-counter'),
        ])
        status = connection.request('BACKUP', 'STATUS')
        fields = plain(status)
        if isinstance(fields, list):
            fields = dict(zip(fields[::2], fields[1::2]))
        recorder.rows.append(dict(command=('BACKUP', 'STATUS'), reply=status,
                                  normalized=[status[0], {key: fields[key] for key in ('state', 'error')}]))
        recorder.ask('GET', 'backup-counter')
        return recorder.rows


def run(args, candidate, mode, protocol, case):
    _, initial, toggles = case
    with TemporaryDirectory() as temporary:
        root = Path(temporary)
        source, recovery = root / 'source', root / 'recovery'
        source.mkdir(); recovery.mkdir()

        def process(path, enabled, storage=None):
            return (server(candidate, path, storage, extra_args=(
                '--appendonly', 'yes' if enabled else 'no', '--appendfsync', 'always'))
                if candidate else redis_server(args, path, enabled))

        with process(source, initial, mode) as port:
            commands = exercise(port, protocol, initial, toggles)
            live = recovered(port, protocol, toggles)
        aof = source / 'appendonlydir'
        had_aof = aof.exists() and any(path.is_file() for path in aof.iterdir())
        if aof.exists():
            shutil.copytree(aof, recovery / 'appendonlydir')
        commands.append(dict(command=('AOF', 'FILES'), reply=had_aof))
        with process(recovery, True) as port:
            recovery_rows = recovered(port, protocol, toggles)
        native = None
        if candidate and mode:
            with process(source, False, mode) as port:
                native = recovered(port, protocol, toggles)
        return commands, recovery_rows, live, native


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--redis-server', required=True)
    parser.add_argument('--modules', required=True, type=Path)
    parser.add_argument('--candidate')
    parser.add_argument('--output', required=True, type=Path)
    args = parser.parse_args()
    observations = differences = 0
    modes = (None, 'write-group', 'sync-group') if args.candidate else (None,)
    with args.output.open('w') as output:
        def compare(label, protocol, mode, expected, actual):
            nonlocal observations, differences
            assert len(expected) == len(actual), (label, len(expected), len(actual))
            for index, (first, second) in enumerate(zip(expected, actual)):
                equal = (first['command'] == second['command'] and
                         first.get('normalized', first['reply']) == second.get('normalized', second['reply']))
                observations += 1
                differences += not equal
                output.write(json.dumps(dict(case=label, protocol=protocol, mode=mode or 'memory',
                                             index=index, expected=first, actual=second, equal=equal)) + '\n')
            output.flush()

        for protocol in (2, 3):
            for case in CASES:
                reference = run(args, None, None, protocol, case)
                for mode in modes:
                    actual = run(args, args.candidate, mode, protocol, case) if args.candidate else reference
                    for phase, expected, observed in zip(('commands', 'AOF recovery'), reference[:2], actual[:2]):
                        compare(case[0] + '/' + phase, protocol, mode, expected, observed)
                    if actual[3] is not None:
                        compare(case[0] + '/native WAL recovery', protocol, mode, actual[2], actual[3])
            with TemporaryDirectory() as temporary:
                directory = Path(temporary)
                with redis_server(args, directory, True) as port:
                    reference = backup_stop(port, protocol)
            for mode in modes:
                if args.candidate:
                    with TemporaryDirectory() as temporary:
                        directory = Path(temporary)
                        with server(args.candidate, directory, mode, extra_args=(
                                '--appendonly', 'yes', '--appendfsync', 'always')) as port:
                            actual = backup_stop(port, protocol)
                else:
                    actual = reference
                compare('stopping AOF invalidates active BACKUP', protocol, mode, reference, actual)
    print(json.dumps(dict(observations=observations, differences=differences,
                          reference_only=not bool(args.candidate))), flush=True)
    raise SystemExit(bool(differences))


if __name__ == '__main__':
    main()
