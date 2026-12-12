#!/usr/bin/env python3
"""SORT source discovery, indexed destinations and passive hash-field expiry."""
import argparse
from contextlib import ExitStack, contextmanager
import json
import pathlib
import socket
import tempfile
import time
from matrix import PROFILE_MODULES, running
from search_quality import info
from streams import server
from wire import Connection


@contextmanager
def reference(args):
    with tempfile.TemporaryDirectory() as tmp, socket.socket() as reservation:
        directory = pathlib.Path(tmp)
        reservation.bind(('127.0.0.1', 0))
        port = reservation.getsockname()[1]
        reservation.close()
        command = [args.redis_server, '--bind', '127.0.0.1', '--port', str(port),
                   '--save', '', '--enable-debug-command', 'yes']
        for module in PROFILE_MODULES:
            command.extend(['--loadmodule', str(args.modules / f'{module}.so')])
        with running(command, directory, port) as ready:
            yield ready


def main():
    p = argparse.ArgumentParser()
    p.add_argument('--candidate', required=True)
    p.add_argument('--redis-server', required=True)
    p.add_argument('--modules', type=pathlib.Path, required=True)
    p.add_argument('--reference-only', action='store_true')
    args = p.parse_args()
    failed = False
    for mode in (None, 'sync-group'):
        for protocol in (2, 3):
            with ExitStack() as stack:
                tmp = pathlib.Path(stack.enter_context(tempfile.TemporaryDirectory()))
                oracle = Connection(stack.enter_context(reference(args)), protocol)
                stack.callback(oracle.close)
                def exercise(actual, recovery=False):
                    def command(request, phase):
                        nonlocal failed
                        candidate = actual.request(*request) if actual else None
                        expected = oracle.request(*request)
                        equal = candidate == expected if actual else None
                        failed |= equal is False
                        print(json.dumps(dict(mode=mode or 'memory', protocol=protocol, phase=phase,
                                              request=request, candidate=candidate, reference=expected,
                                              equal=equal)), flush=True)
                        if request[0] == 'FT.CREATE' and expected == ['+', 'OK']:
                            deadline = time.monotonic() + 30
                            while info(oracle.request('FT.INFO', request[1]))['indexing'] != [':', '0']:
                                if time.monotonic() > deadline: raise TimeoutError('initial index scan')
                                time.sleep(.01)
                    def queries(phase):
                        for name in ('a', 'b'):
                            command(['FT.SEARCH', name, '*', 'NOCONTENT', 'SCORER', 'DOCSCORE'], phase)
                            command(['FT.SEARCH', name, f'@{name}:same', 'NOCONTENT', 'SCORER', 'DOCSCORE'], phase)
                    if recovery:
                        command(['HSET', 'd:1', 'a', 'same'], 'write-before-recovery-query')
                        queries('recovery')
                        return
                    command(['DEBUG', 'SET-ACTIVE-EXPIRE', 0], 'setup')
                    for name in ('a', 'b'):
                        command(['FT.CREATE', name, 'PREFIX', 1, 'd:', 'SCHEMA', name, 'TEXT'], 'setup')
                    command(['RPUSH', 'source', 3, 1, 2], 'setup')
                    def reset(phase):
                        command(['DEL', 'd:1', 'd:2', 'd:3'], phase)
                        for i in (1, 2, 3):
                            command(['HSET', f'd:{i}', 'a', 'same', 'b', 'same', 'n', i, 'u', 0], phase)
                    reset('direct')
                    for request in [
                        ['SORT', 'source', 'BY', 'd:*->n', 'STORE', 'd:2'],
                        ['HSET', 'd:2', 'a', 'same'], ['DEL', 'd:2'], ['HSET', 'd:2', 'a', 'same', 'b', 'same'],
                    ]:
                        command(request, 'direct')
                        queries('direct')
                    reset('exec')
                    for request in [['MULTI'], ['SORT', 'source', 'BY', 'd:*->n', 'STORE', 'd:1'],
                                    ['DEL', 'd:1'], ['HSET', 'd:1', 'u', 0], ['HSET', 'd:3', 'a', 'same'], ['EXEC']]:
                        command(request, 'exec')
                    queries('exec')
                    reset('script')
                    lua = ("local n=redis.call('SORT',KEYS[1],'BY','d:*->n','STORE',KEYS[2]);"
                           "redis.call('DEL',KEYS[2]);redis.call('HSET',KEYS[2],'a','same','b','same');return n")
                    command(['EVAL', lua, 2, 'source', 'd:3'], 'script')
                    queries('script')
                    for field in ('n', 'a', 'u'):
                        phase = 'passive-field-' + field
                        reset(phase)
                        command(['HPEXPIRE', 'd:2', 600, 'FIELDS', 1, field], phase)
                        time.sleep(.8)
                        command(['SORT', 'source', 'BY', 'd:*->n', 'GET', '#', 'GET', f'd:*->{field}'], phase)
                        queries(phase)
                        command(['HGETALL', 'd:2'], phase)
                        command(['HSET', 'd:2', 'a', 'same'], phase)
                        queries(phase)
                if args.reference_only:
                    exercise(None)
                    continue
                with server(args.candidate, tmp, mode, ['--enable-debug-command', 'yes']) as port:
                    actual = Connection(port, protocol)
                    try: exercise(actual)
                    finally: actual.close()
                if mode:
                    with server(args.candidate, tmp, mode, ['--enable-debug-command', 'yes']) as port:
                        actual = Connection(port, protocol)
                        try: exercise(actual, recovery=True)
                        finally: actual.close()
    raise SystemExit(int(failed))


if __name__ == '__main__': main()
