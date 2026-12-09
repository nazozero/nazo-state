"""Socket ownership, buffered commands and notifications across Lua worker turns."""
import argparse
from concurrent.futures import ThreadPoolExecutor
from contextlib import ExitStack, closing
import json
from pathlib import Path
from tempfile import TemporaryDirectory

from client_replies import frame, observe, receipt
from hash_expiry import reference
from lua_busy import delay
from streams import server
from wire import Connection


def cases():
    yield 'alternating script and ordinary buffered requests', [
        ('EVAL', 'return 11', 0), ('ECHO', b'after\x00script'),
        ('EVAL', 'return 12', 0), ('PING',)]
    yield 'script reply suppression and later output', [
        ('CLIENT', 'REPLY', 'OFF'), ('EVAL', 'return 13', 0),
        ('CLIENT', 'REPLY', 'ON'), ('EVAL', 'return 14', 0),
        ('CLIENT', 'REPLY', 'SKIP'), ('EVAL', 'return 15', 0), ('PING',)]
    yield 'worker transaction creates subscription', [
        ('MULTI',), ('EVAL', 'return 16', 0), ('PSUBSCRIBE', 'worker-*'),
        ('EXEC',), ('PUBLISH', 'worker-channel', 'queued-after-exec'), ('RESET',), ('PING',)]
    yield 'large script result and subsequent pipeline', [
        ('EVAL', "return string.rep('x',262144)", 0), ('ECHO', 'after-large'),
        ('EVAL', 'return 17', 0)]
    yield 'script compilation failure releases ownership', [
        ('EVAL', 'local = wrong', 0), ('EVAL', 'return 18', 0), ('PING',)]
    yield 'script runtime failure releases ownership', [
        ('EVAL', "error('worker expected error')", 0), ('EVAL', 'return 19', 0), ('PING',)]


def notifications(port, protocol):
    with closing(Connection(port, protocol)) as owner, closing(Connection(port, protocol)) as other:
        marker = b'worker-subscription-ready'
        suffix = b'$%d\r\n' % len(marker) + marker + b'\r\n'
        owner.sock.sendall(b''.join(frame(args) for args in [
            ('MULTI',), ('EVAL', 'return 20', 0), ('PSUBSCRIBE', 'worker-live-*'),
            ('EXEC',), ('PING', marker)]))
        raw = bytearray()
        while not raw.endswith(suffix):
            part = owner.sock.recv(65536)
            if not part:
                raise EOFError('worker did not return the subscribed connection')
            raw.extend(part)
        published = other.request('PUBLISH', 'worker-live-channel', b'after-worker\x00\xff')
        message = owner.read()
        reset = owner.request('RESET')
        later = owner.request('EVAL', 'return 21', 0)
        return [receipt(raw), published, message, reset, later]


def inline(port, protocol):
    with closing(Connection(port, protocol)) as client:
        client.sock.sendall(b'EVAL "return 22" 0\r\nPING\r\nEVAL "return 23" 0\r\n')
        return [client.read() for _ in range(3)]


def queued_scripts(port, protocol):
    with ExitStack() as stack:
        control = stack.enter_context(closing(Connection(port, protocol)))
        assert control.request('CONFIG', 'SET', 'lua-time-limit', 0) == ['+', 'OK']
        peers = [stack.enter_context(closing(Connection(port, protocol))) for _ in range(3)]
        pool = stack.enter_context(ThreadPoolExecutor(max_workers=3))
        futures = [pool.submit(peer.request, 'EVAL', delay(.035) + f'return {i}', 0)
                   for i, peer in enumerate(peers)]
        result = [future.result(timeout=4) for future in futures]
        assert control.request('CONFIG', 'SET', 'lua-time-limit', 5000) == ['+', 'OK']
        return result


def flow(port, protocol):
    return [[label, receipt(observe(port, protocol, requests))] for label, requests in cases()] + [
        ['cross-reactor pubsub notification', notifications(port, protocol)],
        ['inline commands retain their decoder state', inline(port, protocol)],
        ['waiting script clients get their own responses', queued_scripts(port, protocol)],
    ]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--redis-server', required=True, type=lambda value: Path(value).resolve())
    parser.add_argument('--nazo-server', required=True, type=lambda value: Path(value).resolve())
    args = parser.parse_args()
    checks = differences = 0
    with reference(args) as port:
        expected = {protocol: flow(port, protocol) for protocol in (2, 3)}
    for mode in (None, 'sync-group'):
        with TemporaryDirectory() as directory, server(args.nazo_server, Path(directory), mode) as port:
            for protocol in (2, 3):
                actual = flow(port, protocol)
                for left, right in zip(expected[protocol], actual):
                    checks += 1
                    differences += left != right
                    print(json.dumps(dict(mode=mode or 'memory', protocol=protocol,
                                          reference=left, candidate=right, equal=left == right)), flush=True)
    print(json.dumps(dict(worker_flows=checks, differences=differences)), flush=True)
    assert differences == 0


if __name__ == '__main__':
    main()
