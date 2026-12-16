"""Compare SWAPDB/RESTORE-ASKING on real connections and after WAL recovery."""
import argparse
from concurrent.futures import ThreadPoolExecutor
from contextlib import closing
import hashlib
import json
from pathlib import Path
from tempfile import TemporaryDirectory
import time

from database_cases import PAYLOAD, cases, key, snapshot
from matrix import reference, settle_reference_index
from streams import server
from wire import Connection, recording


def blocked(control, identifier):
    deadline = time.monotonic() + 3
    while time.monotonic() < deadline:
        reply = control.request('CLIENT', 'LIST')
        assert reply[0] in ('$', '='), reply
        text = bytes.fromhex(reply[1])
        if reply[0] == '=':
            assert text.startswith(b'txt:'), reply
            text = text[4:]
        for line in text.decode().splitlines():
            fields = dict(word.split('=', 1) for word in line.split() if '=' in word)
            if fields.get('id') == identifier and 'b' in fields.get('flags', ''):
                return
        time.sleep(.002)
    raise TimeoutError('blocking command did not park')


def exchange(port, protocol):
    observations = []
    with closing(Connection(port, protocol)) as control, closing(Connection(port, protocol)) as watcher:
        def ask(*args, client=control, label='command'):
            reply = client.request(*args)
            observations.append((label, repr(args), reply))
            return reply

        for label, command in cases(protocol):
            ask(*command, label=label)

        watched = key(protocol, 'watched')
        for left, right, same_db, watch_db in (
                (None, None, False, 2), ('left', None, False, 2),
                (None, 'right', False, 2), ('same', 'same', False, 2),
                ('left', 'right', True, 2), ('left', 'right', False, 4)):
            for database, value in ((2, left), (3, right), (4, None)):
                ask('SELECT', database)
                ask('DEL', watched)
                if value is not None:
                    ask('SET', watched, value)
            ask('SELECT', watch_db, client=watcher)
            ask('WATCH', watched, client=watcher)
            # A connection's selected DB and its existing watch registrations
            # remain attached to the original logical namespaces.
            ask('SELECT', 4, client=watcher)
            ask('SWAPDB', 2, 2 if same_db else 3)
            ask('MULTI', client=watcher)
            ask('PING', client=watcher)
            ask('EXEC', client=watcher, label='swap watch result')

        ask('SELECT', 0)
        ask('SELECT', 0, client=watcher)
        target = key(protocol, 'restore-watch')
        for verb in ('RESTORE', 'RESTORE-ASKING'):
            for exists, ttl, payload, options in (
                    (False, 1, PAYLOAD, ('ABSTTL',)),
                    (True, 1, PAYLOAD, ('ABSTTL', 'REPLACE')),
                    (True, 0, b'bad', ('REPLACE',)),
                    (True, 'bad', b'bad', ()),
                    (True, 0, PAYLOAD, ('REPLACE',)),
                    (False, 0, PAYLOAD, ())):
                ask('DEL', target)
                if exists:
                    ask('SET', target, 'new')
                ask('WATCH', target, client=watcher)
                ask(verb, target, ttl, payload, *options)
                ask('MULTI', client=watcher)
                ask('PING', client=watcher)
                ask('EXEC', client=watcher, label='restore watch result')

        with ThreadPoolExecutor(max_workers=1) as pool:
            for kind in ('list', 'zset', 'read', 'group', 'group-deleted',
                         'group-type', 'list-wrong-type', 'transaction-final-state'):
                target = key(protocol, 'blocked-' + kind)
                for database in (2, 3):
                    ask('SELECT', database)
                    ask('DEL', target)
                ask('SELECT', 2)
                if kind.startswith('group'):
                    ask('XGROUP', 'CREATE', target, 'g', 0, 'MKSTREAM')
                ask('SELECT', 3)
                if kind in ('list', 'transaction-final-state'):
                    ask('RPUSH', target, 'from-other-db')
                elif kind == 'zset':
                    ask('ZADD', target, 1, 'from-other-db')
                elif kind in ('read', 'group'):
                    ask('XADD', target, '1-0', 'f', 'from-other-db')
                    if kind == 'group':
                        ask('XGROUP', 'CREATE', target, 'g', 0)
                elif kind in ('group-type', 'list-wrong-type'):
                    ask('SET', target, 'wrong-type')
                with closing(Connection(port, protocol)) as sleeper:
                    sleeper.request('SELECT', 2)
                    identifier = sleeper.request('CLIENT', 'ID')[1]
                    if kind in ('list', 'list-wrong-type', 'transaction-final-state'):
                        command = ('BLPOP', target, 2)
                    elif kind == 'zset':
                        command = ('BZPOPMIN', target, 2)
                    elif kind == 'read':
                        command = ('XREAD', 'BLOCK', 2000, 'STREAMS', target, 0)
                    else:
                        command = ('XREADGROUP', 'GROUP', 'g', 'consumer', 'BLOCK', 2000,
                                   'STREAMS', target, '>')
                    result = pool.submit(sleeper.request, *command)
                    blocked(control, identifier)
                    if kind == 'transaction-final-state':
                        ask('SELECT', 2)
                        ask('MULTI')
                        ask('SWAPDB', 2, 3)
                        ask('DEL', target)
                        ask('EXEC')
                    else:
                        ask('SWAPDB', 2, 3)
                    if kind in ('list-wrong-type', 'transaction-final-state'):
                        ask('SELECT', 2)
                        ask('DEL', target)
                        ask('RPUSH', target, 'after-atomic-swap')
                    observations.append(('blocked ' + kind, repr(command), result.result(3)))
        ask('SELECT', 0)
    return observations


