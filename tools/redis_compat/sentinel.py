"""Sentinel protocol, durable votes, discovery and real replica promotion.

All endpoints are disposable loopback processes. Dynamic run IDs, ports and
elapsed time are checked as values/contracts, never replaced in raw evidence.
"""
from server_cases import help_shape
import argparse
from contextlib import ExitStack, closing
import json
from pathlib import Path
import socket
import subprocess
import tempfile
import time

from wire import Connection, recording


def wait(test, seconds=20):
    deadline = time.monotonic() + seconds
    while time.monotonic() < deadline:
        if test():
            return True
        time.sleep(.05)
    return False


def value(reply):
    tag, data = reply
    if tag == '$':
        return None if data is None else bytes.fromhex(data).decode()
    if tag == ':':
        return int(data)
    if tag == '_':
        return None
    if tag == '%':
        return {value(k): value(v) for k, v in data}
    if tag == '*':
        return None if data is None else [value(x) for x in data]
    return data


def fields(reply):
    raw = value(reply)
    return raw if isinstance(raw, dict) else dict(zip(raw[::2], raw[1::2]))


class Node:
    def __init__(self, args, folder, kind, sentinel=False):
        self.args, self.folder, self.kind, self.sentinel = args, folder, kind, sentinel
        folder.mkdir(parents=True, exist_ok=True)
        self.proc = None
        self.port = None

    def start(self):
        with socket.socket() as reserved:
            reserved.bind(('127.0.0.1', 0))
            port = reserved.getsockname()[1]
        if self.kind == 'redis':
            command = [self.args.redis_server]
            if self.sentinel:
                config = self.folder / 'sentinel.conf'
                config.touch(exist_ok=True)
                command += [str(config), '--sentinel']
            command += ['--bind', '127.0.0.1', '--port', str(port), '--save', '',
                        '--logfile', str(self.folder / 'redis.log')]
        else:
            command = [self.args.candidate, f'127.0.0.1:{port}', '32']
            if self.sentinel:
                command += ['--sentinel']
        self.log = (self.folder / 'process.log').open('ab')
        self.proc = subprocess.Popen(command, cwd=self.folder, stdout=self.log, stderr=self.log)
        self.port = port
        def ready():
            if self.proc.poll() is not None:
                raise RuntimeError((command, (self.folder / 'process.log').read_text()))
            try:
                with socket.create_connection(('127.0.0.1', port), timeout=.1):
                    return True
            except OSError:
                return False
        assert wait(ready, 10), 'startup timeout'
        return self

    def stop(self):
        if self.proc is not None:
            self.proc.terminate()
            try:
                self.proc.wait(4)
            except subprocess.TimeoutExpired:
                self.proc.kill()
                self.proc.wait()
            self.proc = None
            self.log.close()

    def __enter__(self):
        return self.start()

    def __exit__(self, *_):
        self.stop()


