"""Non-Lua EXEC with active AOF, Cluster metadata, slot edits and bus delivery."""
import argparse
import binascii
from contextlib import ExitStack, closing
import json
from pathlib import Path
import subprocess
from tempfile import TemporaryDirectory
import time

from persistence import plain, redis_server
from streams import server
from topology import free_port, wait_for
from wire import Connection


def run(args, output):
    checks = failures = 0
    modes = [('redis', None)]
    if args.nazo_server:
        modes += [('nazo-memory', None), ('nazo-sync', 'sync')]
    for mode, durability in modes:
      with TemporaryDirectory() as temporary, ExitStack() as stack:
        root = Path(temporary)
        ports = []
        for node in range(3):
            directory = root / str(node)
            directory.mkdir()
            extra = ['--cluster-enabled', 'yes', '--cluster-bus-port-protected-mode', 'no',
                     '--cluster-port', str(free_port()), '--cluster-node-timeout', '1000',
                     '--cluster-config-file', str(directory / 'nodes.conf'),
                     '--appendonly', 'yes', '--appendfsync', 'always']
            instance = (redis_server(args, directory, extra_args=extra) if mode == 'redis'
                        else server(args.nazo_server, directory, durability, extra_args=extra))
            ports.append(stack.enter_context(instance))
        created = subprocess.run([str(args.redis_server.parent / 'redis-cli'), '--cluster', 'create',
                                  *[f'127.0.0.1:{port}' for port in ports],
                                  '--cluster-replicas', '0', '--cluster-yes'],
                                 stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=35)
        assert created.returncode == 0, created.stdout.decode()
        for protocol in (2, 3):
          with ExitStack() as clients_stack:
            clients = [clients_stack.enter_context(closing(Connection(port, protocol))) for port in ports]
            wait_for(lambda: all('cluster_state:ok' in plain(c.request('CLUSTER', 'INFO')) for c in clients))
            source, destination = clients[:2]
            own = plain(source.request('CLUSTER', 'MYID'))

            def observe(label, command, client=source):
                started = time.monotonic()
                try:
                    reply = client.request(*command)
                except (OSError, EOFError, ValueError) as error:
                    output.write(json.dumps(dict(mode=mode, protocol=protocol, observation=label,
                                                 command=command, started_monotonic=started,
                                                 finished_monotonic=time.monotonic(),
                                                 transport_error=type(error).__name__)) + '\n')
                    output.flush()
                    raise
                output.write(json.dumps(dict(mode=mode, protocol=protocol, observation=label,
                                             command=command, started_monotonic=started,
                                             finished_monotonic=time.monotonic(), reply=reply)) + '\n')
                output.flush()
                return reply

            def check(label, actual, expected):
                nonlocal checks, failures
                checks += 1
                equal = actual == expected
                failures += not equal
                output.write(json.dumps(dict(mode=mode, protocol=protocol, case=label,
                                             actual=actual, expected=expected, equal=equal)) + '\n')
                output.flush()

            def query(label, expected, *command, client=source):
                reply = observe(label, command, client)
                check(label, reply, expected)
                return reply

            def transaction(label, commands):
                query(label + '/begin', ['+', 'OK'], 'MULTI')
                for command in commands:
                    query(label + '/queue ' + command[0], ['+', 'QUEUED'], *command)
                reply = observe(label + '/EXEC', ('EXEC',))
                check(label + '/aggregate shape', [reply[0], len(reply[1])], ['*', len(commands)])
                assert reply[0] == '*' and len(reply[1]) == len(commands), reply
                return reply[1]

            def metadata(label, frame, cluster=False):
                check(label + '/text reply type', frame[0], '$' if protocol == 2 else '=')
                fields = dict(line.split(':', 1) for line in plain(frame).splitlines()
                              if ':' in line and not line.startswith('#'))
                check(label + '/state', fields.get('cluster_state' if cluster else 'role'),
                      'ok' if cluster else 'master')
                if cluster:
                    check(label + '/full coverage', fields.get('cluster_slots_assigned'), '16384')
                return fields

            # This transaction creates no Cluster Pending object. It must also
            # read metadata while the outer EXEC owns active AOF history.
            rows = transaction('read-only metadata', [('CLUSTER', 'MYID'), ('CLUSTER', 'INFO'),
                                                     ('ROLE',), ('INFO', 'replication')])
            check('read-only metadata/identity', rows[0], ['$', own.encode().hex()])
            metadata('read-only metadata/cluster', rows[1], True)
            check('read-only metadata/primary role', plain(rows[2])[0], 'master')
            metadata('read-only metadata/replication', rows[3])

            for index in range(100000):
                tag = f'cluster-exec-{protocol}-{index}'
                slot = binascii.crc_hqx(tag.encode(), 0) & 16383
                if slot < 5461:
                    key = '{' + tag + '}:counter'
                    break
            else:
                raise AssertionError('no source slot')
            query('seed counter', ['+', 'OK'], 'SET', key, 0)
            channel = f'cluster-exec:{protocol}'
            payload = 'published after slot and key commit'
            subscriber = clients_stack.enter_context(closing(Connection(ports[1], protocol)))
            push = '*' if protocol == 2 else '>'
            query('remote subscription', [push, [['$', b'subscribe'.hex()],
                                               ['$', channel.encode().hex()], [':', '1']]],
                  'SUBSCRIBE', channel, client=subscriber)

            rows = transaction('write and control', [
                ('INCR', key), ('CONFIG', 'SET', 'appendfsync', 'no'),
                ('CLUSTER', 'SETSLOT', slot, 'STABLE'), ('CLUSTER', 'INFO'),
                ('PUBLISH', channel, payload), ('CONFIG', 'SET', 'appendfsync', 'always'),
                ('INCR', key), ('GET', key), ('CLUSTER', 'MYID'),
            ])
            check('write and control/before metadata', rows[:3], [[':', '1'], ['+', 'OK'], ['+', 'OK']])
            metadata('write and control/cluster', rows[3], True)
            check('write and control/ordered results', rows[4:],
                  [[':', '0'], ['+', 'OK'], [':', '2'], ['$', b'2'.hex()], ['$', own.encode().hex()]])
            message = subscriber.read()
            check('write and control/remote bus delivery', message,
                  [push, [['$', b'message'.hex()], ['$', channel.encode().hex()], ['$', payload.encode().hex()]]])
            query('durable committed prefix', ['*', [[':', '1'], [':', '0']]], 'WAITAOF', 1, 0, 3000)
            query('counter after EXEC', ['$', b'2'.hex()], 'GET', key)

            # One EXEC replaces AOF recording and edits routing metadata. Its
            # final snapshot must contain both writes, including the off span.
            rows = transaction('AOF restart with slot control', [
                ('CONFIG', 'SET', 'appendonly', 'no'), ('INCR', key),
                ('CLUSTER', 'SETSLOT', slot, 'STABLE'), ('CONFIG', 'SET', 'appendonly', 'yes'),
                ('INCR', key), ('CLUSTER', 'MYID'), ('GET', key),
            ])
            check('AOF restart with slot control/results', rows,
                  [['+', 'OK'], [':', '3'], ['+', 'OK'], ['+', 'OK'], [':', '4'],
                   ['$', own.encode().hex()], ['$', b'4'.hex()]])
            query('AOF restart durable prefix', ['*', [[':', '1'], [':', '0']]], 'WAITAOF', 1, 0, 3000)

            # WATCH must abort before any staged Cluster/AOF control is applied.
            other = clients_stack.enter_context(closing(Connection(ports[0], protocol)))
            query('watch counter', ['+', 'OK'], 'WATCH', key)
            query('invalidate watch', [':', '5'], 'INCR', key, client=other)
            query('watched begin', ['+', 'OK'], 'MULTI')
            for command in [('CLUSTER', 'SETSLOT', slot, 'MIGRATING', plain(destination.request('CLUSTER', 'MYID'))),
                            ('CONFIG', 'SET', 'appendonly', 'no'), ('INCR', key)]:
                query('watched queue ' + command[0], ['+', 'QUEUED'], *command)
            query('watched abort', ['*', None] if protocol == 2 else ['_', ''], 'EXEC')
            query('watched counter preserved', ['$', b'5'.hex()], 'GET', key)
            fields = metadata('watched routing remains healthy', observe('post-abort INFO', ('CLUSTER', 'INFO')), True)
            assert fields['cluster_slots_assigned'] == '16384'
            nodes_reply = observe('post-abort NODES', ('CLUSTER', 'NODES'))
            check('watched NODES text reply type', nodes_reply[0], '$' if protocol == 2 else '=')
            nodes = plain(nodes_reply)
            check('watched slot transition absent', f'[{slot}->-' in nodes, False)
            persistence = plain(observe('post-abort persistence', ('INFO', 'persistence')))
            check('watched AOF remains enabled', 'aof_enabled:1\r\n' in persistence, True)
    return dict(checks=checks, failures=failures)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--redis-server', type=Path, required=True)
    parser.add_argument('--modules', type=Path, required=True)
    parser.add_argument('--nazo-server', type=Path)
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    with args.output.open('w') as output:
        summary = run(args, output)
    print(json.dumps(summary, sort_keys=True))
    raise SystemExit(bool(summary['failures']))
