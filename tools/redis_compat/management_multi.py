"""Administrative commands inside EXEC read the same staged keyspace."""
import argparse
from copy import deepcopy
from contextlib import closing
import json
from pathlib import Path
from tempfile import TemporaryDirectory

from persistence import redis_server, plain
from streams import server
from wire import Connection


def normalize(command, reply):
    name = command[0].upper()
    if name == 'COMMAND' and command[1].upper() == 'INFO' and reply[0] == '*':
        # RESP2 represents these named records as alternating key/value arrays.
        # Field order is not significant; command, flag and key-spec lists are.
        def fields(frame):
            if frame[0] != '*':
                return frame
            values = frame[1]
            return {plain(key): fields(value) if plain(key) in ('begin_search', 'find_keys', 'spec') else value
                    for key, value in zip(values[::2], values[1::2], strict=True)}
        reply = deepcopy(reply)
        for row in reply[1]:
            if row[0] == '*' and row[1] is not None:
                row[1][8][1] = [fields(spec) for spec in row[1][8][1]]
        return reply
    if name == 'INFO' and reply[0] in ('$', '='):
        # Key counts are deterministic; expiration averages and live counters
        # legitimately depend on elapsed time and each process's workload.
        lines = plain(reply).splitlines()
        if command[1].upper() == 'KEYSPACE':
            return {line.split(':', 1)[0]: dict(v.split('=', 1) for v in line.split(':', 1)[1].split(','))['keys']
                    for line in lines if ':' in line and line.startswith('db')}
        if command[1].upper() == 'REPLICATION':
            data = dict(line.split(':', 1) for line in lines if ':' in line)
            return [data['role'], data['connected_slaves'], len(data['master_replid'])]
    if name == 'TIME' and reply[0] == '*':
        value = plain(reply)
        return len(value) == 2 and 0 < int(value[0]) and 0 <= int(value[1]) < 1000000
    if name == 'ROLE' and reply[0] == '*':
        value = plain(reply)
        return [value[0], isinstance(value[1], int), value[2]]
    if name == 'KEYS' and reply[0] == '*':
        return sorted(reply[1])
    return reply


def run(args, output):
    count = differences = 0
    def check(label, expected, actual):
        nonlocal count, differences
        count += 1
        differences += expected != actual
        output.write(json.dumps(dict(case=label, equal=expected == actual, expected=expected, actual=actual))+'\n')
        output.flush()
    def scenario(kind, directory, version):
        directory.mkdir()
        fixture = redis_server(args, directory) if kind == 'redis' else server(args.nazo_server, directory, args.mode)
        results = []
        with fixture as port, closing(Connection(port, version)) as c:
            c.request('SET', 'dump-seed', 'restored')
            image = bytes.fromhex(c.request('DUMP', 'dump-seed')[1])
            c.request('FLUSHALL')
            commands = [
                ('SET', 'first', 'one'), ('INFO', 'KEYSPACE'), ('DBSIZE',), ('KEYS', '*'),
                ('SELECT', 3), ('SET', 'third', 'three'), ('INFO', 'KEYSPACE'), ('DBSIZE',), ('KEYS', '*'),
                ('ECHO', b'line\r\n\x00binary'), ('TIME',), ('INFO', 'REPLICATION'), ('ROLE',),
                ('COMMAND', 'INFO', 'echo', 'get', 'dbsize'), ('COMMAND', 'GETKEYS', 'MSET', 'a', 1, 'b', 2),
                ('RANDOMKEY',), ('RESTORE-ASKING', 'restored', 0, image), ('GET', 'restored'),
            ]
            results.append(('MULTI', c.request('MULTI')))
            for index, command in enumerate(commands):
                results.append((f'queued {index}/{command[0]}', c.request(*command)))
            reply = c.request('EXEC')
            if reply[0] == '*':
                for index, (command, value) in enumerate(zip(commands, reply[1], strict=True)):
                    results.append((f'executed {index}/{command[0]}', normalize(command, value)))
            else:
                results.append(('EXEC failed', reply))
            results.append(('selected database kept', c.request('GET', 'third')))
            results.append(('first database kept', c.request('SELECT', 0)))
            results.append(('first database data', c.request('GET', 'first')))
            for bad in [('ECHO',), ('COMMAND', 'unknown'), ('COMMAND', 'GETKEYS'), ('ROLE', 'extra')]:
                results.append(('invalid queue MULTI', c.request('MULTI')))
                results.append(('invalid queue '+bad[0], c.request(*bad)))
                results.append(('invalid queue EXEC', c.request('EXEC')))
        return results
    for version in (2, 3):
        with TemporaryDirectory() as temporary:
            root = Path(temporary)
            expected = scenario('redis', root/'reference', version)
            actual = scenario('nazo', root/'candidate', version)
            for index in range(max(len(expected), len(actual))):
                e = expected[index] if index < len(expected) else None
                a = actual[index] if index < len(actual) else None
                check(f'RESP{version}/{index}', e, a)
    return dict(observations=count, differences=differences, mode=args.mode)


if __name__ == '__main__':
    parser = argparse.ArgumentParser()
    parser.add_argument('--nazo-server', type=Path, required=True)
    parser.add_argument('--redis-server', type=Path, required=True)
    parser.add_argument('--modules', type=Path, required=True)
    parser.add_argument('--output', type=Path, required=True)
    parser.add_argument('--mode', choices=('sync', 'write', 'sync-published', 'write-published'))
    args = parser.parse_args()
    with args.output.open('w') as output:
        result = run(args, output)
    print(json.dumps(result, sort_keys=True))
    if result['differences']:
        raise SystemExit(1)