def commands(port, protocol):
    result = []
    with closing(Connection(port, protocol)) as c:
        cases = [
            ('SENTINEL',), ('SENTINEL', 'nonesuch'), ('SENTINEL', 'MASTERS'),
            ('SENTINEL', 'MASTER', 'missing'), ('SENTINEL', 'REPLICAS', 'missing'),
            ('SENTINEL', 'SLAVES', 'missing'), ('SENTINEL', 'SENTINELS', 'missing'),
            ('SENTINEL', 'GET-MASTER-ADDR-BY-NAME', 'missing'),
            ('SENTINEL', 'REMOVE', 'missing'), ('SENTINEL', 'CKQUORUM', 'missing'),
            ('SENTINEL', 'FAILOVER', 'missing'), ('SENTINEL', 'RESET', '*'),
            ('SENTINEL', 'PENDING-SCRIPTS'), ('SENTINEL', 'INFO-CACHE'),
            ('SENTINEL', 'INFO-CACHE', 'missing'), ('SENTINEL', 'FLUSHCONFIG'),
            ('SENTINEL', 'HELP'), ('SENTINEL', 'SIMULATE-FAILURE', 'HELP'),
            ('SENTINEL', 'SIMULATE-FAILURE', 'bad'), ('SENTINEL', 'SIMULATE-FAILURE'),
            ('SENTINEL', 'MONITOR', 'm', '127.0.0.1', 9, 0),
            ('SENTINEL', 'MONITOR', 'm', 'invalid-ip', 9, 1),
            ('SENTINEL', 'MONITOR', 'bad\nname', '127.0.0.1', 9, 1),
            ('SENTINEL', 'MONITOR', 'm', '127.0.0.1', 9, 1),
            ('SENTINEL', 'MONITOR', 'm', '127.0.0.1', 9, 1),
            ('SENTINEL', 'GET-MASTER-ADDR-BY-NAME', 'm'),
            ('SENTINEL', 'SET', 'm', 'quorum', 2),
            ('SENTINEL', 'CKQUORUM', 'm'),
            ('SENTINEL', 'SET', 'm', 'quorum', 1, 'down-after-milliseconds', 30000),
            ('SENTINEL', 'CKQUORUM', 'm'), ('SENTINEL', 'FAILOVER', 'm'),
            ('SENTINEL', 'SET', 'm', 'parallel-syncs', 0),
            ('SENTINEL', 'SET', 'm', 'unknown', 1),
            ('SENTINEL', 'SET', 'm', 'notification-script', '/missing'),
            ('SENTINEL', 'CONFIG', 'GET', 'resolve-hostnames', 'announce-port'),
            ('SENTINEL', 'CONFIG', 'SET', 'resolve-hostnames', 'yes', 'announce-hostnames', 'yes'),
            ('SENTINEL', 'CONFIG', 'GET', 'resolve-hostnames', 'announce-hostnames'),
            ('SENTINEL', 'CONFIG', 'SET', 'resolve-hostnames', 'no', 'announce-hostnames', 'no'),
            ('SENTINEL', 'CONFIG', 'SET', 'unknown', 'no'),
            ('SENTINEL', 'CONFIG', 'SET', 'resolve-hostnames', 'invalid'),
            ('SENTINEL', 'CONFIG', 'SET', 'announce-port', 1, 'announce-port', 2),
            ('SENTINEL', 'DEBUG'), ('SENTINEL', 'DEBUG', 'ping-period', 400),
            ('SENTINEL', 'DEBUG', 'ping-period', 0),
            ('SENTINEL', 'IS-MASTER-DOWN-BY-ADDR', '127.0.0.1', 9, 10, 'a' * 40),
            ('SENTINEL', 'IS-MASTER-DOWN-BY-ADDR', '127.0.0.1', 9, 10, 'b' * 40),
            ('SENTINEL', 'IS-MASTER-DOWN-BY-ADDR', '127.0.0.1', 9, 11, 'b' * 40),
            ('PUBLISH', 'other', 'message'), ('SET', 'forbidden', 'data'),
            ('SENTINEL', 'REMOVE', 'm'), ('SENTINEL', 'MASTERS'),
            ('SENTINEL', 'CONFIG', 'SET', 'resolve-hostnames', 'yes'),
            ('SENTINEL', 'MONITOR', 'hostname', 'localhost', 9, 1),
            ('SENTINEL', 'GET-MASTER-ADDR-BY-NAME', 'hostname'),
            ('SENTINEL', 'CONFIG', 'SET', 'announce-hostnames', 'yes'),
            ('SENTINEL', 'GET-MASTER-ADDR-BY-NAME', 'hostname'),
            ('SENTINEL', 'REMOVE', 'hostname'),
        ]
        for request in cases:
            reply = c.request(*request)
            # These protocol commands promise a map (RESP2 flat array).
            normalized = fields(reply) if ((request[:3] == ('SENTINEL', 'CONFIG', 'GET')
                                           or request == ('SENTINEL', 'DEBUG'))
                                          and reply[0] != '-') else reply
            result.append((request, reply, help_shape(request, normalized)))
    return result


