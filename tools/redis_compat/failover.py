"""Coordinated handoff over real replication links and deliberately delayed ACKs."""
import argparse
from concurrent.futures import ThreadPoolExecutor
from contextlib import closing
import json
from pathlib import Path
import socket
from tempfile import TemporaryDirectory
import time

from persistence import redis_server, plain
from replication_offsets import Replica, eventually, info, offset
from streams import server
from wire import Connection
from client_replies import frame


def run(args, output):
    count = differences = 0
    def check(label, expected, actual):
        nonlocal count, differences
        count += 1
        equal = expected == actual
        differences += not equal
        output.write(json.dumps(dict(case=label, equal=equal, expected=expected, actual=actual))+'\n')
        output.flush()
    def instance(kind, directory, extra=()):
        directory.mkdir()
        return redis_server(args, directory, extra_args=extra) if kind == 'redis' else server(args.nazo_server, directory, args.mode, extra_args=extra)
    def handoff(source, target, directory, version):
        result = []
        def q(c, label, *command):
            result.append((label, c.request(*command)))
        with instance(source, directory/'source') as sp, instance(target, directory/'target') as tp:
            with closing(Connection(sp, version)) as s, closing(Connection(tp, version)) as t:
                q(s, 'seed', 'SET', 'initial', 'preserved')
                q(t, 'follow source', 'REPLICAOF', '127.0.0.1', sp)
                assert eventually(lambda: info(t).get('master_link_status') == 'up', 10), info(t)
                assert s.request('SET', 'warm-cursor', 'acknowledged') == ['+', 'OK']
                assert eventually(lambda: s.request('WAIT', 1, 20) == [':', '1'], 10), info(s)
                ordinary_role = plain(s.request('ROLE'))
                s.request('MULTI'); s.request('ROLE')
                transactional_role = plain(s.request('EXEC'))[0]
                result.append(('transaction ROLE sees primary cursor and peers',
                               transactional_role[0] == 'master'
                               and transactional_role[1] >= ordinary_role[1] > 0
                               and len(transactional_role[2]) == len(ordinary_role[2]) == 1))
                for command in [('FAILOVER', 'TIMEOUT', 0), ('FAILOVER', 'TIMEOUT', 'bad'),
                                ('FAILOVER', 'TIMEOUT', 1, 'TIMEOUT', 2), ('FAILOVER', 'TO', 'missing', tp),
                                ('FAILOVER', 'FORCE'), ('FAILOVER', 'ABORT'),
                                ('PSYNC', '0'*40, 0, 'FAILOVER')]:
                    q(s, str(command[:2]), *command)
                q(t, 'replica cannot initiate', 'FAILOVER')
                q(t, 'replica rejects foreign replication identity', 'PSYNC', '0'*40, 0, 'FAILOVER')
                q(s, 'handoff', 'FAILOVER', 'TO', '127.0.0.1', tp, 'TIMEOUT', 3000)
                assert eventually(lambda: info(t)['role'] == 'master' and info(s).get('master_link_status') == 'up'
                                  and info(s).get('master_failover_state') == 'no-failover', 12), (info(s), info(t))
                result.append(('source is replica', info(s)['role']))
                result.append(('handoff completed', info(s).get('master_failover_state')))
                q(t, 'new primary retains data', 'GET', 'initial')
                q(s, 'old primary retains data', 'GET', 'initial')
                q(s, 'old primary rejects writes', 'SET', 'forbidden', 1)
                q(t, 'new primary writes', 'SET', 'new-primary', 'replicated')
                assert eventually(lambda: s.request('GET', 'new-primary') == ['$', b'replicated'.hex()], 5)
                q(s, 'new history applied', 'GET', 'new-primary')
                assert eventually(lambda: t.request('WAIT', 1, 20) == [':', '1'], 10), info(t)
                q(t, 'begin return transaction', 'MULTI')
                q(t, 'queued handoff', 'FAILOVER', 'TO', '127.0.0.1', sp, 'TIMEOUT', 3000)
                q(t, 'write after queued handoff', 'SET', 'transaction-tail', 'committed')
                q(t, 'commit handoff transaction', 'EXEC')
                assert eventually(lambda: info(s)['role'] == 'master' and info(t).get('master_link_status') == 'up'
                                  and info(t).get('master_failover_state') == 'no-failover', 12), (info(s), info(t))
                q(s, 'handoff waits for whole transaction', 'MGET', 'initial', 'new-primary', 'transaction-tail')
                q(t, 'return replica data', 'MGET', 'initial', 'new-primary', 'transaction-tail')
        return result

    def waiting(kind, directory, version):
        result = []
        with instance(kind, directory) as port, closing(Connection(port, version)) as c, socket.socket() as reserved:
            reserved.bind(('127.0.0.1', 0)); reserved.listen()
            advertised = reserved.getsockname()[1]
            # Completing a length-framed RDB puts the connection online before
            # its first ACK. An applied cursor and an online link are distinct.
            with closing(Connection(port)) as unacked:
                assert unacked.request('REPLCONF', 'listening-port', advertised) == ['+', 'OK']
                unacked.sock.sendall(frame(('PSYNC', '?', -1)))
                line = unacked.reader.readline()
                while line in (b'\n', b'\r\n'): line = unacked.reader.readline()
                assert line.startswith(b'+FULLRESYNC '), line
                header = unacked.reader.readline()
                while header in (b'\n', b'\r\n'): header = unacked.reader.readline()
                assert header.startswith(b'$') and not header.startswith(b'$EOF:'), header
                size = int(header[1:]); assert len(unacked.reader.read(size)) == size
                c.request('SET', 'requires-first-ack', 'pending')
                result.append(('online before first ACK', 'state=online' in info(c).get('slave0', '')))
                result.append(('unacknowledged online target accepted', c.request('FAILOVER', 'TO', '127.0.0.1', advertised, 'TIMEOUT', 1000)))
                result.append(('abort unacknowledged online target', c.request('FAILOVER', 'ABORT')))
            assert eventually(lambda: info(c).get('connected_slaves') == '0'), info(c)
            with closing(Replica(port, advertised_port=advertised)) as replica:
                c.request('SET', 'warm', 'v')
                target = offset(c); replica.consume(target); replica.ack(target)
                assert eventually(lambda: c.request('WAIT', 1, 20) == [':', '1'])
                with closing(Connection(port, version)) as writer, ThreadPoolExecutor() as pool:
                    for explicit in (False, True):
                        c.request('SET', 'lagging', 'not-yet-acked')
                        command = ('FAILOVER',) if explicit else ('FAILOVER', 'TIMEOUT', 300)
                        result.append((f'{explicit}/start', c.request(*command)))
                        assert eventually(lambda: info(c).get('master_failover_state') == 'waiting-for-sync')
                        pending = pool.submit(writer.request, 'SET', 'blocked', 'resumed')
                        time.sleep(.03)
                        result.append((f'{explicit}/writes wait', not pending.done()))
                        result.append((f'{explicit}/reads continue', c.request('GET', 'warm')))
                        result.append((f'{explicit}/second handoff rejected', c.request('FAILOVER')))
                        result.append((f'{explicit}/REPLICAOF rejected', c.request('REPLICAOF', 'NO', 'ONE')))
                        if explicit:
                            result.append(('manual abort', c.request('FAILOVER', 'ABORT')))
                        result.append((f'{explicit}/writer resumed', pending.result(4)))
                        assert eventually(lambda: info(c).get('master_failover_state') == 'no-failover')
                        result.append((f'{explicit}/still primary', info(c)['role']))
                    result.append(('force starts', c.request('FAILOVER', 'TO', '127.0.0.1', advertised, 'TIMEOUT', 100, 'FORCE')))
                    assert eventually(lambda: info(c).get('master_failover_state') == 'failover-in-progress', 5), info(c)
                    result.append(('forced unsynchronized role', info(c)['role']))
                    result.append(('abort during handshake', c.request('FAILOVER', 'ABORT')))
                    assert eventually(lambda: info(c)['role'] == 'master')
                    result.append(('handshake rollback permits writes', c.request('SET', 'after-abort', 'ok')))
        return result

    if args.scope in ('all', 'handoff'):
        for version in (2, 3):
            with TemporaryDirectory() as temp:
                root = Path(temp); expected_root = root/'reference'; expected_root.mkdir()
                expected = handoff('redis', 'redis', expected_root, version)
                for source, target in [('nazo', 'nazo'), ('nazo', 'redis'), ('redis', 'nazo')]:
                    destination = root/f'{source}-{target}'; destination.mkdir()
                    actual = handoff(source, target, destination, version)
                    for i, (e, a) in enumerate(zip(expected, actual, strict=True)):
                        check(f'RESP{version}/{source}-{target}/{i}', e, a)
    if args.scope in ('all', 'wait'):
        for version in (2, 3):
            with TemporaryDirectory() as temp:
                root = Path(temp)
                expected = waiting('redis', root/'reference', version)
                actual = waiting('nazo', root/'candidate', version)
                for i, (e, a) in enumerate(zip(expected, actual, strict=True)):
                    check(f'wait/RESP{version}/{i}', e, a)
    return dict(observations=count, differences=differences, mode=args.mode)


if __name__ == '__main__':
    parser = argparse.ArgumentParser()
    parser.add_argument('--nazo-server', type=Path, required=True)
    parser.add_argument('--redis-server', type=Path, required=True)
    parser.add_argument('--modules', type=Path, required=True)
    parser.add_argument('--output', type=Path, required=True)
    parser.add_argument('--mode', choices=('sync', 'write', 'sync-published', 'write-published'))
    parser.add_argument('--scope', choices=('all', 'handoff', 'wait'), default='all')
    args = parser.parse_args()
    with args.output.open('w') as output:
        result = run(args, output)
    print(json.dumps(result, sort_keys=True))
    if result['differences']:
        raise SystemExit(1)
