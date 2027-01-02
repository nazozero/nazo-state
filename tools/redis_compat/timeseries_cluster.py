"""Actual three-node Cluster time-series fanout, ACLs and bounded failure replies."""
import argparse
import binascii
from concurrent.futures import ThreadPoolExecutor
from contextlib import ExitStack, closing
from copy import deepcopy
import json
from pathlib import Path
import subprocess
from tempfile import TemporaryDirectory
import time

from persistence import redis_server, plain
from streams import server
from topology import free_port, wait_for
from wire import Connection


def canonical(command, reply):
    # Redis's distributed implementations concatenate independently completed
    # shards. Only the outer keyed result/set is unordered; sample order,
    # labels and every numeric/RESP type remain unchanged. The independent
    # reference runs also reverse GROUPBY sources as shards finish; preserve
    # their exact members while comparing this one metadata field as a set.
    if 'GROUPBY' in command and reply[0] in ('*', '%'):
        reply = deepcopy(reply)
        if reply[0] == '*':
            for row in reply[1]:
                for label in row[1][1][1]:
                    if label[1][0] == ['$', b'__source__'.hex()]:
                        # This fixture's source keys contain no commas.
                        label[1][1][1] = b','.join(sorted(bytes.fromhex(label[1][1][1]).split(b','))).hex()
        else:
            for _, row in reply[1]:
                for name, sources in row[1][2][1]:
                    if name == ['$', b'sources'.hex()]:
                        sources[1].sort(key=repr)
    if command[0] in ('TS.QUERYINDEX', 'TS.QUERYLABELS') and reply[0] in ('*', '~'):
        return [reply[0], sorted(reply[1], key=repr)]
    if command[0] in ('TS.MGET', 'TS.MRANGE', 'TS.MREVRANGE') and reply[0] == '*':
        return ['*', sorted(reply[1], key=lambda row: repr(row[1][0]))]
    return reply