def flow(args, root, controller, data_kind, peers=1, automatic=False):
    with ExitStack() as stack:
        primary = stack.enter_context(Node(args, root / 'primary', data_kind))
        replica = stack.enter_context(Node(args, root / 'replica', data_kind))
        controllers = [stack.enter_context(Node(args, root / f'sentinel-{i}',
                     controller if i == 0 or controller != 'mixed' else 'redis', True))
                     for i in range(peers)] if controller != 'mixed' else [
                         stack.enter_context(Node(args, root / f'sentinel-{i}', 'candidate' if i == 0 else 'redis', True))
                         for i in range(peers)]
        main = stack.enter_context(closing(Connection(primary.port)))
        copy = stack.enter_context(closing(Connection(replica.port)))
        sentinels = [stack.enter_context(closing(Connection(n.port))) for n in controllers]
        if data_kind == 'redis':
            assert main.request('CONFIG', 'SET', 'repl-diskless-sync-delay', 0) == ['+', 'OK']
        assert copy.request('REPLICAOF', '127.0.0.1', primary.port)[0] == '+'
        assert main.request('SET', 'survivor', 'before') == ['+', 'OK']
        assert wait(lambda: copy.request('GET', 'survivor') == ['$', b'before'.hex()])
        for c in sentinels:
            assert c.request('SENTINEL', 'MONITOR', 'group', '127.0.0.1', primary.port, min(peers, 2)) == ['+', 'OK']
            assert c.request('SENTINEL', 'SET', 'group', 'down-after-milliseconds', 600,
                             'failover-timeout', 6000) == ['+', 'OK']
            assert c.request('SENTINEL', 'DEBUG', 'info-period', 100, 'ping-period', 100,
                             'ask-period', 100, 'publish-period', 100,
                             'min-link-reconnect-period', 100) == ['+', 'OK']
        assert wait(lambda: all(len(value(c.request('SENTINEL', 'REPLICAS', 'group'))) == 1 for c in sentinels)), 'replica discovery'
        def ready_replicas():
            for c in sentinels:
                reply = c.request('SENTINEL', 'REPLICAS', 'group')
                if reply[0] != '*' or len(reply[1]) != 1:
                    return False
                row = fields(reply[1][0])
                if (not row.get('runid') or row.get('role-reported') != 'slave'
                    or row.get('master-link-status') != 'ok' or 'disconnected' in row.get('flags', '')):
                    return False
            return True
        assert wait(ready_replicas), 'replica INFO and PING readiness'
        if peers > 1:
            assert wait(lambda: all(len(value(c.request('SENTINEL', 'SENTINELS', 'group'))) == peers - 1 for c in sentinels)), 'Sentinel discovery'
        assert wait(lambda: all(c.request('SENTINEL', 'CKQUORUM', 'group')[0] == '+' for c in sentinels)), 'reachable quorum'
        if automatic:
            primary.stop()
        else:
            assert sentinels[0].request('SENTINEL', 'FAILOVER', 'group') == ['+', 'OK']
        # Redis Sentinel explicitly disconnects normal/pubsub clients on role
        # changes. New probes follow that reconnection contract.
        def fresh(port, *request):
            try:
                with closing(Connection(port)) as c:
                    return c.request(*request)
            except (EOFError, OSError):
                return ['transport-reset', None]
        def role(port, expected):
            reply = fresh(port, 'ROLE')
            return reply[0] == '*' and value(reply)[0] == expected
        assert wait(lambda: role(replica.port, 'master'), 25), 'promotion'
        expected = ['127.0.0.1', str(replica.port)]
        assert wait(lambda: all(value(c.request('SENTINEL', 'GET-MASTER-ADDR-BY-NAME', 'group')) == expected for c in sentinels), 25), 'published current primary'
        assert fresh(replica.port, 'GET', 'survivor') == ['$', b'before'.hex()]
        written = fresh(replica.port, 'SET', 'survivor', 'after')
        assert written == ['+', 'OK'], ('post-promotion write', written,
                [c.request('SENTINEL', 'MASTER', 'group') for c in sentinels])
        if not automatic:
            assert wait(lambda: role(primary.port, 'slave'), 20), 'old primary reconfiguration'
            assert wait(lambda: fresh(primary.port, 'GET', 'survivor') == ['$', b'after'.hex()]), 'post-failover propagation'
        return {'controller': controller, 'data': data_kind, 'sentinels': peers,
                'automatic': automatic, 'survived': True,
                'states': [c.request('SENTINEL', 'MASTER', 'group') for c in sentinels]}


def durable_vote(args, root):
    node = Node(args, root, 'candidate', True)
    try:
        node.start()
        with closing(Connection(node.port)) as c:
            ident = c.request('SENTINEL', 'MYID')
            assert c.request('SENTINEL', 'MONITOR', 'persist', '127.0.0.1', 9, 1) == ['+', 'OK']
            vote = c.request('SENTINEL', 'IS-MASTER-DOWN-BY-ADDR', '127.0.0.1', 9, 37, 'a' * 40)
        node.stop(); node.start()
        with closing(Connection(node.port)) as c:
            assert c.request('SENTINEL', 'MYID') == ident
            recovered = c.request('SENTINEL', 'IS-MASTER-DOWN-BY-ADDR', '127.0.0.1', 9, 37, 'b' * 40)
            assert recovered == vote
            assert value(c.request('SENTINEL', 'GET-MASTER-ADDR-BY-NAME', 'persist')) == ['127.0.0.1', '9']
        return {'durable_vote': True, 'vote': vote, 'recovered': recovered}
    finally:
        node.stop()


