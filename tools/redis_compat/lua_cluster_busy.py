"""Finite scripts, cluster routing precedence and WATCH at a migration boundary."""
import argparse
from concurrent.futures import ThreadPoolExecutor
from contextlib import ExitStack
from copy import deepcopy
import json
from pathlib import Path
import subprocess
from tempfile import TemporaryDirectory
import time

from lua_busy import delay
from replica import process
from topology import free_port, request, wait_for
from wire import Connection


def run(redis, cli, candidate=None, mode=None):
    rows = []
    with ExitStack() as stack:
        root = Path(stack.enter_context(TemporaryDirectory()))
        ports = [free_port() for _ in range(3)]
        buses = [free_port() for _ in ports]
        for index, (port, bus) in enumerate(zip(ports, buses)):
            common = ['--cluster-enabled', 'yes', '--cluster-port', str(bus),
                      '--cluster-bus-port-protected-mode', 'no',
                      '--cluster-config-file', str(root / f'node{index}.conf'),
                      '--cluster-node-timeout', '2000']
            if candidate and index == 0:
                command = [candidate, f'127.0.0.1:{port}', '12']
                if mode:
                    command += [str(root / 'candidate'), mode]
                command += common
            else:
                command = [redis, '--bind', '127.0.0.1', '--port', str(port),
                           '--save', '', '--appendonly', 'no', *common]
            process(stack, command, root)
            wait_for(lambda: request(port, 'PING') == ['+', 'PONG'])
        created = subprocess.run(
            [cli, '--cluster', 'create', *[f'127.0.0.1:{port}' for port in ports],
             '--cluster-replicas', '0', '--cluster-yes'],
            stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=35,
        )
        assert created.returncode == 0, created.stdout.decode()
        wait_for(lambda: all(b'cluster_state:ok' in bytes.fromhex(
            request(port, 'CLUSTER', 'INFO')[1]) for port in ports))
        ids = [bytes.fromhex(request(port, 'CLUSTER', 'MYID')[1]).decode() for port in ports]
        key = next(f'{{busy:{i}}}:present' for i in range(100)
                   if int(request(ports[0], 'CLUSTER', 'KEYSLOT', f'{{busy:{i}}}:present')[1]) < 5461)
        remote = next(f'{{busy:{i}}}:remote' for i in range(100)
                      if 5461 <= int(request(ports[0], 'CLUSTER', 'KEYSLOT', f'{{busy:{i}}}:remote')[1]) < 10923)
        missing = key.replace('present', 'missing')
        expiring = key.replace('present', 'expiring')
        slot = int(request(ports[0], 'CLUSTER', 'KEYSLOT', key)[1])
        remote_slot = int(request(ports[0], 'CLUSTER', 'KEYSLOT', remote)[1])
        for version in (2, 3):
            control = stack.enter_context(_connection(ports[0], version))
            worker = stack.enter_context(_connection(ports[0], version))
            watcher = stack.enter_context(_connection(ports[0], version))
            pool = stack.enter_context(ThreadPoolExecutor(max_workers=1))

            def query(client, *args):
                reply = client.request(*args)
                rows.append([version, list(args), reply])
                return reply

            def busy(source):
                future = pool.submit(worker.request, 'EVAL', source, 0)
                until = time.monotonic() + 3
                while time.monotonic() < until:
                    value = control.request('PING')
                    if value[0] == '-' and value[1].startswith('BUSY '):
                        rows.append([version, ['entered BUSY'], value])
                        return future
                    assert not future.done(), ('BUSY was not observable', future.result())
                    time.sleep(.002)
                raise AssertionError('finite script did not reach BUSY')

            def complete(future, label):
                value = future.result(timeout=4)
                rows.append([version, [label], value])

            def transaction_result():
                query(watcher, 'MULTI')
                query(watcher, 'PING')
                query(watcher, 'EXEC')

            query(control, 'CONFIG', 'SET', 'lua-time-limit', 15)
            query(control, 'SET', key, 'value')
            future = busy(delay(.35) + 'return 1')
            for command in [('GET', key), ('GET', remote), ('MGET', key, remote),
                            ('WATCH', remote), ('WATCH', key, remote), ('GET',),
                            ('SELECT', 1), ('CLUSTER', 'KEYSLOT', key)]:
                query(watcher, *command)
            complete(future, 'metadata before BUSY')
            query(watcher, 'UNWATCH')

            assert request(ports[0], 'CLUSTER', 'SETSLOT', remote_slot, 'IMPORTING', ids[1]) == ['+', 'OK']
            query(watcher, 'ASKING')
            future = busy(delay(.3) + 'return 5')
            query(watcher, 'GET', remote)
            query(watcher, 'GET', remote)
            complete(future, 'BUSY consumes one-shot ASKING')
            query(watcher, 'ASKING')
            query(watcher, 'MGET', remote, remote + ':missing')
            assert request(ports[0], 'CLUSTER', 'SETSLOT', remote_slot, 'STABLE') == ['+', 'OK']

            assert request(ports[1], 'CLUSTER', 'SETSLOT', slot, 'IMPORTING', ids[0]) == ['+', 'OK']
            assert request(ports[0], 'CLUSTER', 'SETSLOT', slot, 'MIGRATING', ids[1]) == ['+', 'OK']
            future = busy(delay(.45) + 'return 2')
            for command in [('GET', missing), ('GET', key), ('MGET', key, missing),
                            ('WATCH', missing), ('WATCH', key, missing), ('WATCH', key),
                            ('SPUBLISH', missing, 'channel-is-not-a-database-key')]:
                query(watcher, *command)
            complete(future, 'migration before BUSY')
            transaction_result()

            for before, after, label in [
                ('', f"redis.call('DEL','{key}');", 'later deletion invalidates routed WATCH'),
                (f"redis.call('SET','{key}','new');", '', 'earlier write precedes routed WATCH'),
            ]:
                # Recreate the fixture while the slot is stable, then restore
                # the same migration boundary before the script starts.
                assert request(ports[0], 'CLUSTER', 'SETSLOT', slot, 'STABLE') == ['+', 'OK']
                query(control, 'SET', key, 'value')
                assert request(ports[0], 'CLUSTER', 'SETSLOT', slot, 'MIGRATING', ids[1]) == ['+', 'OK']
                future = busy(before + delay(.3) + after + 'return 3')
                query(watcher, 'WATCH', key)
                complete(future, label)
                transaction_result()

            query(watcher, 'MULTI')
            query(watcher, 'GET', key)
            future = busy(f"redis.call('DEL','{key}');" + delay(.3) + 'return 6')
            query(watcher, 'EXEC')
            query(watcher, 'DISCARD')
            complete(future, 'EXEC routes its queued keys again')

            assert request(ports[0], 'CLUSTER', 'SETSLOT', slot, 'STABLE') == ['+', 'OK']
            query(control, 'SET', expiring, 'short', 'PX', 80)
            assert request(ports[0], 'CLUSTER', 'SETSLOT', slot, 'MIGRATING', ids[1]) == ['+', 'OK']
            future = busy(delay(.3) + 'return 4')
            time.sleep(.1)
            query(watcher, 'WATCH', expiring)
            complete(future, 'expired key migration lookup')
            transaction_result()
            assert request(ports[0], 'CLUSTER', 'SETSLOT', slot, 'STABLE') == ['+', 'OK']
            assert request(ports[1], 'CLUSTER', 'SETSLOT', slot, 'STABLE') == ['+', 'OK']
        return rows, ports


