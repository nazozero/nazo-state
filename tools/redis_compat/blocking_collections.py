#!/usr/bin/env python3
"""List and sorted-set blocking commands, FIFO handoff, type changes and EXEC."""
import argparse
from concurrent.futures import ThreadPoolExecutor
import json
from pathlib import Path
import tempfile
import time

from servers import reference, running
from wire import Connection


def cases(version):
    first, second, target = (f'p{version}:blocking:{name}' for name in ('a', 'b', 'd'))
    label = 'blocking collection syntax and immediate execution'
    def row(command):
        return label, command
    for command in (
        ['DEL', first, second, target], ['BZPOPMIN', first, '.001'],
        ['BZPOPMAX', first, second, '.001'], ['BZMPOP', '.001', 2, first, second, 'MIN'],
        ['BZMOVE', first, target, 'MIN', '.001'], ['LMPOP', 2, first, second, 'LEFT'],
        ['BZMOVE', first, first, 'MIN', 0],
    ):
        yield row(command)
    for verb in ('BZPOPMIN', 'BZPOPMAX'):
        for commands in (
            [['ZADD', second, 2, 'b', 1, 'a'], [verb, first, second, 0]],
            [['SET', first, 'wrong'], [verb, first, second, 0]],
            [['ZADD', first, 1, 'x'], ['SET', second, 'wrong'], [verb, first, second, 0]],
        ):
            yield row(['DEL', first, second])
            for command in commands:
                yield row(command)
    for direction in ('MIN', 'MAX'):
        for count in (1, 3, 99):
            yield row(['DEL', first, second, target])
            yield row(['ZADD', second, 1, 'a', 1, 'b', 2, 'c', 'inf', 'd'])
            yield row(['BZMPOP', 0, 2, first, second, direction, 'COUNT', count])
            yield row(['ZRANGE', second, 0, -1, 'WITHSCORES'])
            yield row(['DEL', second])
            yield row(['ZADD', first, 1, 'a', 2, 'b', 3, 'c'])
            yield row(['ZADD', target, 9, 'a', 4, 'other'])
            yield row(['BZMOVE', first, target, direction, 0, 'COUNT', count])
            yield row(['ZRANGE', first, 0, -1, 'WITHSCORES'])
            yield row(['ZRANGE', target, 0, -1, 'WITHSCORES'])
    for direction in ('LEFT', 'RIGHT'):
        for count in (1, 3, 99):
            yield row(['DEL', first, second])
            yield row(['RPUSH', second, 'a', 'b', 'c', 'd'])
            yield row(['LMPOP', 3, first, second, second, direction, 'COUNT', count])
            yield row(['LRANGE', second, 0, -1])
    for verb in ('BLPOP', 'BZPOPMIN', 'BZPOPMAX'):
        for timeout in ('bad', 'nan', 'inf', '-inf', '-1', '-.0001', '1e1000',
                        '1e-5000', '0x1p-10', '0X1.8P-10', '1.2e', ' 1', '-0'):
            yield row(['DEL', first])
            yield row(['MULTI'])
            yield row([verb, first, timeout])
            yield row(['EXEC'])
    for verb, prefix, direction in (('LMPOP', [], 'LEFT'), ('BLMPOP', [0], 'LEFT'),
                                    ('BZMPOP', [0], 'MIN')):
        for tail in ([0, first, direction], ['01', first, direction],
                     [1, first, 'BAD'], [2, first, direction],
                     [1, first, direction, 'COUNT', 0], [1, first, direction, 'COUNT', 'bad'],
                     [1, first, direction, 'COUNT', '01'], [1, first, direction, 'COUNT'],
                     [1, first, direction, 'COUNT', 1, 'COUNT', 2]):
            yield row(['MULTI'])
            yield row([verb, *prefix, *tail])
            yield row(['EXEC'])
    for tail in (['BAD', 0], ['MIN', 'bad'], ['BAD', 'bad'], ['MIN', 0, 'COUNT', 0],
                 ['MIN', 0, 'COUNT', -1], ['MIN', 0, 'COUNT', '01'],
                 ['MIN', 0, 'COUNT'], ['MIN', 0, 'COUNT', 1, 'BAD']):
        yield row(['BZMOVE', first, target, *tail])
    for command in (
        ['DEL', first, second, target], ['WATCH', first], ['MULTI'],
        ['BZMPOP', 99, 1, first, 'MAX'], ['BZMOVE', first, target, 'MIN', 99],
        ['BZPOPMIN', first, 99], ['LMPOP', 1, first, 'LEFT'], ['EXEC'],
        ['MULTI'], ['ZADD', first, 1, 'a', 2, 'b'], ['BZPOPMAX', first, 99],
        ['BZMOVE', first, target, 'MAX', 99], ['ZRANGE', target, 0, -1, 'WITHSCORES'], ['EXEC'],
        ['DEL', first, second, target],
    ):
        yield row(command)