def run(args, output):
    observations = differences = 0
    def check(label, command, expected, actual):
        nonlocal observations, differences
        observations += 1
        equal = canonical(command, expected) == canonical(command, actual)
        differences += not equal
        output.write(json.dumps(dict(case=label, command=command, expected=expected, actual=actual,
                                     equal=equal, raw_equal=expected == actual))+'\n')
        output.flush()

    def scenario(kind, root, version):
        rows = []
        def record(label, client, *command):
            reply = client.request(*command)
            rows.append((label, command, reply))
            return reply
        with ExitStack() as stack:
            ports, clients = [], []
            for index in range(3):
                directory = root/str(index); directory.mkdir(parents=True)
                extra = ['--cluster-enabled', 'yes', '--cluster-bus-port-protected-mode', 'no',
                         '--cluster-port', str(free_port()), '--cluster-node-timeout', '1000',
                         '--cluster-config-file', str(directory/'nodes.conf')]
                reference = kind == 'redis' or kind == 'mixed' and index == 2
                instance = redis_server(args, directory, extra_args=extra) if reference else server(args.nazo_server, directory, extra_args=extra)
                ports.append(stack.enter_context(instance))
                clients.append(stack.enter_context(closing(Connection(ports[-1], version))))
                clients[-1].sock.settimeout(12)
            result = subprocess.run([str(args.redis_server.parent/'redis-cli'), '--cluster', 'create',
                                     *[f'127.0.0.1:{port}' for port in ports], '--cluster-replicas', '0', '--cluster-yes'],
                                    stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=35)
            assert result.returncode == 0, result.stdout.decode()
            wait_for(lambda: all('cluster_state:ok' in plain(c.request('CLUSTER', 'INFO')) for c in clients))
            for index, client in enumerate(clients):
                assert record(f'node{index}/refresh', client, 'TIMESERIES.REFRESHCLUSTER') == ['+', 'OK']
            slots = plain(clients[0].request('CLUSTER', 'SLOTS'))
            def owner(key):
                tag = key.partition('{')[2].partition('}')[0] if '{' in key else key
                slot = binascii.crc_hqx(tag.encode(), 0) & 16383
                port = next(row[2][1] for row in slots if row[0] <= slot <= row[1])
                return clients[ports.index(port)]
            tags = [next(f'shard{index}-{n}' for n in range(1000)
                         if lower <= (binascii.crc_hqx(f'shard{index}-{n}'.encode(), 0) & 16383) <= upper)
                    for index, (lower, upper) in enumerate([(0, 5460), (5461, 10922), (10923, 16383)])]
            base = [f'{{{tag}}}:base' for tag in tags]
            rollup, exact, empty = f'{{{tags[0]}}}:rollup', f'{{{tags[2]}}}:exact', f'{{{tags[1]}}}:empty'
            preview_source = f'{{{tags[2]}}}:preview-source'
            preview = f'{{{tags[2]}}}:preview'
            setup = []
            for index, key in enumerate(base):
                setup.append(('TS.CREATE', key, 'LABELS', 'site', 'base', 'rack', index,
                              'region', 'north' if index != 1 else 'south', f'unique{index}', 'present'))
            setup += [('TS.CREATE', rollup, 'LABELS', 'site', 'rollup', 'region', 'north'),
                      ('TS.CREATERULE', base[0], rollup, 'AGGREGATION', 'sum', 10),
                      ('TS.CREATE', empty, 'LABELS', 'site', 'empty'),
                      ('TS.CREATE', exact, 'LABELS', 'site', 'exact'),
                      ('TS.CREATE', preview_source),
                      ('TS.CREATE', preview, 'LABELS', 'site', 'preview'),
                      ('TS.CREATERULE', preview_source, preview, 'AGGREGATION', 'sum', 1)]
            for command in setup:
                assert record('setup', owner(command[1]), *command)[0] != '-'
            for index, key in enumerate(base):
                for timestamp, value in [(1, 2), (9, 4), (12, 6), (25, 8), (33, 10), (41, 12)]:
                    assert record('sample', owner(key), 'TS.ADD', key, timestamp, value+index)[0] != '-'
            for timestamp, value in [(9007199254740993, 42), (9007199254740997, 84)]:
                assert record('exact sample', owner(exact), 'TS.ADD', exact, timestamp, value)[0] != '-'
            # Only the open bucket has a large timestamp. The destination's
            # lastTimestamp remains zero until a second bucket starts.
            assert record('open bucket', owner(preview_source), 'TS.ADD', preview_source,
                          9007199254740993, 42)[0] != '-'
            queries = [
                ('TS.QUERYINDEX', 'site=base'),
                ('TS.QUERYINDEX', 'site=(base,rollup)', 'rack!=(1)'),
                ('TS.MGET', 'WITHLABELS', 'FILTER', 'site=base'),
                ('TS.MGET', 'SELECTED_LABELS', 'rack', 'missing', 'FILTER', 'site=base'),
                ('TS.MGET', 'LATEST', 'WITHLABELS', 'FILTER', 'site=(base,rollup)'),
                ('TS.MGET', 'FILTER', 'site=empty'),
                ('TS.MRANGE', '-', '+', 'WITHLABELS', 'FILTER', 'site=base'),
                ('TS.MRANGE', 0, 50, 'AGGREGATION', 'sum', 10, 'FILTER', 'site=base'),
                ('TS.MRANGE', 0, 50, 'AGGREGATION', 'sum,avg', 10, 'EMPTY', 'FILTER', 'site=base'),
                ('TS.MREVRANGE', '-', '+', 'COUNT', 2, 'FILTER', 'site=base'),
                ('TS.MRANGE', '-', '+', 'FILTER_BY_VALUE', 3, 9, 'COUNT', 2, 'FILTER', 'site=base'),
                ('TS.MRANGE', '-', '+', 'LATEST', 'FILTER', 'site=rollup'),
                ('TS.MRANGE', 0, 50, 'WITHLABELS', 'AGGREGATION', 'sum', 10, 'FILTER', 'site=base', 'GROUPBY', 'region', 'REDUCE', 'sum'),
                ('TS.MGET', 'FILTER', 'site=exact'),
                ('TS.MGET', 'LATEST', 'FILTER', 'site=preview'),
                ('TS.MRANGE', '-', '+', 'LATEST', 'FILTER', 'site=preview'),
                ('TS.MRANGE', '-', '+', 'FILTER', 'site=exact'),
                ('TS.MREVRANGE', '-', '+', 'COUNT', 1, 'FILTER', 'site=exact'),
                ('TS.MRANGE', 9007199254740993, 9007199254741001, 'ALIGN', 9007199254740993,
                 'AGGREGATION', 'sum', 4, 'FILTER', 'site=exact'),
                ('TS.QUERYLABELS', 'LABELS'), ('TS.QUERYLABELS', 'VALUES', 'site'),
                ('TS.QUERYLABELS', 'LABELS', 'FILTER', 'site=base'),
            ]
            for coordinator in (0, 1):
                for command in queries:
                    record(f'node{coordinator}/query', clients[coordinator], *command)
            for command in [('MULTI',), ('TS.MGET', 'FILTER', 'site=base'), ('EXEC',)]:
                record('blocked context', clients[0], *command)
            for client in clients:
                assert client.request('ACL', 'SETUSER', 'viewer', 'on', 'nopass', 'resetkeys', f'%R~{{{tags[0]}}}:*',
                                      '+ts.queryindex', '+ts.querylabels', '+ts.mget', '+ts.mrange') == ['+', 'OK']
                assert client.request('ACL', 'SETUSER', 'selector', 'on', 'nopass', 'resetkeys', '-@all', '+ts.mget',
                                      f'(-@all %R~{{{tags[0]}}}:*)') == ['+', 'OK']
            with closing(Connection(ports[0], version)) as viewer:
                viewer.sock.settimeout(12)
                record('viewer auth', viewer, 'AUTH', 'viewer', 'ignored')
                for command in [('TS.QUERYINDEX', 'site=base'), ('TS.MGET', 'FILTER', 'site=base'),
                                ('TS.MRANGE', '-', '+', 'FILTER', 'site=base'), ('TS.MGET', 'FILTER', 'site=rollup'),
                                ('TS.QUERYLABELS', 'LABELS'), ('TS.QUERYLABELS', 'VALUES', 'site')]:
                    record('key ACL', viewer, *command)
                record('selector auth', viewer, 'AUTH', 'selector', 'ignored')
                record('separate selector key grants', viewer, 'TS.MGET', 'FILTER', 'site=rollup')
            # Use valid, fully covered long-form topology on real Cluster nodes.
            # Invalid topology requests leave the current shard map intact.
            for tail in (['invalid'], ['HASHFUNC', 'CRC16', 'NUMSLOTS', 16384]):
                record('invalid cluster arguments', clients[0], 'TIMESERIES.CLUSTERSET', *tail)
            record('query after invalid topology', clients[0], 'TS.MGET', 'FILTER', 'site=base')
            # The short form is intentionally not sent to reference builds that
            # lack the optional server slot-range API.
            for client in clients:
                assert client.request('CONFIG', 'SET', 'requirepass', 'cluster-test') == ['+', 'OK']
            own = plain(clients[0].request('CLUSTER', 'MYID'))
            command = ['TIMESERIES.CLUSTERSET', 'HASHFUNC', 'CRC16', 'NUMSLOTS', 16384, 'MYID', own, 'RANGES', len(slots)]
            for lower, upper, master, *replicas in slots:
                command += ['SHARD', master[2], 'SLOTRANGE', lower, upper, 'ADDR', f'cluster-test@127.0.0.1:{master[1]}', 'MASTER']
            reply = clients[0].request(*command)
            # Runtime node IDs and ports are transport fixtures, not compared.
            rows.append(('explicit topology', ('TIMESERIES.CLUSTERSET',), reply))
            record('explicit topology actually queries', clients[0], 'TS.MGET', 'FILTER', 'site=base')
            record('refresh extra args accepted', clients[0], 'TIMESERIES.REFRESHCLUSTER', 'ignored')
            record('automatic topology uses configured auth', clients[0], 'TS.MGET', 'FILTER', 'site=base')
            if args.failures:
                try: clients[2].request('SHUTDOWN', 'NOSAVE', 'NOW')
                except (EOFError, ConnectionResetError): pass
                with closing(Connection(ports[0])) as query, ThreadPoolExecutor() as pool:
                    query.request('AUTH', 'cluster-test'); query.sock.settimeout(12)
                    began = time.monotonic()
                    pending = pool.submit(query.request, 'TS.MGET', 'FILTER', 'site=base')
                    time.sleep(.02)
                    record('unresponsive shard does not block PING', clients[0], 'PING')
                    response = pending.result(12)
                    rows.append(('unavailable shard returns an error', ('failure',), ['#', 't' if response[0] == '-' else 'f']))
                    rows.append(('request deadline is bounded', ('deadline',), ['#', 't' if time.monotonic()-began < 8 else 'f']))
                    output.write(json.dumps(dict(case=kind+f'/RESP{version}/failure-raw', response=response,
                                                 seconds=time.monotonic()-began))+'\n'); output.flush()
        return rows

    for version in (2, 3):
        with TemporaryDirectory() as temporary:
            root = Path(temporary)
            expected = scenario('redis', root/'redis', version)
            kinds = ['nazo', 'mixed'] if args.nazo_server else []
            for kind in kinds:
                actual = scenario(kind, root/kind, version)
                for index, (e, a) in enumerate(zip(expected, actual, strict=True)):
                    assert e[:2] == a[:2], (e, a)
                    check(f'{kind}/RESP{version}/{index}/{e[0]}', e[1], e[2], a[2])
            if not kinds:
                for index, row in enumerate(expected):
                    check(f'reference/RESP{version}/{index}/{row[0]}', row[1], row[2], row[2])
    return dict(observations=observations, differences=differences)


if __name__ == '__main__':
    parser = argparse.ArgumentParser()
    parser.add_argument('--redis-server', required=True, type=Path)
    parser.add_argument('--modules', required=True, type=Path)
    parser.add_argument('--nazo-server', type=Path)
    parser.add_argument('--output', required=True, type=Path)
    parser.add_argument('--failures', action='store_true')
    args = parser.parse_args()
    with args.output.open('w') as output:
        result = run(args, output)
    print(json.dumps(result, sort_keys=True))
    if result['differences']:
        raise SystemExit(1)
