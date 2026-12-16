#!/usr/bin/env python3
"""A partial Search catalog commit remains the original connection's WAIT target.

Three owned primaries and one real Redis replica are used. A bounded CLIENT
PAUSE delays one remote shard; SIGSTOP temporarily holds the owned replica's
ACK. The replica is always resumed in finally. A pipelined WAIT exercises the
coordinator deadline while its own shard has already committed. Redis waits
for the paused shard; Nazo may return its explicit bounded service timeout.
Both must retain the actual local commit as the subsequent WAIT target.

This process-control fixture runs on Linux and preserves raw replies/timing.
It is separate from the ordinary directory/PSYNC fixture and its cached data.
"""
import argparse
from contextlib import ExitStack, closing
import json
import os
from pathlib import Path
import signal
import subprocess
from tempfile import TemporaryDirectory
import time

from persistence import plain, redis_server
from replication_offsets import info
from streams import server
from topology import free_port, wait_for
from wire import Connection


def exercise(args, output):
    checks = differences = 0
    with TemporaryDirectory(prefix='search-catalog-timeout-') as temporary, ExitStack() as stack:
        root = Path(temporary)
        ports, clients = [], []
        for node in range(3):
            directory = root / str(node)
            directory.mkdir()
            extra = ['--cluster-enabled', 'yes', '--cluster-bus-port-protected-mode', 'no',
                     '--cluster-port', str(free_port()), '--cluster-node-timeout', '1000',
                     '--cluster-config-file', str(directory / 'nodes.conf')]
            process = (server(args.nazo_server, directory, None if args.mode == 'memory' else args.mode, extra_args=extra)
                       if args.nazo_server else redis_server(args, directory, extra_args=extra))
            ports.append(stack.enter_context(process))
            clients.append(stack.enter_context(closing(Connection(ports[-1], args.protocol))))
        created = subprocess.run([str(args.redis_server.parent / 'redis-cli'), '--cluster', 'create',
                                  *[f'127.0.0.1:{port}' for port in ports], '--cluster-replicas', '0', '--cluster-yes'],
                                 stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=35)
        assert created.returncode == 0, created.stdout.decode()
        wait_for(lambda: all('cluster_state:ok' in plain(c.request('CLUSTER', 'INFO')) for c in clients))
        directory = root / 'replica'
        directory.mkdir()
        replica_port = stack.enter_context(redis_server(args, directory))
        replica = stack.enter_context(closing(Connection(replica_port, args.protocol)))
        assert replica.request('REPLICAOF', '127.0.0.1', ports[0]) == ['+', 'OK']
        wait_for(lambda: info(replica).get('master_link_status') == 'up', timeout=10)
        metadata = dict(line.split(':', 1) for line in plain(replica.request('INFO', 'SERVER')).splitlines()
                        if ':' in line and not line.startswith('#'))
        replica_pid = int(metadata['process_id'])
        assert os.path.samefile(f'/proc/{replica_pid}/exe', args.redis_server)
        assert Path(f'/proc/{replica_pid}/cwd').resolve() == directory.resolve()

        def received(case, command, reply, before):
            after = time.monotonic()
            output.write(json.dumps(dict(case=case, command=command, response=reply,
                                         before_monotonic=before, after_monotonic=after,
                                         elapsed=after-before)) + '\n')
            output.flush()
            return reply

        def q(case, client, *command):
            before = time.monotonic()
            return received(case, command, client.request(*command), before)

        def check(case, expected, actual):
            nonlocal checks, differences
            equal = expected == actual
            checks += 1
            differences += not equal
            output.write(json.dumps(dict(case=case, expected=expected, actual=actual, equal=equal)) + '\n')
            output.flush()

        primary = clients[0]
        observer = stack.enter_context(closing(Connection(ports[0], args.protocol)))
        assert q('initial catalog', primary, 'FT.CREATE', 'idx', 'PREFIX', 1, 'doc:', 'SCHEMA', 'body', 'TEXT') == ['+', 'OK']
        assert q('initial catalog ACK', primary, 'WAIT', 1, 5000) == [':', '1']
        q('initial primary offset', primary, 'INFO', 'REPLICATION')
        q('initial replica offset', replica, 'INFO', 'REPLICATION')
        os.kill(replica_pid, signal.SIGSTOP)
        try:
            assert q('pause remote commands', clients[1], 'CLIENT', 'PAUSE', 7000, 'ALL') == ['+', 'OK']
            primary.sock.settimeout(10)

            def send(command):
                values = [str(value).encode() for value in command]
                frame = [b'*%d\r\n' % len(values)]
                for value in values:
                    frame.extend((b'$%d\r\n' % len(value), value, b'\r\n'))
                primary.sock.sendall(b''.join(frame))

            alter = ['FT.ALTER', 'idx', 'SCHEMA', 'ADD', 'late', 'TEXT']
            before = time.monotonic()
            send(alter)
            wait_for(lambda: observer.request('FT.EXPLAIN', 'idx', '@late:value', 'DIALECT', 2)[0] != '-', timeout=2)
            local = q('own commit before pipelined WAIT', observer, 'FT.EXPLAIN', 'idx', '@late:value', 'DIALECT', 2)
            assert time.monotonic() - before < 2, 'local commit must precede the response deadline'
            send(['WAIT', 1, 1])
            result = received('catalog completion', alter, primary.read(), before)
            expected = ['-', 'SEARCH_TIMEOUT Timeout limit was reached'] if args.nazo_server else ['+', 'OK']
            check('explicit service completion', expected, result)
            waited = received('pipelined WAIT', ['WAIT', 1, 1], primary.read(), before)
            check('pipelined WAIT covers own commit', [':', '0'], waited)
            q('primary offset after completion', observer, 'INFO', 'REPLICATION')
            check('subsequent WAIT retains own commit', [':', '0'], q('subsequent WAIT', primary, 'WAIT', 1, 1))
        finally:
            os.kill(replica_pid, signal.SIGCONT)
        check('real replica catches up', [':', '1'], q('resumed replica ACK', primary, 'WAIT', 1, 5000))
        check('real replica has committed schema', local, q('replica schema', replica, 'FT.EXPLAIN', 'idx', '@late:value', 'DIALECT', 2))
    return checks, differences


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--redis-server', type=Path, required=True)
    parser.add_argument('--modules', type=Path, required=True)
    parser.add_argument('--nazo-server', type=Path)
    parser.add_argument('--mode', choices=('memory', 'write-group', 'sync-group'), default='memory')
    parser.add_argument('--protocol', type=int, choices=(2, 3), default=2)
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    args.redis_server = args.redis_server.resolve()
    args.modules = args.modules.resolve()
    if args.nazo_server:
        args.nazo_server = args.nazo_server.resolve()
    with args.output.open('w') as output:
        checks, differences = exercise(args, output)
        summary = dict(checks=checks, differences=differences, output=str(args.output))
        output.write(json.dumps(dict(summary=True, **summary)) + '\n')
    print(json.dumps(summary))
    raise SystemExit(bool(differences))


if __name__ == '__main__':
    main()