def concurrent(port, version):
    rows = []
    control = Connection(port, version)
    def observe(label, command, connection=control):
        value = connection.request(*command)
        rows.append({'case': label, 'request': command, 'value': value})
        return value
    with ThreadPoolExecutor(max_workers=3) as pool:
        for index, (blocked, writes) in enumerate((
            (['BZPOPMIN', 'a', 'b', 1], [['ZADD', 'b', 2, 'two', 1, 'one']]),
            (['BZPOPMAX', 'a', 1], [['ZADD', 'a', 1, 'one', 2, 'two']]),
            (['BZMPOP', 1, 2, 'a', 'b', 'MAX', 'COUNT', 3], [['ZADD', 'b', 1, 'one', 2, 'two']]),
            (['BZMOVE', 'a', 'd', 'MIN', 1, 'COUNT', 3], [['ZADD', 'a', 1, 'one', 2, 'two']]),
            (['BZMOVE', 'a', 'd', 'MIN', 1], [['SET', 'd', 'wrong'], ['ZADD', 'a', 1, 'one']]),
            (['BLPOP', 'a', 1], [['SET', 'a', 'wrong'], ['DEL', 'a'], ['RPUSH', 'a', 'ready']]),
            (['BZPOPMIN', 'a', 1], [['SET', 'a', 'wrong'], ['DEL', 'a'], ['ZADD', 'a', 1, 'ready']]),
            (['BZPOPMIN', 'a', 1], [['ZADD', 'b', 1, 'ready'], ['ZUNIONSTORE', 'a', 1, 'b']]),
            (['BZPOPMIN', 'a', 1], [['ZADD', 'b', 1, 'ready'], ['RENAME', 'b', 'a']]),
            (['BLPOP', 'a', 1], [['RPUSH', 'b', 'ready'], ['COPY', 'b', 'a']]),
        )):
            label = f'blocking wake {index}'
            observe(label, ['DEL', 'a', 'b', 'd'])
            client = Connection(port, version)
            try:
                future = pool.submit(client.request, *blocked)
                time.sleep(.05)
                for command in writes:
                    observe(label, command)
                    time.sleep(.01)
                rows.append({'case': label, 'request': blocked, 'value': future.result(timeout=3)})
                observe(label, ['TYPE', 'a'])
            finally:
                client.close()
        for first_kind, second_kind in (('BZPOPMIN', 'BZPOPMAX'), ('BLPOP', 'BZPOPMIN'),
                                         ('BZPOPMIN', 'BLPOP')):
            label = f'FIFO {first_kind} {second_kind}'
            observe(label, ['DEL', 'a'])
            clients = [Connection(port, version), Connection(port, version)]
            try:
                futures = []
                for client, verb in zip(clients, (first_kind, second_kind)):
                    futures.append(pool.submit(client.request, verb, 'a', 1))
                    time.sleep(.05)
                observe(label, ['ZADD', 'a', 1, 'one', 2, 'two'])
                if first_kind == 'BLPOP' or second_kind == 'BLPOP':
                    sorted_index = int(second_kind != 'BLPOP')
                    value = futures[sorted_index].result(timeout=3)
                    rows.append({'case': label, 'request': ['sorted waiter'], 'value': value})
                    observe(label, ['DEL', 'a'])
                    observe(label, ['RPUSH', 'a', 'list'])
                    value = futures[1 - sorted_index].result(timeout=3)
                    rows.append({'case': label, 'request': ['list waiter'], 'value': value})
                else:
                    for index, future in enumerate(futures):
                        rows.append({'case': label, 'request': [f'waiter {index}'],
                                     'value': future.result(timeout=3)})
            finally:
                for client in clients:
                    client.close()
        label = 'wide blocking source selection'
        keys = [f'wide-block-{index}' for index in range(80)]
        observe(label, ['DEL', *keys])
        client = Connection(port, version)
        try:
            command = ['BZPOPMIN', *keys, 1]
            future = pool.submit(client.request, *command)
            time.sleep(.05)
            observe(label, ['ZADD', keys[-1], 3, 'ready'])
            rows.append({'case': label, 'request': command, 'value': future.result(timeout=3)})
        finally:
            client.close()
    control.close()
    return rows


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--nazo', required=True)
    parser.add_argument('--redis-server', required=True)
    parser.add_argument('--modules', type=Path, required=True)
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    rows = []
    with tempfile.TemporaryDirectory() as temporary, reference(args, 'distribution') as redis, \
            running([args.nazo, '127.0.0.1:0', '16'], Path(temporary)) as nazo:
        for version in (2, 3):
            left, right = Connection(redis, version), Connection(nazo, version)
            try:
                for label, command in cases(version):
                    expected, actual = left.request(*command), right.request(*command)
                    rows.append({'resp': version, 'case': label, 'request': command,
                                 'reference': expected, 'candidate': actual, 'equal': expected == actual})
            finally:
                left.close()
                right.close()
            expected, actual = concurrent(redis, version), concurrent(nazo, version)
            if len(expected) != len(actual):
                raise AssertionError('scenario observation counts differ')
            for first, second in zip(expected, actual):
                rows.append({'resp': version, 'case': first['case'], 'request': first['request'],
                             'reference': first['value'], 'candidate': second['value'],
                             'equal': first == second})
    args.output.write_text(''.join(json.dumps(row) + '\n' for row in rows))
    differences = [row for row in rows if not row['equal']]
    print(json.dumps({'observations': len(rows), 'differences': len(differences)}), flush=True)
    for row in differences[:20]:
        print(json.dumps(row), flush=True)
    return bool(differences)


if __name__ == '__main__':
    raise SystemExit(main())