def _connection(port, protocol):
    from contextlib import closing
    return closing(Connection(port, protocol))


def canonical(rows, ports):
    rows = deepcopy(rows)
    for _, _, reply in rows:
        if reply[0] == '-' and reply[1].startswith(('MOVED ', 'ASK ', 'EXECABORT ')):
            for index, port in enumerate(ports):
                reply[1] = reply[1].replace(f'127.0.0.1:{port}', f'<node{index}>')
    return rows


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--redis-server', required=True, type=lambda value: Path(value).resolve())
    parser.add_argument('--redis-cli', required=True, type=lambda value: Path(value).resolve())
    parser.add_argument('--nazo-server', type=lambda value: Path(value).resolve())
    args = parser.parse_args()
    expected, reference_ports = run(args.redis_server, args.redis_cli)
    if args.nazo_server is None:
        print(json.dumps({'reference': expected, 'ports': reference_ports}), flush=True)
        return
    checks = differences = 0
    for mode in (None, 'sync-group'):
        actual, ports = run(args.redis_server, args.redis_cli, args.nazo_server, mode)
        left, right = canonical(expected, reference_ports), canonical(actual, ports)
        assert len(left) == len(right)
        for index, (reference, candidate) in enumerate(zip(left, right)):
            checks += 1
            differences += reference != candidate
            print(json.dumps({'mode': mode or 'memory', 'case': index,
                              'reference': expected[index], 'candidate': actual[index],
                              'equal': reference == candidate}), flush=True)
    print(json.dumps({'cluster_busy_observations': checks, 'differences': differences}), flush=True)
    assert differences == 0


if __name__ == '__main__':
    main()
