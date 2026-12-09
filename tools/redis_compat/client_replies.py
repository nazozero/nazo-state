"""Compare raw reply bytes, including suppression inside otherwise incomplete EXEC arrays."""
import argparse
from contextlib import ExitStack
import hashlib
import json
from pathlib import Path
import select
import tempfile
from matrix import reference
from streams import server
from wire import Connection


def frame(args):
    args = [x if isinstance(x, bytes) else str(x).encode() for x in args]
    return b'*%d\r\n' % len(args) + b''.join(b'$%d\r\n' % len(x) + x + b'\r\n' for x in args)


def cases():
    off, on, skip = (['CLIENT', 'REPLY', mode] for mode in ('OFF', 'ON', 'SKIP'))
    ping = ['PING']
    for label, requests in (
        ('off/on', [off, ping, on, ping]),
        ('skip', [skip, ping, ping]),
        ('skip/on', [skip, on, ping]),
        ('skip/skip', [skip, skip, ping, ping]),
        ('off/skip/on', [off, skip, on, ping]),
        ('off/reset', [off, ['RESET'], ping]),
        ('skip/reset', [skip, ['RESET'], ping]),
        ('wrong arity', [['CLIENT', 'REPLY'], ['CLIENT', 'REPLY', 'ON', 'extra']]),
        ('syntax errors', [['CLIENT', 'REPLY', 'invalid'], off, ['CLIENT', 'REPLY', 'invalid'], on]),
        ('skip errors', [skip, ['NOSUCHCOMMAND'], ping, skip, ['GET'], ping]),
        ('case insensitive', [['client', 'reply', 'sKiP'], ping, ping]),
        ('blocked off', [off, ['BLPOP', 'no-such-list', 0.01], on, ping]),
        ('blocked skip', [skip, ['BLPOP', 'no-such-list', 0.01], ping]),
        ('watch abort', [['WATCH', 'reply-key'], ['SET', 'reply-key', 1], ['MULTI'], off, ping, ['EXEC'], ping]),
        ('discard', [['MULTI'], off, ['DISCARD'], ping]),
        ('queue arity', [['MULTI'], ['CLIENT', 'REPLY'], ['EXEC'], ping]),
        ('off queue arity', [off, ['MULTI'], ['CLIENT', 'REPLY'], ['EXEC'], on, ping]),
        ('pubsub off', [off, ['SUBSCRIBE', 'replies-channel'], ['RESET'], ping]),
        ('pubsub skip', [skip, ['SUBSCRIBE', 'replies-channel'], ['RESET'], ping]),
        ('shard pubsub off', [off, ['SSUBSCRIBE', 'replies-shard'], ['RESET'], ping]),
        ('unsubscribe off', [off, ['UNSUBSCRIBE'], on, ping]),
    ):
        yield label, requests
    for body in ([off, ping, on, ping], [skip, ping, ping], [ping, off, ping],
                 [off, ['SET', 'reply-key', 2], ['GET', 'reply-key'], on, ['GET', 'reply-key']],
                 [skip, on, ping], [off, ['EVAL', 'return 17', 0], on, ['EVAL', 'return 18', 0]],
                 [skip, ['FLUSHDB'], ping]):
        yield 'EXEC reply transitions', [['MULTI'], *body, ['EXEC'], ping, ping]
        yield 'suppressed EXEC header', [off, ['MULTI'], *body, ['EXEC'], on, ping]
    large = b'x' * (128 * 1024)
    for command in (['GET', 'reply-large'], ['MGET', 'reply-large', 'reply-large', 'missing']):
        yield 'borrowed large reply off', [['SET', 'reply-large', large], off, command, on, ping]
        yield 'borrowed large reply skip', [['SET', 'reply-large', large], skip, command, ping]
    yield 'grouped writes off', [off, *[['SET', f'reply-batch:{i}', i] for i in range(40)], on, ['GET', 'reply-batch:39']]
    yield 'grouped writes skip', [skip, *[['SET', f'reply-batch:{i}', i] for i in range(40)], ['GET', 'reply-batch:39']]


def observe(port, protocol, requests, borrowed=False):
    client = Connection(port, protocol)
    marker = b'nazo-client-reply-end'
    suffix = b'$%d\r\n' % len(marker) + marker + b'\r\n'
    try:
        out = bytearray()
        if borrowed:
            # SET's reply is fully drained first. OFF/SKIP + GET/MGET then ends
            # a separate network turn, exercising the direct borrowed-write
            # path before ON/the marker is sent on the same socket.
            for chunk in (requests[:1], requests[1:3]):
                client.sock.sendall(b''.join(frame(command) for command in chunk))
                while select.select([client.sock], [], [], .03)[0]:
                    part = client.sock.recv(64 * 1024)
                    if not part:
                        raise EOFError('connection closed during a borrowed reply')
                    out.extend(part)
            requests = requests[3:]
        client.sock.sendall(b''.join(frame(command) for command in [*requests, ['RESET'], ['CLIENT', 'REPLY', 'ON'], ['ECHO', marker]]))
        while not out.endswith(suffix):
            part = client.sock.recv(64 * 1024)
            if not part:
                raise EOFError('connection closed before the reply marker')
            out.extend(part)
        return bytes(out)
    finally:
        client.close()


def receipt(raw):
    return dict(bytes=len(raw), sha256=hashlib.sha256(raw).hexdigest(), prefix_hex=raw[:4096].hex())


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--redis-server', required=True)
    parser.add_argument('--candidate', required=True)
    args = parser.parse_args()
    total = failed = 0
    for mode in (None, 'sync-group'):
        with ExitStack() as stack:
            directory = Path(stack.enter_context(tempfile.TemporaryDirectory()))
            left = stack.enter_context(reference(args, 'bare'))
            right = stack.enter_context(server(args.candidate, directory, mode))
            for protocol in (2, 3):
                for label, requests in cases():
                    expected = observe(left, protocol, requests, label.startswith('borrowed'))
                    actual = observe(right, protocol, requests, label.startswith('borrowed'))
                    total += 1
                    if expected != actual:
                        failed += 1
                        print(json.dumps(dict(case=label, mode=mode or 'memory', protocol=protocol,
                                              reference=receipt(expected), candidate=receipt(actual))), flush=True)
    print(json.dumps(dict(flows=total, differences=failed)))
    raise SystemExit(bool(failed))


if __name__ == '__main__':
    main()
