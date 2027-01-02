"""Prepared hash layouts across connections, transactions and Sync recovery."""
import argparse
from contextlib import closing
import json
from pathlib import Path
from tempfile import TemporaryDirectory

from hash_expiry import FUTURE
from servers import reference, server
from wire import Connection


def exchange(port, version):
    rows = []
    key = f'import{version}/hash'
    with closing(Connection(port, version)) as c, closing(Connection(port, version)) as other:
        def ask(*args, client=c):
            value = client.request(*args)
            rows.append((repr(args), value))
            return value

        for request in [('HIMPORT',), ('HIMPORT', 'HELP'), ('HIMPORT', 'unknown')]:
            ask(*request)
        for request in [('HIMPORT', 'PREPARE', 'schema', 'f'),
                        ('HIMPORT', 'SET', key, 'schema', 'value'),
                        ('HIMPORT', 'DISCARD', 'schema'), ('HIMPORT', 'DISCARDALL')]:
            for length in range(2, len(request)):
                ask(*request[:length])
            if request[1] in ('DISCARD', 'DISCARDALL'):
                ask(*request, 'extra')
        ask('HIMPORT', 'PREPARE', 'schema', 'b', 'a', 'longer', b'\0', b'')
        ask('HIMPORT', 'SET', key, 'schema', 2, 1, 3, b'\xff\0', b'')
        ask('HMGET', key, 'a', 'b', 'longer', b'\0', b'', 'missing')
        ask('HLEN', key)
        ask('TYPE', key)
        ask('HIMPORT', 'SET', key, 'schema', 1)
        ask('HIMPORT', 'SET', key, 'schema', 1, 2, 3, 4, 5, 6)
        ask('HIMPORT', 'PREPARE', 'schema', 'duplicate', 'duplicate')
        ask('HIMPORT', 'SET', key, 'schema', 4, 3, 2, 1, 0)
        ask('HMGET', key, 'a', 'b', 'longer', b'\0', b'')
        ask('HIMPORT', 'SET', key + '/other', 'schema', 1, client=other)
        ask('HIMPORT', 'PREPARE', 'schema', 'single', client=other)
        ask('HIMPORT', 'SET', key + '/other', 'schema', 'v', client=other)
        ask('HGET', key + '/other', 'single')
        ask('HIMPORT', 'DISCARD', 'schema', client=other)
        ask('HIMPORT', 'DISCARD', 'schema', client=other)
        ask('HIMPORT', 'PREPARE', 'schema', 'x', 'y')
        ask('PEXPIREAT', key, FUTURE)
        ask('HPEXPIREAT', key, FUTURE, 'FIELDS', 1, 'a')
        ask('HIMPORT', 'SET', key, 'schema', 'left', 'right')
        ask('PEXPIRETIME', key)
        ask('HPEXPIRETIME', key, 'FIELDS', 3, 'a', 'x', 'y')
        ask('HMGET', key, 'a', 'b', 'x', 'y')
        ask('SET', key + '/wrong', 'string')
        ask('HIMPORT', 'SET', key + '/wrong', 'missing', 1)
        ask('HIMPORT', 'SET', key + '/missing', 'missing', 1)
        ask('WATCH', key, client=other)
        ask('HIMPORT', 'PREPARE', 'extra', 'z')
        ask('MULTI', client=other)
        ask('PING', client=other)
        ask('EXEC', client=other)
        ask('WATCH', key, client=other)
        ask('HIMPORT', 'SET', key, 'schema', 'left', 'right')
        ask('MULTI', client=other)
        ask('PING', client=other)
        ask('EXEC', client=other)
        ask('SELECT', 7)
        ask('HIMPORT', 'SET', key, 'schema', 'seven', 'database')
        ask('HMGET', key, 'x', 'y')
        ask('SELECT', 0)
        ask('HMGET', key, 'x', 'y')
        ask('MULTI')
        ask('HIMPORT', 'PREPARE', 'transaction', 'txfield')
        ask('HIMPORT', 'SET', key + '/tx', 'transaction', 'txvalue')
        ask('HGET', key + '/tx', 'txfield')
        ask('EXEC')
        ask('HIMPORT', 'SET', key + '/after', 'transaction', 'after')
        ask('MULTI')
        ask('HIMPORT', 'PREPARE', 'discarded', 'field')
        ask('DISCARD')
        ask('HIMPORT', 'SET', key + '/discarded', 'discarded', 'value')
        ask('WATCH', key)
        ask('HSET', key, 'x', 'watched', client=other)
        ask('MULTI')
        ask('HIMPORT', 'PREPARE', 'aborted', 'field')
        ask('EXEC')
        ask('HIMPORT', 'SET', key + '/aborted', 'aborted', 'value')
        ask('MULTI')
        ask('HIMPORT', 'SET', key)
        ask('EXEC')
        ask('HIMPORT', 'PREPARE', '', '')
        ask('HIMPORT', 'SET', key + '/empty', '', '')
        ask('HGET', key + '/empty', '')
        fields = [f'field-{index}' for index in range(96)]
        ask('HIMPORT', 'PREPARE', 'large', *fields)
        ask('HIMPORT', 'SET', key + '/large', 'large', *fields)
        ask('HMGET', key + '/large', *fields)
        ask('HIMPORT', 'DISCARDALL')
        ask('HIMPORT', 'DISCARDALL')
        ask('HGET', key + '/large', fields[-1])
        ask('HIMPORT', 'PREPARE', 'reset', 'f')
        ask('CLIENT', 'SETNAME', 'import-test')
        ask('SELECT', 7)
        ask('MULTI')
        ask('HIMPORT', 'SET', key + '/reset', 'reset', 'discarded')
        ask('RESET')
        ask('EXEC')
        ask('CLIENT', 'GETNAME')
        ask('HIMPORT', 'SET', key + '/reset', 'reset', 'value')
        ask('HMGET', key, 'x', 'y')
    return rows


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ('redis-server', 'nazo-server'):
        parser.add_argument('--' + name, required=True, type=lambda p: Path(p).resolve())
    args = parser.parse_args()
    failures = []
    with reference(args, 'bare', debug=True) as reference_port, TemporaryDirectory() as directory:
        directory = Path(directory)
        with server(args.nazo_server, directory, 'sync') as port:
            for version in (2, 3):
                expected, actual = exchange(reference_port, version), exchange(port, version)
                for left, right in zip(expected, actual, strict=True):
                    if left != right:
                        failures.append([version, left, right])
                print(json.dumps({'resp': version, 'checks': len(expected), 'differences': sum(row[0] == version for row in failures)}), flush=True)
        with server(args.nazo_server, directory, 'sync') as port:
            reopened = 0
            for version in (2, 3):
                with closing(Connection(reference_port, version)) as reference_client, closing(Connection(port, version)) as client:
                    key = f'import{version}/hash'
                    for cmd in [('HMGET', key, 'x', 'y'), ('HGET', key + '/function', 'f'),
                                ('HGET', key + '/large', 'field-95'), ('HGET', key + '/empty', ''),
                                ('PEXPIRETIME', key), ('HLEN', key + '/large')]:
                        expected, actual = reference_client.request(*cmd), client.request(*cmd)
                        reopened += 1
                        if expected != actual: failures.append(['reopen', cmd, expected, actual])
    print(json.dumps({'sync_reopen_checks': reopened, 'differences': len(failures)}))
    for failure in failures: print(json.dumps(failure))
    raise SystemExit(bool(failures))


if __name__ == '__main__':
    main()
