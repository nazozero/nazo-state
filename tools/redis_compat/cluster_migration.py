"""Owned three-node atomic slot migration, live writes, module data and cleanup."""
import argparse
import binascii
from concurrent.futures import ThreadPoolExecutor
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
    def check(label, actual, expected):
        nonlocal checks, failures
        checks += 1
        equal = actual == expected
        failures += not equal
        output.write(json.dumps(dict(case=label, actual=actual, expected=expected, equal=equal))+'\n')
        output.flush()
    modes = ['redis'] + (['nazo'] if args.nazo_server else [])
    for mode in modes:
      with TemporaryDirectory() as temporary, ExitStack() as stack:
        root = Path(temporary)
        ports, clients = [], []
        for node in range(3):
            directory = root/str(node); directory.mkdir()
            extra = ['--cluster-enabled', 'yes', '--cluster-bus-port-protected-mode', 'no',
                     '--cluster-port', str(free_port()), '--cluster-node-timeout', '1000',
                     '--cluster-config-file', str(directory/'nodes.conf')]
            is_redis = mode == 'redis'
            instance = redis_server(args, directory, extra_args=extra) if is_redis else server(args.nazo_server, directory, extra_args=extra)
            ports.append(stack.enter_context(instance))
            clients.append(stack.enter_context(closing(Connection(ports[-1]))))
            clients[-1].sock.settimeout(15)
        created = subprocess.run([str(args.redis_server.parent/'redis-cli'), '--cluster', 'create',
                                  *[f'127.0.0.1:{port}' for port in ports], '--cluster-replicas', '0', '--cluster-yes'],
                                 stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=35)
        assert created.returncode == 0, created.stdout.decode()
        wait_for(lambda: all('cluster_state:ok' in plain(c.request('CLUSTER', 'INFO')) for c in clients))
        ids = [plain(c.request('CLUSTER', 'MYID')) for c in clients]
        check(mode+'/empty status', clients[0].request('CLUSTER', 'MIGRATION', 'STATUS', 'ALL'), ['*', []])
        for sequence, (source, dest) in enumerate([(0, 2), (2, 1)]):
            if sequence == 0:
                tag = next(f'asm-{i}' for i in range(10000) if binascii.crc_hqx(f'asm-{i}'.encode(), 0)&16383 < 5461)
                slot = binascii.crc_hqx(tag.encode(), 0)&16383
                key = '{'+tag+'}:'
                setup = [('SET', key+'counter', 0), ('SET', key+'string', b'\x00a\xff'),
                         ('RPUSH', key+'list', 'a', 'b', 'c'), ('HSET', key+'hash', 'f', 'v'),
                         ('SADD', key+'set', 'a', 'b'), ('ZADD', key+'zset', 1.5, 'member'),
                         ('XADD', key+'stream', '1-0', 'f', 'v'),
                         ('JSON.SET', key+'json', '$', '{"a":[1,2]}'),
                         ('TS.ADD', key+'ts', 5, 7), ('BF.ADD', key+'bf', 'present'),
                         ('VADD', key+'vector', 'VALUES', 2, 1, 2, 'v'),
                         ('BLESS', 'SET', key+'string', 'NO-EVICT'), ('PEXPIRE', key+'string', 120000)]
                for command in setup:
                    reply = clients[source].request(*command)
                    check(mode+'/setup/'+command[0], reply[0] == '-', False)
            # A subsequent import must start from the new owner's epoch.
            # Bus publication and observation by a third node are asynchronous.
            if sequence:
                wait_for(lambda: clients[dest].request('GET', key+'counter') ==
                         ['-', f'MOVED {slot} 127.0.0.1:{ports[source]}'])
            before = clients[source].request('GET', key+'counter')
            baseline = int(plain(before))
            migration = clients[dest].request('CLUSTER', 'MIGRATION', 'IMPORT', slot, slot)
            check(f'{mode}/{sequence}/task id', migration[0] == '$' and len(plain(migration)) == 40, True)
            if migration[0] != '$':
                continue
            task = plain(migration)
            def increments():
                with ExitStack() as workers:
                    peers = [workers.enter_context(closing(Connection(port))) for port in ports]
                    for peer in peers:peer.sock.settimeout(15)
                    target = source
                    for _ in range(100):
                        reply = peers[target].request('INCR', key+'counter')
                        if reply[0] == '-' and reply[1].startswith('MOVED '):
                            target = ports.index(int(reply[1].rsplit(':',1)[1]))
                            reply = peers[target].request('INCR', key+'counter')
                        assert reply[0] == ':', reply
            with ThreadPoolExecutor(1) as pool:
                writer = pool.submit(increments)
                deadline = time.monotonic()+20
                states = []
                while time.monotonic() < deadline:
                    reply = clients[dest].request('CLUSTER', 'MIGRATION', 'STATUS', 'ID', task)
                    value = plain(reply)
                    if not isinstance(value, list) or not value:
                        raise AssertionError(reply)
                    status = dict(zip(value[0][::2], value[0][1::2]))
                    if not states or states[-1]['state'] != status['state']:
                        states.append(status)
                    if status['state'] == 'completed':
                        break
                    if status['state'] in ('failed', 'canceled'):
                        raise AssertionError(status)
                    time.sleep(.02)
                output.write(json.dumps(dict(case=f'{mode}/{sequence}/raw status', states=states))+'\n')
                check(f'{mode}/{sequence}/complete', status['state'], 'completed')
                writer.result(20)
            wait_for(lambda: clients[dest].request('GET', key+'counter')[0] == '$')
            check(f'{mode}/{sequence}/counter', plain(clients[dest].request('GET', key+'counter')), str(baseline+100))
            check(f'{mode}/{sequence}/source redirect', clients[source].request('GET', key+'counter'), ['-',f'MOVED {slot} 127.0.0.1:{ports[dest]}'])
            wait_for(lambda: plain(clients[source].request('CLUSTER', 'COUNTKEYSINSLOT', slot)) == 0)
            check(f'{mode}/{sequence}/source trimmed', plain(clients[source].request('CLUSTER', 'COUNTKEYSINSLOT', slot)), 0)
            queries = [(('LRANGE', key+'list', 0, -1), ['a','b','c']),
                       (('HGETALL', key+'hash'), ['f','v']), (('SCARD', key+'set'), 2),
                       (('ZRANGE', key+'zset', 0, -1, 'WITHSCORES'), ['member','1.5']),
                       (('XLEN', key+'stream'), 1), (('JSON.GET', key+'json'), '{"a":[1,2]}'),
                       (('TS.GET', key+'ts'), [5,'7']), (('BF.EXISTS', key+'bf', 'present'), 1),
                       (('VCARD', key+'vector'), 1), (('BLESS', 'GET', key+'string'), ['NO-EVICT'])]
            for query, expected in queries:
                check(f'{mode}/{sequence}/'+query[0], plain(clients[dest].request(*query)), expected)
            ttl = plain(clients[dest].request('PTTL', key+'string'))
            check(f'{mode}/{sequence}/absolute ttl preserved', 0 < ttl <= 120000, True)
            check(f'{mode}/{sequence}/completed cancel', clients[dest].request('CLUSTER', 'MIGRATION', 'CANCEL', 'ID', task), [':','0'])
    return dict(checks=checks, failures=failures)


if __name__ == '__main__':
    parser = argparse.ArgumentParser()
    parser.add_argument('--redis-server', required=True, type=Path)
    parser.add_argument('--modules', required=True, type=Path)
    parser.add_argument('--nazo-server', type=Path)
    parser.add_argument('--output', required=True, type=Path)
    args = parser.parse_args()
    with args.output.open('w') as output:
        result = run(args, output)
    print(json.dumps(result, sort_keys=True))
    if result['failures']:
        raise SystemExit(1)
