"""Cold key expiration publishes once at the actual business lookup in each scope."""
import argparse
from contextlib import ExitStack, closing
from copy import deepcopy
import json
from pathlib import Path
import sys
from tempfile import TemporaryDirectory
import time

from client_replies import frame
from client_tracking import barrier
from hash_expiry import reference
from streams import server
from wire import Connection, recording


KEY = 'tracking:expired'


def cases():
    commands = [
        ('GET', KEY), ('MGET', KEY, 'missing'), ('EXISTS', KEY),
        ('TYPE', KEY), ('TTL', KEY), ('STRLEN', KEY), ('GETBIT', KEY, 0),
        ('BITFIELD_RO', KEY, 'GET', 'u8', 0), ('LLEN', KEY), ('HGET', KEY, 'f'),
        ('SMEMBERS', KEY), ('ZRANGE', KEY, 0, -1), ('XRANGE', KEY, '-', '+'),
        ('GETDEL', KEY), ('GETEX', KEY, 'PERSIST'), ('DEL', KEY), ('UNLINK', KEY),
        ('SET', KEY, 'new', 'XX'), ('SET', KEY, 'new', 'NX'),
        ('PERSIST', KEY), ('EXPIRE', KEY, 60), ('LPUSHX', KEY, 'x'),
        ('LPOP', KEY), ('HDEL', KEY, 'f'), ('SREM', KEY, 'x'), ('ZREM', KEY, 'x'),
        ('LTRIM', KEY, 0, -1), ('SETRANGE', KEY, 0, ''),
    ]
    readonly = {'GET', 'MGET', 'EXISTS', 'TYPE', 'TTL', 'STRLEN', 'GETBIT',
                'BITFIELD_RO', 'LLEN', 'HGET', 'SMEMBERS', 'ZRANGE', 'XRANGE'}
    for command in commands:
        for scope in ('direct', 'exec', 'lua', 'exec-lua'):
            yield scope, command
        if command[0] in readonly:
            yield 'lua-ro', command
    for scope in ('discard', 'script-unused', 'watch-only', 'wrong-arity', 'syntax'):
        yield scope, ('GET', KEY)