def crash_after_promotion(args, root):
    with ExitStack() as stack:
        primary = stack.enter_context(Node(args, root / 'primary', 'redis'))
        replica = stack.enter_context(Node(args, root / 'replica', 'redis'))
        controller = stack.enter_context(Node(args, root / 'controller', 'candidate', True))
        with closing(Connection(primary.port)) as c:
            c.request('CONFIG', 'SET', 'repl-diskless-sync-delay', 0)
            assert c.request('SET', 'durable-promotion', 'present') == ['+', 'OK']
        with closing(Connection(replica.port)) as c:
            assert c.request('REPLICAOF', '127.0.0.1', primary.port)[0] == '+'
        c = stack.enter_context(closing(Connection(controller.port)))
        assert c.request('SENTINEL', 'MONITOR', 'group', '127.0.0.1', primary.port, 1) == ['+', 'OK']
        c.request('SENTINEL', 'DEBUG', 'info-period', 100, 'ping-period', 100,
                  'publish-period', 100, 'ask-period', 100)
        def candidate_ready():
            rows = c.request('SENTINEL', 'REPLICAS', 'group')
            return rows[0] == '*' and len(rows[1]) == 1 and fields(rows[1][0]).get('master-link-status') == 'ok'
        assert wait(candidate_ready)
        identity = c.request('SENTINEL', 'MYID')
        assert c.request('SENTINEL', 'SIMULATE-FAILURE', 'CRASH-AFTER-PROMOTION') == ['+', 'OK']
        assert c.request('SENTINEL', 'FAILOVER', 'group') == ['+', 'OK']
        assert wait(lambda: controller.proc.poll() is not None), 'requested crash after promotion'
        code = controller.proc.returncode
        controller.stop(); controller.start()
        with closing(Connection(controller.port)) as restored:
            assert restored.request('SENTINEL', 'MYID') == identity
            address = value(restored.request('SENTINEL', 'GET-MASTER-ADDR-BY-NAME', 'group'))
            assert address == ['127.0.0.1', str(replica.port)], address
        with closing(Connection(replica.port)) as current:
            assert value(current.request('ROLE'))[0] == 'master'
            assert current.request('GET', 'durable-promotion') == ['$', b'present'.hex()]
        return {'crash_after_promotion': True, 'exit_code': code, 'recovered_address': address}


def partition_quorum(args, root):
    with ExitStack() as stack:
        primary = stack.enter_context(Node(args, root / 'primary', 'redis'))
        replica = stack.enter_context(Node(args, root / 'replica', 'redis'))
        nodes = [stack.enter_context(Node(args, root / f'controller-{i}', 'candidate', True)) for i in range(3)]
        with closing(Connection(primary.port)) as c:
            c.request('CONFIG', 'SET', 'repl-diskless-sync-delay', 0)
            c.request('SET', 'quorum', 'kept')
        with closing(Connection(replica.port)) as c:
            c.request('REPLICAOF', '127.0.0.1', primary.port)
        controls = [stack.enter_context(closing(Connection(node.port))) for node in nodes]
        for c in controls:
            assert c.request('SENTINEL', 'MONITOR', 'group', '127.0.0.1', primary.port, 2) == ['+', 'OK']
            c.request('SENTINEL', 'SET', 'group', 'down-after-milliseconds', 500, 'failover-timeout', 5000)
            c.request('SENTINEL', 'DEBUG', 'info-period', 100, 'ping-period', 100, 'publish-period', 100, 'ask-period', 100)
        assert wait(lambda: all(len(value(c.request('SENTINEL', 'SENTINELS', 'group'))) == 2 for c in controls))
        nodes[1].stop(); nodes[2].stop(); primary.stop()
        assert wait(lambda: controls[0].request('SENTINEL', 'CKQUORUM', 'group')[0] == '-')
        time.sleep(1.5)
        with closing(Connection(replica.port)) as c:
            assert value(c.request('ROLE'))[0] == 'slave', 'minority must not promote'
        nodes[1].start()
        def promoted():
            try:
                with closing(Connection(replica.port)) as c:
                    return value(c.request('ROLE'))[0] == 'master'
            except (EOFError, OSError):
                return False
        assert wait(promoted, 20), 'majority restored'
        with closing(Connection(replica.port)) as c:
            assert c.request('GET', 'quorum') == ['$', b'kept'.hex()]
        return {'minority_refused_promotion': True, 'majority_recovery': True}


