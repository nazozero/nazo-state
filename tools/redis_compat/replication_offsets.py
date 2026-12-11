"""Control a real replica socket's ACKs to test connection-local WAIT targets.

Offsets are observed independently on each implementation. We compare causal
properties, not Redis's SET encoding against Nazo's snapshot delta encoding.
"""
import argparse
from contextlib import ExitStack, closing
import json
from pathlib import Path
import tempfile
import time

from client_replies import frame
from matrix import reference
from streams import server
from wire import Connection


def info(client):
    reply = client.request('INFO', 'replication')
    assert reply[0] in ('$', '='), reply
    value = bytes.fromhex(reply[1])
    if reply[0] == '=':
        value = value[4:]
    return dict(line.split(':', 1) for line in value.decode().splitlines() if ':' in line)


def offset(client):
    return int(info(client)['master_repl_offset'])


def eventually(action, timeout=3):
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        if value := action():
            return value
        time.sleep(.002)
    return False


class Counted:
    def __init__(self, reader):
        self.reader, self.count = reader, 0
    def read(self, n):
        value = self.reader.read(n); self.count += len(value); return value
    def readline(self):
        value = self.reader.readline(); self.count += len(value); return value
    def close(self):
        self.reader.close()


class Replica:
    def __init__(self, port, advertised_port=54321):
        self.connection = Connection(port)
        self.connection.sock.settimeout(8)
        for args in [('REPLCONF', 'listening-port', advertised_port), ('REPLCONF', 'capa', 'psync2')]:
            assert self.connection.request(*args) == ['+', 'OK']
        self.connection.sock.sendall(frame(('PSYNC', '?', -1)))
        reader = self.connection.reader
        line = reader.readline()
        while line in (b'\n', b'\r\n'):
            line = reader.readline()
        assert line.startswith(b'+FULLRESYNC '), line
        self.offset = int(line.split()[-1])
        # Redis can send keepalives while preparing the snapshot.
        header = reader.readline()
        while header in (b'\n', b'\r\n'):
            header = reader.readline()
        assert header.startswith(b'$') and not header.startswith(b'$EOF:'), header
        length = int(header[1:])
        snapshot = reader.read(length)
        assert len(snapshot) == length and snapshot.startswith(b'REDIS'), (length, len(snapshot))
        self.connection.reader = Counted(reader)
        self.frames = []
        self.ack(self.offset)
    def close(self):
        self.connection.close()
    def ack(self, value):
        self.connection.sock.sendall(frame(('REPLCONF', 'ACK', value)))
    def consume(self, target):
        values = []
        while self.offset < target:
            before = self.connection.reader.count
            reply = self.connection.read()
            self.offset += self.connection.reader.count - before
            assert reply[0] == '*', reply
            command = [bytes.fromhex(value[1]) for value in reply[1]]
            values.append(command)
            self.frames.append([part.hex() for part in command])
        assert self.offset == target, (self.offset, target)
        return values


