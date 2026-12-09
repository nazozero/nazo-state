"""Real FUNCTION full/partial synchronization, state, promotion and recovery.

Both directions use an actual Redis 8.12 process. The local TCP relay only
controls disconnection; it never edits replication bytes.
"""
import argparse
from contextlib import ExitStack, closing
import json
from pathlib import Path
import select
import socket
import tempfile
import threading
import time

from matrix import reference
from replication_offsets import eventually, info
from streams import server
from wire import Connection


class Link:
    def __init__(self, upstream):
        self.upstream = upstream
        self.listener = socket.socket()
        self.listener.bind(('127.0.0.1', 0))
        self.listener.listen(2)
        self.listener.settimeout(.05)
        self.port = self.listener.getsockname()[1]
        self.stop, self.paused = threading.Event(), threading.Event()
        self.lock = threading.Lock()
        self.current, self.headers, self.errors, self.connections = set(), [], [], []
        self.worker = threading.Thread(target=self.run, daemon=True)
        self.worker.start()

    def run(self):
        while not self.stop.is_set():
            if self.paused.is_set():
                self.stop.wait(.01)
                continue
            try:
                downstream, _ = self.listener.accept()
            except socket.timeout:
                continue
            except OSError:
                break
            worker = threading.Thread(target=self.forward, args=(downstream,), daemon=True)
            self.connections.append(worker)
            worker.start()

    def forward(self, downstream):
        peers = [downstream]
        try:
            upstream = socket.create_connection(('127.0.0.1', self.upstream), 3)
            peers.append(upstream)
            with self.lock:
                self.current.update(peers)
                header = bytearray()
                self.headers.append(header)
            while not self.stop.is_set() and not self.paused.is_set():
                ready, _, _ = select.select(peers, [], [], .05)
                ended = False
                for peer in ready:
                    data = peer.recv(65536)
                    if not data:
                        ended = True
                        break
                    if peer is upstream and len(header) < 4096:
                        header.extend(data[:4096-len(header)])
                    (downstream if peer is upstream else upstream).sendall(data)
                if ended:
                    break
        except (OSError, ValueError) as error:
            self.errors.append(str(error))
        finally:
            with self.lock:
                self.current.difference_update(peers)
            for peer in peers:
                peer.close()

    def pause(self):
        self.paused.set()
        with self.lock:
            for peer in self.current:
                try:
                    peer.shutdown(socket.SHUT_RDWR)
                except OSError:
                    pass

    def resume(self):
        self.paused.clear()

    def count(self, kind):
        return sum(b'\r\n+' + kind in header for header in self.headers)

    def close(self):
        self.stop.set()
        self.pause()
        self.listener.close()
        self.worker.join(2)
        assert not self.worker.is_alive(), 'replication relay did not stop'
        for worker in self.connections:
            worker.join(2)
            assert not worker.is_alive(), 'replication forwarding did not stop'


def stable(value='first'):
    return ("#!lua name=stable\nlocal n=0;redis.register_function{function_name='stable',"
            "flags={'no-writes'},callback=function() n=n+1;return {n,'" + value + "'} end}")


def constant(name, value):
    return (f"#!lua name={name}\nredis.register_function{{function_name='{name}',"
            f"flags={{'no-writes'}},callback=function() return {value} end}}")