def failed_vote_write(args, root):
    with Node(args, root, 'candidate', True) as node:
        with closing(Connection(node.port)) as c:
            assert c.request('SENTINEL', 'MONITOR', 'io', '127.0.0.1', 9, 1) == ['+', 'OK']
            identity = c.request('SENTINEL', 'MYID')
            target = root / 'sentinel-state.json'
            committed = root / 'committed.json'
            target.rename(committed)
            target.mkdir()
            try:
                first = c.request('SENTINEL', 'IS-MASTER-DOWN-BY-ADDR', '127.0.0.1', 9, 37, 'a' * 40)
                repeated = c.request('SENTINEL', 'IS-MASTER-DOWN-BY-ADDR', '127.0.0.1', 9, 37, 'b' * 40)
                assert first[0] == repeated[0] == '-', (first, repeated)
            finally:
                target.rmdir()
                committed.rename(target)
            vote = c.request('SENTINEL', 'IS-MASTER-DOWN-BY-ADDR', '127.0.0.1', 9, 37, 'b' * 40)
            assert value(vote)[1:] == ['a' * 40, 37], vote
        node.stop(); node.start()
        with closing(Connection(node.port)) as c:
            assert c.request('SENTINEL', 'MYID') == identity
            assert c.request('SENTINEL', 'IS-MASTER-DOWN-BY-ADDR', '127.0.0.1', 9, 37, 'b' * 40) == vote
        competing = Node(args, root, 'candidate', True)
        try:
            try:
                competing.start()
            except RuntimeError:
                pass
            else:
                raise AssertionError('Sentinel identity file must have one active owner')
        finally:
            competing.stop()
        return {'failed_write_rejected_repeated_vote': True, 'vote_recovered': True, 'exclusive_identity': True}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--redis-server', required=True)
    parser.add_argument('--candidate', required=True)
    parser.add_argument('--output', type=Path, required=True)
    parser.add_argument('--commands-only', action='store_true')
    args = parser.parse_args()
    differences = observations = 0
    with tempfile.TemporaryDirectory() as temporary, args.output.open('w') as out:
        root = Path(temporary)
        for protocol in (2, 3):
            with Node(args, root / f'reference-{protocol}', 'redis', True) as node:
                expected = commands(node.port, protocol)
            with Node(args, root / f'candidate-{protocol}', 'candidate', True) as node:
                actual = commands(node.port, protocol)
            for (request, left, lvalue), (other, right, rvalue) in zip(expected, actual, strict=True):
                assert request == other
                same = lvalue == rvalue
                out.write(json.dumps({'resp': protocol, 'request': request, 'reference': left,
                                      'candidate': right, 'equal': same}) + '\n')
                observations += 1; differences += not same
            out.flush()
        if not args.commands_only:
            for controller, data, peers, automatic in [
                ('redis', 'redis', 1, False), ('candidate', 'redis', 1, False),
                ('candidate', 'candidate', 1, False), ('candidate', 'redis', 3, True),
                ('mixed', 'redis', 3, True), ('redis', 'candidate', 3, True),
            ]:
                with recording() as raw:
                    try:
                        outcome = flow(args, root / f'{controller}-{data}-{peers}-{automatic}', controller, data, peers, automatic)
                    except Exception as error:
                        out.write(json.dumps({'failed_flow': [controller, data, peers, automatic],
                                              'error': repr(error), 'raw': raw}) + '\n')
                        out.flush()
                        raise
                out.write(json.dumps({'flow': outcome, 'raw': raw}) + '\n'); out.flush()
            out.write(json.dumps(durable_vote(args, root / 'durable-vote')) + '\n')
            out.write(json.dumps(crash_after_promotion(args, root / 'crash-promotion')) + '\n')
            out.write(json.dumps(partition_quorum(args, root / 'quorum-partition')) + '\n')
            out.write(json.dumps(failed_vote_write(args, root / 'failed-vote-write')) + '\n')
    print(json.dumps({'observations': observations, 'differences': differences}), flush=True)
    assert differences == 0


if __name__ == '__main__':
    main()
