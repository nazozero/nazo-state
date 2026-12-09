#!/usr/bin/env python3
"""Observe live connection control with separate real TCP clients."""
import argparse
from concurrent.futures import ThreadPoolExecutor
from contextlib import ExitStack
import json
from pathlib import Path
import time

from acl_cases import launch
from topology import wait_for
from wire import Connection


def info(reply, protocol=2):
    assert reply[0] == ('=' if protocol == 3 else '$'), reply
    payload = bytes.fromhex(reply[1])
    if protocol == 3:
        assert payload.startswith(b'txt:'), reply
        payload = payload[4:]
    assert payload.endswith(b'\n'), reply
    return dict(piece.split('=', 1) for piece in payload.decode().strip().split())


def run_at(port, protocol):
    admin = Connection(port, protocol)
    other = Connection(port, protocol)
    seen = []
    def call(connection, *args):
        result = connection.request(*args)
        seen.append(result)
        return result
    try:
        identity = int(other.request('CLIENT', 'ID')[1])
        for args in [('CLIENT', 'SETNAME', 'connection-test'), ('CLIENT', 'GETNAME'),
                     ('CLIENT', 'SETINFO', 'LIB-NAME', 'real-client'), ('CLIENT', 'SETINFO', 'LIB-VER', '1.2'),
                     ('SELECT', 3), ('CLIENT', 'NO-EVICT', 'ON')]:
            call(other, *args)
        fields = info(other.request('CLIENT', 'INFO'), protocol)
        for name, value in [('id', str(identity)), ('name', 'connection-test'), ('db', '3'), ('user', 'default'),
                            ('resp', str(protocol)), ('lib-name', 'real-client'), ('lib-ver', '1.2')]:
            assert fields[name] == value, (name, fields)
        assert 'e' in fields['flags']
        listed = info(admin.request('CLIENT', 'LIST', 'ID', identity), protocol)
        assert listed['id'] == str(identity) and listed['name'] == 'connection-test'
        call(other, 'RESET')
        fields = info(other.request('CLIENT', 'INFO'))
        assert fields['id'] == str(identity) and fields['db'] == '0' and fields['name'] == ''
        assert fields['resp'] == '2' and fields['lib-name'] == 'real-client' and fields['lib-ver'] == '1.2'
        for args in [('CLIENT', 'UNBLOCK', identity), ('CLIENT', 'UNBLOCK', -1),
                     ('CLIENT', 'UNBLOCK', 'bad'), ('CLIENT', 'UNBLOCK', identity, 'bad')]:
            call(admin, *args)
        with ThreadPoolExecutor(max_workers=1) as executor:
            for command in [('BLPOP', 'missing', 0), ('BRPOPLPUSH', 'missing', 'destination', 0),
                            ('XREAD', 'BLOCK', 0, 'STREAMS', 'missing-stream', '$')]:
                for mode in ['TIMEOUT', 'ERROR']:
                    waiting = executor.submit(other.request, *command)
                    wait_for(lambda: 'b' in info(admin.request('CLIENT', 'LIST', 'ID', identity), protocol)['flags'])
                    call(admin, 'CLIENT', 'UNBLOCK', identity, mode)
                    seen.append(waiting.result(timeout=3))
                    call(other, 'PING')
        call(admin, 'CLIENT', 'KILL', 'ID', -1)
        call(admin, 'CLIENT', 'KILL', 'ID', identity)
        try:
            other.request('PING')
        except (EOFError, OSError):
            pass
        else:
            raise AssertionError('CLIENT KILL left the client active')
        current = int(admin.request('CLIENT', 'ID')[1])
        call(admin, 'CLIENT', 'KILL', 'ID', current)
        call(admin, 'PING')
        call(admin, 'CLIENT', 'KILL', 'ID', current, 'SKIPME', 'NO')
        try:
            admin.request('PING')
        except (EOFError, OSError):
            pass
        else:
            raise AssertionError('CLIENT KILL SKIPME NO left the client active')
        return seen
    finally:
        other.close()
        admin.close()


def run(candidate, reference):
    results = []
    for protocol in (2, 3):
        with ExitStack() as stack:
            expected = run_at(launch(stack, reference, False), protocol)
            actual = run_at(launch(stack, candidate, True), protocol)
            differences = [(i, a, b) for i, (a, b) in enumerate(zip(actual, expected)) if a != b]
            assert not differences, differences
            assert len(actual) == len(expected)
            results.append({'protocol': protocol, 'observations': len(actual)})
    return {'connections': results, 'live_names_protocol_database_and_library': True,
            'reset_preserves_client_identity_and_library': True,
            'list_filtered_by_real_id': True, 'unblock_timeout_and_error': True,
            'kill_and_self_kill_close_actual_sockets': True}


if __name__ == '__main__':
    parser = argparse.ArgumentParser()
    parser.add_argument('--candidate', type=Path, required=True)
    parser.add_argument('--reference', type=Path, required=True)
    args = parser.parse_args()
    print(json.dumps(run(args.candidate.resolve(), args.reference.resolve()), indent=2))
