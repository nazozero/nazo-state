#!/usr/bin/env python3
"""Delay actual Redis replication frames past a predecessor's deadline."""
import argparse
from contextlib import ExitStack, closing
import io
import json
from pathlib import Path
import socket
import threading
import time
from tempfile import TemporaryDirectory

from hash_expiry import reference
from replication_offsets import eventually, info
from streams import server
from wire import Connection, recording


class Delay:
    def __init__(self, upstream):
        self.listener = socket.socket()
        self.listener.bind(('127.0.0.1', 0))
        self.listener.listen(1)
        self.port = self.listener.getsockname()[1]
        self.upstream = upstream
        self.lock = threading.Lock()
        self.held = False
        self.buffer = bytearray()
        self.closed = False
        self.sockets = []
        self.failure = None
        self.thread = threading.Thread(target=self.accept, daemon=True)
        self.thread.start()

    def accept(self):
        try:
            peer, _ = self.listener.accept()
            upstream = socket.create_connection(('127.0.0.1', self.upstream), timeout=4)
            self.sockets = [peer, upstream]
            threading.Thread(target=self.pump, args=(peer, upstream, False), daemon=True).start()
            self.pump(upstream, peer, True)
        except OSError as error:
            if not self.closed:
                self.failure = repr(error)

    def pump(self, source, destination, downstream):
        try:
            source.settimeout(.05)
            while not self.closed:
                try:
                    chunk = source.recv(65536)
                except socket.timeout:
                    continue
                if not chunk:
                    return
                if downstream:
                    with self.lock:
                        if self.held:
                            self.buffer.extend(chunk)
                            assert len(self.buffer) <= 65536, 'bounded delay buffer exceeded'
                        else:
                            destination.sendall(chunk)
                else:
                    destination.sendall(chunk)
        except OSError as error:
            if not self.closed:
                self.failure = repr(error)

    def pause(self):
        with self.lock:
            assert not self.buffer
            self.held = True

    def release(self):
        with self.lock:
            result = bytes(self.buffer)
            self.buffer.clear()
            self.sockets[0].sendall(result)
            self.held = False
            return result

    def close(self):
        self.closed = True
        for connection in self.sockets + [self.listener]:
            try:
                connection.shutdown(socket.SHUT_RDWR)
            except OSError:
                pass
            connection.close()
        self.thread.join(1)


def decode_frames(raw):
    parser = object.__new__(Connection)
    parser.reader = io.BytesIO(raw)
    frames = []
    while parser.reader.tell() < len(raw):
        frames.append(parser.read())
    return frames


def exercise(args, binary, mode, protocol):
    rows = []
    with ExitStack() as stack:
        primary_port = stack.enter_context(reference(args))
        primary = stack.enter_context(closing(Connection(primary_port, protocol)))
        assert primary.request('CONFIG', 'SET', 'repl-diskless-sync-delay', 0,
                               'repl-diskless-sync', 'no', 'repl-ping-replica-period', 3600) == ['+', 'OK']
        proxy = stack.enter_context(closing(Delay(primary_port)))
        directory = Path(stack.enter_context(TemporaryDirectory()))
        follower_port = stack.enter_context(server(binary, directory, mode)) if binary else stack.enter_context(reference(args))
        follower = stack.enter_context(closing(Connection(follower_port, protocol)))
        assert follower.request('REPLICAOF', '127.0.0.1', proxy.port) == ['+', 'OK']
        assert eventually(lambda: info(follower).get('master_link_status') == 'up', 8), info(follower)
        for expiry in ('key', 'field'):
            for scope in ('direct', 'exec', 'lua'):
                for renewal in ('PERSIST', 'PEXPIREAT'):
                    key = f'replay:{expiry}:{scope}:{renewal}'
                    label = dict(follower='nazo' if binary else 'redis', mode=mode or 'memory',
                                 protocol=protocol, expiry=expiry, scope=scope, renewal=renewal)
                    with recording() as raw:
                        primary.observations = follower.observations = raw
                        assert primary.request('HSET', key, 'n', 7, 'keep', 'x') == [':', '2']
                        if expiry == 'field':
                            assert primary.request('HPEXPIRE', key, 500, 'FIELDS', 1, 'n') == ['*', [[':', '1']]]
                        else:
                            assert primary.request('PEXPIRE', key, 500) == [':', '1']
                        assert primary.request('WAIT', 1, 3000) == [':', '1']
                        assert follower.request('HGET', key, 'n') == ['$', b'7'.hex()]
                        proxy.pause()
                        at = int(time.time() * 1000) + 20000
                        renew = [renewal, key, *([at] if renewal == 'PEXPIREAT' else [])]
                        if expiry == 'field':
                            renew[0] = 'H' + renewal
                            renew += ['FIELDS', 1, 'n']
                        accepted = ['*', [[':', '1']]] if expiry == 'field' else [':', '1']
                        if scope == 'exec':
                            assert primary.request('MULTI') == ['+', 'OK']
                            assert primary.request('HINCRBY', key, 'n', 1) == ['+', 'QUEUED']
                            assert primary.request(*renew) == ['+', 'QUEUED']
                            assert primary.request('EXEC') == ['*', [[':', '8'], accepted]]
                        elif scope == 'lua':
                            script = "local v=redis.call('HINCRBY',KEYS[1],'n',1); local r=redis.call(ARGV[1],KEYS[1],unpack(ARGV,2)); return {v,r}"
                            assert primary.request('EVAL', script, 1, key, renew[0], *renew[2:]) == ['*', [[':', '8'], accepted]]
                        else:
                            assert primary.request('HINCRBY', key, 'n', 1) == [':', '8']
                            assert primary.request(*renew) == accepted
                        time.sleep(.65)
                        hidden = follower.request('HGET', key, 'n')
                        held = proxy.release()
                        assert not proxy.failure, proxy.failure
                        assert primary.request('WAIT', 1, 3000) == [':', '1'], info(follower)
                        expiry_query = ['HPEXPIRETIME', key, 'FIELDS', 1, 'n'] if expiry == 'field' else ['PEXPIRETIME', key]
                        expected = [primary.request('HGET', key, 'n'), primary.request(*expiry_query)]
                        actual = [follower.request('HGET', key, 'n'), follower.request(*expiry_query)]
                        rows.append(dict(**label, hidden=hidden, held_hex=held.hex(), held_frames=decode_frames(held),
                                         expected=expected, actual=actual, raw=raw,
                                         equal=hidden == (['_', ''] if protocol == 3 else ['$', None]) and expected == actual))
    return rows


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--redis-server', required=True)
    parser.add_argument('--candidate')
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    total = failed = 0
    with args.output.open('w') as output:
        targets = [(None, None)]
        if args.candidate:
            targets += [(args.candidate, mode) for mode in (None, 'write-group', 'sync-group')]
        for binary, mode in targets:
            for protocol in (2, 3):
                for row in exercise(args, binary, mode, protocol):
                    output.write(json.dumps(row) + '\n')
                    total += 1
                    failed += not row['equal']
                output.flush()
    print(json.dumps(dict(summary=True, observations=total, differences=failed)))
    raise SystemExit(bool(failed))



if __name__ == '__main__':
    main()