def flow(primary_port, replica_port, protocol, primary_redis=False):
    rows, raw = [], []
    with ExitStack() as stack:
        primary = stack.enter_context(closing(Connection(primary_port, protocol)))
        replica = stack.enter_context(closing(Connection(replica_port, protocol)))
        link = stack.enter_context(closing(Link(primary_port)))
        def query(client, *args):
            reply = client.request(*args)
            # Large recovery padding is an input only; keep evidence compact.
            command = [arg.hex() if isinstance(arg, bytes) else arg for arg in args]
            raw.append([command, reply])
            return reply
        def observe(label, value):
            rows.append([label, value])
            return value
        serial = 0
        def synced():
            nonlocal serial
            serial += 1
            assert primary.request('SELECT', 0) == ['+', 'OK']
            assert replica.request('SELECT', 0) == ['+', 'OK']
            assert primary.request('SET', 'function-barrier', serial) == ['+', 'OK']
            assert primary.request('WAIT', 1, 5000) == [':', '1']
            expected = ['$', str(serial).encode().hex()]
            assert eventually(lambda: replica.request('GET', 'function-barrier') == expected, 5)

        if primary_redis:
            assert primary.request('CONFIG', 'SET', 'repl-diskless-sync-delay', 0) == ['+', 'OK']
            assert primary.request('CONFIG', 'SET', 'repl-ping-replica-period', 3600) == ['+', 'OK']
        query(primary, 'FUNCTION', 'LOAD', stable())
        saved = bytes.fromhex(query(primary, 'FUNCTION', 'DUMP')[1])
        query(primary, 'SELECT', 3)
        query(primary, 'SET', b'\xffFN', 'logical-binary-key')
        query(primary, 'SELECT', 0)
        query(replica, 'FUNCTION', 'LOAD', constant('obsolete', 17))
        query(replica, 'SET', 'obsolete-key', 'old')
        observe('follow accepted', query(replica, 'REPLICAOF', '127.0.0.1', link.port))
        assert eventually(lambda: info(replica).get('master_link_status') == 'up', 8), (info(replica), [bytes(header[:200]) for header in link.headers], link.errors)
        synced()
        observe('full sync removed old key', query(replica, 'GET', 'obsolete-key'))
        observe('full sync removed old library', query(replica, 'FCALL_RO', 'obsolete', 0))
        observe('full sync loaded definitions with fresh state', query(replica, 'FCALL_RO', 'stable', 0))
        query(replica, 'SELECT', 3)
        observe('metadata and binary user key are distinct', query(replica, 'GET', b'\xffFN'))
        query(primary, 'SELECT', 7)
        observe('FUNCTION LOAD in a selected DB', query(primary, 'FUNCTION', 'LOAD', constant('second', 29)))
        synced()
        observe('incremental global definition', query(replica, 'FCALL_RO', 'second', 0))
        observe('unmodified library retains its upvalues', query(replica, 'FCALL_RO', 'stable', 0))
        observe('same-source replacement accepted', query(primary, 'FUNCTION', 'LOAD', 'REPLACE', stable()))
        synced()
        observe('same-source replacement reruns initialization', query(replica, 'FCALL_RO', 'stable', 0))
        observe('duplicate LOAD rejected', query(primary, 'FUNCTION', 'LOAD', stable()))
        observe('invalid LOAD rejected', query(primary, 'FUNCTION', 'LOAD', '#!lua name=bad\nnot a Lua program'))
        synced()
        observe('failed mutations retain live function state', query(replica, 'FCALL_RO', 'stable', 0))

        query(primary, 'MULTI')
        query(primary, 'FUNCTION', 'LOAD', constant('transient', 31))
        query(primary, 'FUNCTION', 'DELETE', 'transient')
        query(primary, 'FUNCTION', 'DELETE', 'second')
        query(primary, 'SET', 'atomic-function-key', 'committed')
        observe('transaction of function effects', query(primary, 'EXEC'))
        synced()
        observe('transaction key effect', query(replica, 'GET', 'atomic-function-key'))
        observe('transaction deletion', query(replica, 'FCALL_RO', 'second', 0))
        observe('net-zero library changes preserve unrelated state', query(replica, 'FCALL_RO', 'stable', 0))

        mutation = "#!lua name=mutate\nredis.register_function('mutate',function(keys,args) return redis.call('INCRBY',keys[1],args[1]) end)"
        query(primary, 'FUNCTION', 'LOAD', mutation)
        query(primary, 'SELECT', 9)
        observe('FCALL writes', query(primary, 'FCALL', 'mutate', 1, 'function-count', 7))
        synced()
        query(replica, 'SELECT', 9)
        observe('FCALL effects use the caller database', query(replica, 'GET', 'function-count'))

        link.pause()
        query(primary, 'FUNCTION', 'LOAD', 'REPLACE', stable('partial'))
        link.resume()
        synced()
        observe('partial synchronization negotiated', link.count(b'CONTINUE') >= 1)
        observe('partial synchronization applied FUNCTION', query(replica, 'FCALL_RO', 'stable', 0))
        observe('replica upvalue before full resync', query(replica, 'FCALL_RO', 'stable', 0))
        link.pause()
        # Exceed each implementation's one-MiB backlog using a finite ordinary
        # value, then remove it. The next connection must perform a full sync.
        assert primary.request('SET', 'function-recovery-padding', b'x' * (2 * 1024 * 1024)) == ['+', 'OK']
        assert primary.request('DEL', 'function-recovery-padding') == [':', '1']
        link.resume()
        synced()
        observe('backlog loss negotiated a fresh full sync', link.count(b'FULLRESYNC') >= 2)
        observe('same-catalog full sync resets old VM state', query(replica, 'FCALL_RO', 'stable', 0))

        observe('flush accepted', query(primary, 'FUNCTION', 'FLUSH', 'SYNC'))
        synced()
        observe('flush propagated', query(replica, 'FUNCTION', 'LIST'))
        observe('FUNCTION RESTORE accepted', query(primary, 'FUNCTION', 'RESTORE', saved, 'FLUSH'))
        synced()
        observe('FUNCTION RESTORE propagated', query(replica, 'FCALL_RO', 'stable', 0))
        observe('promotion accepted', query(replica, 'REPLICAOF', 'NO', 'ONE'))
        observe('promoted replica executes its catalog', query(replica, 'FCALL', 'stable', 0))
    return rows, raw


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--redis-server', required=True)
    parser.add_argument('--nazo-server')
    parser.add_argument('--output', type=Path)
    args = parser.parse_args()
    checks = differences = 0
    with ExitStack() as stack:
        output = stack.enter_context(args.output.open('w')) if args.output else None
        for protocol in (2, 3):
            with reference(args, 'bare') as left, reference(args, 'bare') as right:
                expected, oracle = flow(left, right, protocol, True)
            assert all(value is True for label, value in expected if 'negotiated' in label), expected
            if not args.nazo_server:
                print(json.dumps(dict(resp=protocol, reference=expected)), flush=True)
                continue
            for mode in (None, 'sync-group'):
                for direction in ('to-redis', 'from-redis', 'native'):
                    with tempfile.TemporaryDirectory() as folder:
                        directory = Path(folder)
                        (directory / 'peer').mkdir()
                        with ExitStack() as running:
                            nazo = running.enter_context(server(args.nazo_server, directory, mode))
                            other = running.enter_context(server(args.nazo_server, directory / 'peer', mode) if direction == 'native' else reference(args, 'bare'))
                            primary, replica = (other, nazo) if direction == 'from-redis' else (nazo, other)
                            actual, observations = flow(primary, replica, protocol, direction == 'from-redis')
                            scope = dict(resp=protocol, mode=mode or 'memory', direction=direction)
                            if output:
                                output.write(json.dumps(dict(**scope, reference=expected, candidate=actual, reference_raw=oracle, candidate_raw=observations)) + '\n')
                                output.flush()
                            for a, b in zip(expected, actual, strict=True):
                                checks += 1
                                if a != b:
                                    differences += 1
                                    print(json.dumps(dict(**scope, reference=a, candidate=b)), flush=True)
                        if mode and direction == 'from-redis':
                            with server(args.nazo_server, directory, mode) as recovered, closing(Connection(recovered, protocol)) as connection:
                                value = connection.request('FCALL', 'stable', 0)
                                checks += 1
                                same = value == ['*', [[':', '1'], ['$', b'first'.hex()]]]
                                differences += not same
                                print(json.dumps(dict(**scope, case='durable function recovery', equal=same, value=value)), flush=True)
    print(json.dumps(dict(checks=checks, differences=differences)), flush=True)
    assert differences == 0


if __name__ == '__main__':
    main()
