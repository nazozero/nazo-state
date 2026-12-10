#!/usr/bin/env python3
"""Indexed business lookups reclaim expired sources once in every command scope."""
import argparse
from contextlib import contextmanager
import json
from pathlib import Path
import socket
from tempfile import TemporaryDirectory

from matrix import PROFILE_MODULES, running
from streams import server
from tracking_expiry import KEY, suite
from wire import recording


@contextmanager
def reference(args):
    with TemporaryDirectory() as directory, socket.socket() as reservation:
        directory = Path(directory)
        reservation.bind(('127.0.0.1', 0))
        port = reservation.getsockname()[1]
        reservation.close()
        command = [args.redis_server, '--bind', '127.0.0.1', '--port', str(port),
                   '--save', '', '--enable-debug-command', 'yes',
                   '--logfile', str(directory / 'server.log')]
        for module in PROFILE_MODULES:
            command += ['--loadmodule', args.modules / f'{module}.so']
        with running(command, directory, port) as ready:
            yield ready


def run(port, version):
    commands = [('HDEL', KEY, 'f'), ('LPUSHX', KEY, 'v'),
                ('PERSIST', KEY), ('SET', KEY, 'new', 'XX')]
    cases = [(scope, command) for command in commands
             for scope in ('direct', 'exec', 'lua', 'exec-lua')]
    return suite(port, version, setup=[('FT.CREATE', 'i', 'PREFIX', 1,
        'tracking:', 'SCHEMA', 'f', 'TEXT')], test_cases=cases)


def recorded(port, version, output, **context):
    with recording() as raw:
        try:
            return run(port, version), raw
        except Exception as error:
            output.write(json.dumps(dict(**context, resp=version, error=repr(error), raw=raw)) + '\n')
            output.flush()
            raise


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--redis-server', required=True)
    parser.add_argument('--modules', required=True, type=Path)
    parser.add_argument('--candidate')
    parser.add_argument('--output', required=True, type=Path)
    args = parser.parse_args()
    expected = {}
    total = failed = 0
    with args.output.open('w') as output:
        with reference(args) as port:
            for version in (2, 3):
                expected[version], raw = recorded(port, version, output, reference=True)
                output.write(json.dumps(dict(reference=True, resp=version,
                    raw=raw, observations=expected[version])) + '\n')
                output.flush()
        if args.candidate:
            for mode in (None, 'write-group', 'sync-group'):
                with TemporaryDirectory() as directory, server(
                        args.candidate, Path(directory), mode,
                        ['--enable-debug-command', 'yes']) as port:
                    for version in (2, 3):
                        actual, raw = recorded(port, version, output, mode=mode or 'memory')
                        output.write(json.dumps(dict(mode=mode or 'memory',
                            resp=version, raw=raw)) + '\n')
                        for want, got in zip(expected[version], actual, strict=True):
                            equal = want == got
                            total += 1
                            failed += not equal
                            output.write(json.dumps(dict(mode=mode or 'memory', resp=version,
                                expected=want, actual=got, equal=equal)) + '\n')
                        output.flush()
    print(json.dumps(dict(summary=True, observations=total or sum(map(len, expected.values())),
                          differences=failed)), flush=True)
    raise SystemExit(bool(failed))


if __name__ == '__main__':
    main()
