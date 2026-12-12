"""Classic slot transfer preconditions and retained-key views on owned clusters."""
import argparse
import binascii
from concurrent.futures import ThreadPoolExecutor
from contextlib import ExitStack, closing
import json
from pathlib import Path
import subprocess
from tempfile import TemporaryDirectory
from threading import Barrier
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
                     '--enable-debug-command', 'yes']
            instance = (redis_server(args, directory, extra_args=extra) if mode == 'redis'
                        else server(args.nazo_server, directory, durability, extra_args=extra))
            ports.append(stack.enter_context(instance))
        created = subprocess.run([str(args.redis_server.parent / 'redis-cli'), '--cluster', 'create',
                                  *[f'127.0.0.1:{port}' for port in ports],
                                  '--cluster-replicas', '0', '--cluster-yes'],
                                 stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=35)
        assert created.returncode == 0, created.stdout.decode()
        used = set()
        for protocol in (2, 3):
          with ExitStack() as clients_stack:
            clients = [clients_stack.enter_context(closing(Connection(port, protocol))) for port in ports]
            wait_for(lambda: all('cluster_state:ok' in plain(c.request('CLUSTER', 'INFO')) for c in clients))
            ids = [plain(c.request('CLUSTER', 'MYID')) for c in clients]
            source, destination = clients[:2]

            def check(label, actual, expected):
                nonlocal checks, failures
                checks += 1
                equal = actual == expected
                failures += not equal
                output.write(json.dumps(dict(mode=mode, protocol=protocol, case=label,
                                             actual=actual, expected=expected, equal=equal)) + '\n')
                output.flush()
                return actual

            def query(client, label, expected, *command):
                return check(label, client.request(*command), expected)

            def fresh():
                for index in range(100000):
                    tag = f'classic-slot-{index}'
                    slot = binascii.crc_hqx(tag.encode(), 0) & 16383
                    if slot < 5461 and slot not in used:
                        used.add(slot)
                        return slot, '{' + tag + '}:key'
                raise AssertionError('no fresh source slot')

            def retained(slot):
                return ['-', f"ERR Can't assign hashslot {slot} to a different node while I still hold keys for this hash slot."]

            def moved(slot):
                return ['-', f'MOVED {slot} 127.0.0.1:{ports[1]}']

            def finish_handoff(slot, key, label):
                for client in clients[1:]:
                    query(client, label + '/publish owner', ['+', 'OK'], 'CLUSTER', 'SETSLOT', slot, 'NODE', ids[1])
                query(source, label + '/source redirect', moved(slot), 'GET', key)
                query(source, label + '/source empty', [':', '0'], 'CLUSTER', 'COUNTKEYSINSLOT', slot)
                query(destination, label + '/destination accepts write', ['+', 'OK'], 'SET', key, 'destination')
                query(destination, label + '/destination value', ['$', b'destination'.hex()], 'GET', key)

            def cluster_info(client):
                return dict(line.split(':', 1) for line in plain(client.request('CLUSTER', 'INFO')).splitlines()
                            if ':' in line)

            def epochs(client):
                rows = [line.split() for line in plain(client.request('CLUSTER', 'NODES')).splitlines()]
                known = {row[0]: int(row[6]) for row in rows}
                return [known[node] for node in ids]

            slot, key = fresh()
            before = epochs(source)
            query(source, 'epoch/same owner', ['+', 'OK'], 'CLUSTER', 'SETSLOT', slot, 'NODE', ids[0])
            check('epoch/same owner preserves every config epoch', epochs(source), before)
            query(source, 'epoch/start migration', ['+', 'OK'], 'CLUSTER', 'SETSLOT', slot, 'MIGRATING', ids[1])
            query(destination, 'epoch/start import', ['+', 'OK'], 'CLUSTER', 'SETSLOT', slot, 'IMPORTING', ids[0])
            query(source, 'epoch/source closes empty migration', ['+', 'OK'], 'CLUSTER', 'SETSLOT', slot, 'NODE', ids[1])
            check('epoch/foreign owner preserves every config epoch', epochs(source), before)

            # The destination has not closed its import, so its ordinary gossip
            # still omits the slot. The source must keep the acknowledged owner
            # throughout that window instead of returning CLUSTERDOWN.
            start = time.monotonic()
            received = int(cluster_info(source)['cluster_stats_messages_received'])
            wait_for(lambda: time.monotonic() - start >= .6 and
                     int(cluster_info(source)['cluster_stats_messages_received']) >= received + 4, timeout=8)
            observed = cluster_info(source)
            output.write(json.dumps(dict(mode=mode, protocol=protocol, observation='gossip before import completion',
                                         started_monotonic=start, observed_monotonic=time.monotonic(),
                                         received_before=received,
                                         received_after=int(observed['cluster_stats_messages_received']))) + '\n')
            output.flush()
            check('epoch/coverage survives withdrawing gossip', int(observed['cluster_slots_assigned']), 16384)
            check('epoch/cluster stays available during handoff', observed['cluster_state'], 'ok')
            query(source, 'epoch/source keeps acknowledged redirect', moved(slot), 'GET', key)

            destination_info = cluster_info(destination)
            own_epoch = int(destination_info['cluster_my_epoch'])
            current_epoch = int(destination_info['cluster_current_epoch'])
            expected_epoch = current_epoch + 1 if own_epoch == 0 or own_epoch != current_epoch else own_epoch
            query(destination, 'epoch/destination closes import', ['+', 'OK'], 'CLUSTER', 'SETSLOT', slot, 'NODE', ids[1])
            check('epoch/only import completion may bump local epoch',
                  int(cluster_info(destination)['cluster_my_epoch']), expected_epoch)
            finish_handoff(slot, key, 'epoch/completed')
            check('epoch/repeated self assignment preserves epoch',
                  int(cluster_info(destination)['cluster_my_epoch']), expected_epoch)
            if args.scope == 'epochs':
                continue

            slot, key = fresh()
            integer_error = ['-', 'ERR value is not an integer or out of range']
            for count in ('bad', '-0', '+1', '01', '9223372036854775808'):
                query(source, 'invalid count/' + count, integer_error, 'CLUSTER', 'GETKEYSINSLOT', slot, count)
            query(source, 'negative count', ['-', 'ERR Invalid slot or number of keys'], 'CLUSTER', 'GETKEYSINSLOT', slot, -1)
            for invalid in ('bad', '-0', '+1', '01', '9223372036854775808'):
                query(source, 'invalid count slot/' + invalid, integer_error, 'CLUSTER', 'COUNTKEYSINSLOT', invalid)
                query(source, 'invalid scan slot/' + invalid, integer_error, 'CLUSTER', 'GETKEYSINSLOT', invalid, 1)
            for invalid in (-1, 16384):
                query(source, 'out of range count slot', ['-', 'ERR Invalid slot'], 'CLUSTER', 'COUNTKEYSINSLOT', invalid)
                query(source, 'out of range scan slot', ['-', 'ERR Invalid slot or number of keys'], 'CLUSTER', 'GETKEYSINSLOT', invalid, 1)
            for invalid in ('bad', '-0', '+1', '01', '9223372036854775808', -1, 16384):
                query(source, 'invalid handoff slot/' + str(invalid), ['-', 'ERR Invalid or out of range slot'],
                      'CLUSTER', 'SETSLOT', invalid, 'STABLE')
            query(source, 'empty scan maximum count', ['*', []], 'CLUSTER', 'GETKEYSINSLOT', slot, '9223372036854775807')
            query(source, 'create retained key', ['+', 'OK'], 'SET', key, 'retained')
            query(source, 'retained count', [':', '1'], 'CLUSTER', 'COUNTKEYSINSLOT', slot)
            query(source, 'retained scan', ['*', [['$', key.encode().hex()]]], 'CLUSTER', 'GETKEYSINSLOT', slot, 1)
            query(source, 'zero scan count', ['*', []], 'CLUSTER', 'GETKEYSINSLOT', slot, 0)
            query(source, 'reject nonempty handoff', retained(slot), 'CLUSTER', 'SETSLOT', slot, 'NODE', ids[1])
            query(source, 'rejection preserves source', ['$', b'retained'.hex()], 'GET', key)
            query(source, 'reject owned import', ['-', f"ERR I'm already the owner of hash slot {slot}"],
                  'CLUSTER', 'SETSLOT', slot, 'IMPORTING', ids[1])
            query(source, 'same owner remains allowed', ['+', 'OK'], 'CLUSTER', 'SETSLOT', slot, 'NODE', ids[0])
            query(source, 'begin deleting transaction', ['+', 'OK'], 'MULTI')
            for command in [('DEL', key), ('CLUSTER', 'COUNTKEYSINSLOT', slot),
                            ('CLUSTER', 'GETKEYSINSLOT', slot, 1), ('CLUSTER', 'SETSLOT', slot, 'NODE', ids[1])]:
                query(source, 'queue delete and handoff', ['+', 'QUEUED'], *command)
            query(source, 'staged deletion permits handoff', ['*', [[':', '1'], [':', '0'], ['*', []], ['+', 'OK']]], 'EXEC')
            finish_handoff(slot, key, 'deleted')

            slot, key = fresh()
            query(source, 'begin creating transaction', ['+', 'OK'], 'MULTI')
            for command in [('SET', key, 'staged'), ('CLUSTER', 'COUNTKEYSINSLOT', slot),
                            ('CLUSTER', 'GETKEYSINSLOT', slot, 1), ('CLUSTER', 'SETSLOT', slot, 'NODE', ids[1]), ('GET', key)]:
                query(source, 'queue create and handoff', ['+', 'QUEUED'], *command)
            query(source, 'staged creation rejects handoff',
                  ['*', [['+', 'OK'], [':', '1'], ['*', [['$', key.encode().hex()]]], retained(slot), ['$', b'staged'.hex()]]], 'EXEC')
            query(source, 'begin replacing transaction', ['+', 'OK'], 'MULTI')
            for command in [('DEL', key), ('SET', key, 'replacement'), ('CLUSTER', 'COUNTKEYSINSLOT', slot),
                            ('CLUSTER', 'GETKEYSINSLOT', slot, 2)]:
                query(source, 'queue delete and recreate', ['+', 'QUEUED'], *command)
            query(source, 'staged recreate counted once',
                  ['*', [[':', '1'], ['+', 'OK'], [':', '1'], ['*', [['$', key.encode().hex()]]]]], 'EXEC')
            query(source, 'delete before ordinary handoff', [':', '1'], 'DEL', key)
            query(source, 'empty ordinary handoff', ['+', 'OK'], 'CLUSTER', 'SETSLOT', slot, 'NODE', ids[1])
            finish_handoff(slot, key, 'ordinary')

            slot, key = fresh()
            query(source, 'pause active expiry', ['+', 'OK'], 'DEBUG', 'SET-ACTIVE-EXPIRE', 0)
            query(source, 'create expiring key', ['+', 'OK'], 'SET', key, 'expired', 'PX', 20)
            time.sleep(.06)
            query(source, 'expired retained count', [':', '1'], 'CLUSTER', 'COUNTKEYSINSLOT', slot)
            query(source, 'expired retained scan', ['*', [['$', key.encode().hex()]]], 'CLUSTER', 'GETKEYSINSLOT', slot, 1)
            query(source, 'expired retained key blocks handoff', retained(slot), 'CLUSTER', 'SETSLOT', slot, 'NODE', ids[1])
            query(source, 'begin expiry observation', ['+', 'OK'], 'MULTI')
            for command in [('GET', key), ('CLUSTER', 'COUNTKEYSINSLOT', slot),
                            ('CLUSTER', 'GETKEYSINSLOT', slot, 1), ('CLUSTER', 'SETSLOT', slot, 'NODE', ids[1])]:
                query(source, 'queue expiry observation and handoff', ['+', 'QUEUED'], *command)
            null = ['$', None] if protocol == 2 else ['_', '']
            query(source, 'observed expiry permits handoff', ['*', [null, [':', '0'], ['*', []], ['+', 'OK']]], 'EXEC')
            query(source, 'resume active expiry', ['+', 'OK'], 'DEBUG', 'SET-ACTIVE-EXPIRE', 1)
            finish_handoff(slot, key, 'expired')

            # A write admitted before the transfer either wins and prevents the
            # transfer, or sees its MOVED response. Both commands succeeding
            # would strand an acknowledged write at the previous owner.
            with closing(Connection(ports[0], protocol)) as writer, ThreadPoolExecutor(2) as pool:
                for trial in range(16):
                    slot, key = fresh()
                    ready = Barrier(3)
                    def race(client, *command):
                        ready.wait(timeout=4)
                        return client.request(*command)
                    write = pool.submit(race, writer, 'SET', key, 'raced')
                    transfer = pool.submit(race, source, 'CLUSTER', 'SETSLOT', slot, 'NODE', ids[1])
                    ready.wait(timeout=4)
                    written, changed = write.result(timeout=4), transfer.result(timeout=4)
                    valid = ((written == ['+', 'OK'] and changed == retained(slot))
                             or (written == moved(slot) and changed == ['+', 'OK']))
                    check(f'concurrent write and handoff/{trial}',
                          dict(valid=valid, write=written, transfer=changed),
                          dict(valid=True, write=written, transfer=changed))
                    if changed == ['+', 'OK']:
                        finish_handoff(slot, key, f'concurrent/{trial}')
                    else:
                        query(source, 'accepted concurrent write remains readable', ['$', b'raced'.hex()], 'GET', key)
                        query(source, 'remove accepted concurrent write', [':', '1'], 'DEL', key)
    return dict(checks=checks, failures=failures)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--redis-server', type=Path, required=True)
    parser.add_argument('--modules', type=Path, required=True)
    parser.add_argument('--nazo-server', type=Path)
    parser.add_argument('--output', type=Path, required=True)
    parser.add_argument('--scope', choices=('all', 'epochs'), default='all')
    args = parser.parse_args()
    with args.output.open('w') as output:
        summary = run(args, output)
    print(json.dumps(summary, sort_keys=True))
    raise SystemExit(bool(summary['failures']))