def suite(port, version, *, setup=(), test_cases=None, emit=None):
    rows = []
    for scope, command in cases() if test_cases is None else test_cases:
        with ExitStack() as connections:
            pending = []
            label = [scope, list(command)]

            def request(client, *args):
                pushes = []
                observed = None
                if client.observations is not None:
                    observed = dict(port=client.port,
                        request_hex=[(a if isinstance(a, bytes) else str(a).encode()).hex() for a in args])
                    client.observations.append(observed)
                try:
                    client.sock.sendall(frame(args))
                    while True:
                        result = client.read()
                        if result[0] != '>':
                            if observed is not None:
                                observed.update(response=deepcopy(result), pushes=deepcopy(pushes))
                            return result
                        pushes.append(result)
                        pending.append(result)
                except (OSError, EOFError, ValueError) as error:
                    if observed is not None:
                        observed.update(transport_error=type(error).__name__, pushes=deepcopy(pushes))
                    raise

            # A synchronous commit can outlast the seed TTL before the separate
            # tracking reader sees it. Only restart this preparation, never the
            # command under test or either of its publication observations.
            for ttl in (100, 500, 2000):
                reader = connections.enter_context(closing(Connection(port, 3)))
                writer = connections.enter_context(closing(Connection(port, version)))
                assert request(writer, 'FLUSHALL') == ['+', 'OK']
                for command_setup in setup:
                    assert request(writer, *command_setup) == ['+', 'OK']
                assert request(writer, 'DEBUG', 'SET-ACTIVE-EXPIRE', 0) == ['+', 'OK']
                assert request(reader, 'CLIENT', 'TRACKING', 'ON') == ['+', 'OK']
                start = time.monotonic_ns()
                assert request(writer, 'SET', KEY, 'v', 'PX', ttl) == ['+', 'OK']
                seed = request(reader, 'GET', KEY)
                elapsed = time.monotonic_ns() - start
                if seed == ['$', b'v'.hex()]:
                    break
                details = dict(case=label, resp=version, ttl_ms=ttl, elapsed_ns=elapsed,
                               seed=seed, pushes=list(pending))
                # Millisecond expiration clocks can round down by less than 1 ms.
                if seed != ['_', ''] or pending or elapsed < (ttl - 1) * 1_000_000:
                    raise AssertionError(details)
                print(json.dumps(dict(expired_setup=details)), file=sys.stderr, flush=True)
                if reader.observations is not None:
                    reader.observations[-1]['expired_setup'] = details
                connections.close()
            else:
                raise AssertionError('seed expired before tracking registration on every attempt')
            time.sleep(ttl / 1000 + .03)
            reply = []
            if scope in ('exec', 'exec-lua', 'discard'):
                reply.append(request(writer, 'MULTI'))
            if scope in ('direct', 'exec', 'discard'):
                reply.append(request(writer, *command))
            elif scope in ('lua', 'lua-ro', 'exec-lua'):
                reply.append(request(writer, 'EVAL_RO' if scope == 'lua-ro' else 'EVAL',
                                     'return redis.pcall(unpack(ARGV))', 1, KEY, *command))
            elif scope == 'script-unused':
                reply.append(request(writer, 'EVAL', 'return 7', 1, KEY))
            elif scope == 'watch-only':
                reply.append(request(writer, 'WATCH', KEY))
            elif scope == 'wrong-arity':
                reply.append(request(writer, 'GET', KEY, 'extra'))
            elif scope == 'syntax':
                reply.append(request(writer, 'SET', KEY, 'x', 'invalid-option'))
            if scope in ('exec', 'exec-lua', 'discard'):
                reply.append(request(writer, 'DISCARD' if scope == 'discard' else 'EXEC'))
            rows.append([label, 'reply', reply])
            rows.append([label, 'expiry publication', pending + barrier(reader)])
            rows.append([label, 'next write', request(writer, 'SET', KEY, 'after')])
            rows.append([label, 'remaining registration', barrier(reader)])
            if emit is not None:
                emit(rows[-4:])
    return rows


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--redis-server', required=True)
    parser.add_argument('--nazo-server', required=True)
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    expected = {}
    with reference(args) as port:
        for version in (2, 3):
            expected[version] = suite(port, version)
    total = failed = 0
    with args.output.open('w') as output:
        for mode in (None, 'write-group', 'sync-group'):
            with TemporaryDirectory() as directory, server(
                    args.nazo_server, Path(directory), mode,
                    ['--enable-debug-command', 'yes']) as port:
                for version in (2, 3):
                    position = 0
                    with recording() as transcript:
                        def emit(actual):
                            nonlocal position, total, failed
                            before = expected[version][position:position + len(actual)]
                            if any('expired_setup' in row for row in transcript):
                                output.write(json.dumps(dict(mode=mode or 'memory', resp=version,
                                    setup_retry=actual[0][0], request_trace=transcript)) + '\n')
                            for want, got in zip(before, actual, strict=True):
                                equal = want == got
                                total += 1
                                failed += not equal
                                output.write(json.dumps(dict(mode=mode or 'memory', resp=version,
                                    expected=want, actual=got, equal=equal)) + '\n')
                            position += len(actual)
                            output.flush()
                            transcript.clear()
                        try:
                            suite(port, version, emit=emit)
                            assert position == len(expected[version])
                        except Exception as error:
                            case = expected[version][position][0] if position < len(expected[version]) else None
                            output.write(json.dumps(dict(mode=mode or 'memory', resp=version,
                                case=case, error=repr(error), request_trace=transcript)) + '\n')
                            output.flush()
                            raise
    print(json.dumps(dict(observations=total, differences=failed)), flush=True)
    raise SystemExit(bool(failed))


if __name__ == '__main__':
    main()