def exercise(port, protocol, configure_reference=False):
    results = []
    with ExitStack() as stack:
        control = stack.enter_context(closing(Connection(port, protocol)))
        if configure_reference:
            assert control.request('CONFIG', 'SET', 'repl-diskless-sync-delay', 0) == ['+', 'OK']
            assert control.request('CONFIG', 'SET', 'repl-ping-replica-period', 3600) == ['+', 'OK']
        replica = stack.enter_context(closing(Replica(port)))
        assert control.request('SET', 'replication-warmup', 'v') == ['+', 'OK']
        warmup = offset(control); replica.consume(warmup); replica.ack(warmup)
        def acknowledged(target):
            return any(int(dict(word.split('=', 1) for word in value.split(','))['offset']) >= target
                       for key, value in info(control).items() if key.startswith('slave') and key[5:].isdigit())
        assert eventually(lambda: acknowledged(warmup)), 'replica did not acknowledge warmup'
        own, other, reader = [stack.enter_context(closing(Connection(port, protocol))) for _ in range(3)]
        assert own.request('SET', 'own-write', 'v') == ['+', 'OK']
        first = offset(control); replica.consume(first); replica.ack(first)
        assert eventually(lambda: acknowledged(first))
        assert other.request('SET', 'other-write', 'unacknowledged') == ['+', 'OK']
        second = offset(control); replica.consume(second)
        results.append(('fresh reader ignores another connection write', reader.request('WAIT', 1, 15)))
        for command in [('PING',), ('GET', 'own-write'), ('SET', 'own-write', 'no-op', 'NX'), ('INCR', 'own-write')]:
            own.request(*command)
            results.append((repr(command) + ' retains own acknowledged target', own.request('WAIT', 1, 15)))
        results.append(('writer waits for its own unacknowledged target', other.request('WAIT', 1, 15)))
        current = offset(control); replica.consume(current); replica.ack(current)
        assert eventually(lambda: acknowledged(current))
        other.request('SET', 'paused-write', 'pending')
        pending = offset(control); replica.consume(pending)
        assert control.request('CLIENT', 'PAUSE', 1000, 'WRITE') == ['+', 'OK']
        before = offset(control)
        results.append(('WAIT times out under WRITE pause', other.request('WAIT', 1, 30)))
        during = offset(control)
        results.append(('GETACK does not advance paused replication', during == before))
        replica.consume(during)
        assert control.request('CLIENT', 'UNPAUSE') == ['+', 'OK']
        resumed = eventually(lambda: (value if (value := offset(control)) > during else False), .5)
        commands = replica.consume(resumed) if resumed else []
        results.append(('pending GETACK sent after unpause', bool(resumed) and any(c[:2] == [b'REPLCONF', b'GETACK'] for c in commands)))
        # Publications must enter the downstream stream even without a data edit.
        for command in [('PUBLISH', 'replicated-pubsub', b'\x00message\xff'),
                        ('SPUBLISH', 'replicated-pubsub', b'shard'),
                        ('EVAL', "return redis.call('PUBLISH','replicated-pubsub','lua')", 0)]:
            before = offset(control)
            reply = other.request(*command)
            after = offset(control)
            commands = replica.consume(after)
            expected = b'SPUBLISH' if command[0] == 'SPUBLISH' else b'PUBLISH'
            results.append((repr(command) + ' propagated', reply[0] != '-' and after > before and any(c[0].upper() == expected for c in commands)))
        assert control.request('SET', 'background-expiry', 'value', 'PX', 80) == ['+', 'OK']
        before = offset(control); replica.consume(before); replica.ack(before)
        assert eventually(lambda: acknowledged(before))
        changed = eventually(lambda: (value if (value := offset(control)) > before else False), 2.5)
        commands = replica.consume(changed) if changed else []
        results.append(('background expiration is propagated without a key read', bool(changed) and any(c[0].upper() == b'DEL' for c in commands)))
        results.append(('background expiry does not replace a reader WAIT target', reader.request('WAIT', 1, 15)))
        return results, replica.frames


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--redis-server', required=True)
    parser.add_argument('--nazo-server', required=True)
    parser.add_argument('--output', type=Path)
    args = parser.parse_args()
    failures = total = 0
    with ExitStack() as stack:
        output = stack.enter_context(args.output.open('w')) if args.output else None
        for mode in (None, 'sync-group'):
            directory = Path(stack.enter_context(tempfile.TemporaryDirectory()))
            with reference(args, 'bare') as left, server(args.nazo_server, directory, mode) as right:
                for protocol in (2, 3):
                    expected, lframes = exercise(left, protocol, True)
                    actual, rframes = exercise(right, protocol)
                    scope = dict(mode=mode or 'memory', protocol=protocol)
                    if output:
                        output.write(json.dumps(dict(scope=scope, reference=expected, candidate=actual,
                                                     reference_stream=lframes, candidate_stream=rframes)) + '\n'); output.flush()
                    for index, (a, b) in enumerate(zip(expected, actual, strict=True)):
                        total += 1
                        if a != b:
                            failures += 1
                            print(json.dumps(dict(scope=scope, index=index, reference=a, candidate=b)), flush=True)
    print(json.dumps(dict(checks=total, differences=failures)))
    raise SystemExit(bool(failures))


if __name__ == '__main__':
    main()