def observe_snapshot(port, protocol):
    observations = []
    with closing(Connection(port, protocol)) as connection:
        for database in (2, 3):
            assert connection.request('SELECT', database) == ['+', 'OK']
            for request in snapshot(protocol):
                observations.append((database, repr(request), connection.request(*request)))
    return observations


def search_exchange(port, protocol):
    """Retain module-specific differences separately; do not erase ghost IDs."""
    observations = []
    with closing(Connection(port, protocol)) as connection:
        prefix = f'swap-search{protocol}/'
        index = prefix + 'idx'
        def ask(*args):
            result = connection.request(*args)
            observations.append((repr(args), result))
            return result
        ask('SELECT', 0)
        ask('FT.DROPINDEX', index)
        for database, document in ((0, 'left'), (1, 'right')):
            ask('SELECT', database)
            ask('DEL', prefix + 'left', prefix + 'right')
            ask('HSET', prefix + document, 'title', document)
        ask('SELECT', 0)
        create = ('FT.CREATE', index, 'ON', 'HASH', 'PREFIX', 1, prefix,
                  'SCHEMA', 'title', 'TEXT')
        settle_reference_index(connection, create, ask(*create))
        ask('FT.SEARCH', index, '*', 'NOCONTENT')
        ask('SWAPDB', 0, 1)
        # SWAPDB also starts the module's reindex scan. Await its actual state,
        # not a guessed delay. A ghost posting can still remain after indexing=0.
        settle_reference_index(connection, ('FT.CREATE', index), ['+', 'OK'])
        for query in ('*', 'left', 'right'):
            ask('FT.SEARCH', index, query, 'NOCONTENT')
            ask('FT.SEARCH', index, query)
        ask('SWAPDB', 0, 1)
        settle_reference_index(connection, ('FT.CREATE', index), ['+', 'OK'])
        ask('FT.SEARCH', index, '*', 'NOCONTENT')
        ask('FT.DROPINDEX', index)
    return observations


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ('redis-server', 'nazo-server', 'modules'):
        parser.add_argument('--' + name, required=True, type=lambda value: Path(value).resolve())
    parser.add_argument('--output', type=Path)
    parser.add_argument('--search', action='store_true', help='also retain the Search SWAPDB ghost-posting contract')
    args = parser.parse_args()
    failures, totals = [], []
    trace = args.output.open('w') if args.output else None

    def compare(scope, expected, actual):
        count = len(failures)
        for index, (left, right) in enumerate(zip(expected, actual, strict=True)):
            if left != right:
                failures.append({'scope': scope, 'index': index, 'reference': left, 'candidate': right})
        totals.append({'scope': scope, 'checks': len(expected), 'differences': len(failures) - count})
        print(json.dumps(totals[-1]), flush=True)

    def run_recorded(role, scope, action):
        with recording() as raw:
            result = action()
        if trace:
            for row in raw:
                trace.write(json.dumps({'role': role, 'scope': scope, **row}) + '\n')
            trace.flush()
        return result

    try:
        for mode in (None, 'write-group', 'sync-group'):
            with reference(args, 'distribution') as reference_port, TemporaryDirectory() as directory:
                directory = Path(directory)
                with server(args.nazo_server, directory, mode) as port:
                    for protocol in (2, 3):
                        scope = f'{mode or "memory"}/RESP{protocol}'
                        expected = run_recorded('reference', scope, lambda: exchange(reference_port, protocol))
                        actual = run_recorded('candidate', scope, lambda: exchange(port, protocol))
                        compare(scope, expected, actual)
                        if args.search:
                            compare(scope + '/search', search_exchange(reference_port, protocol),
                                    search_exchange(port, protocol))
                if mode:
                    with server(args.nazo_server, directory, mode) as port:
                        for protocol in (2, 3):
                            compare(f'{mode}/RESP{protocol}/reopen', observe_snapshot(reference_port, protocol),
                                    observe_snapshot(port, protocol))
    finally:
        if trace:
            trace.close()
    for failure in failures:
        print(json.dumps(failure))
    print(json.dumps({'candidate_sha256': hashlib.sha256(args.nazo_server.read_bytes()).hexdigest(),
                      'checks': sum(row['checks'] for row in totals), 'differences': len(failures)}))
    raise SystemExit(bool(failures))


if __name__ == '__main__':
    main()
