"""Cross-load Stream nodes, deleted records, consumer groups and producer state."""
import argparse
from contextlib import closing, ExitStack
import json
from pathlib import Path
from tempfile import TemporaryDirectory

from hash_expiry import reference
from replica import fields, process
from stream_capacity import transaction
from streams import server
from topology import free_port, request, wait_for
from wire import Connection


FUTURE = 3333333333333


def accepted(client, *command):
    result = client.request(*command)
    assert result[0] != '-', (command, result)
    return result


def mapping(response):
    if response[0] == '%':
        pairs = response[1]
    else:
        assert response[0] == '*', response
        pairs = zip(response[1][::2], response[1][1::2])
    return {bytes.fromhex(key[1]).decode(): value for key, value in pairs}


def populate(client, prefix, custom_nodes=False):
    cases = []
    key = prefix + '/fragmented'
    commands = []
    for index in range(1, 281):
        names = ('f', 'number') if index % 3 else ('different', 'number')
        commands.append(('XADD', key, f'{index}-{index % 7}', names[0], b'value\0\xff', names[1], index))
    transaction(client, commands)
    accepted(client, 'XDEL', key, '1-1', '53-4', '188-6', '204-1', '280-0')
    accepted(client, 'XTRIM', key, 'MAXLEN', '=', 190)
    first = bytes.fromhex(accepted(client, 'XRANGE', key, '-', '+', 'COUNT', 1)[1][0][1][0][1])
    accepted(client, 'XGROUP', 'CREATE', key, b'g\0\xff', 0)
    accepted(client, 'XREADGROUP', 'GROUP', b'g\0\xff', b'', 'COUNT', 8, 'STREAMS', key, '>')
    pending = accepted(client, 'XPENDING', key, b'g\0\xff', '-', '+', 10)[1]
    ids = [bytes.fromhex(row[1][0][1]) for row in pending]
    accepted(client, 'XCLAIM', key, b'g\0\xff', b'', 0, ids[0], 'TIME', 0, 'JUSTID')
    accepted(client, 'XNACK', key, b'g\0\xff', 'SILENT', 'IDS', 3, ids[5], ids[2], ids[4])
    accepted(client, 'XDEL', key, ids[1])
    accepted(client, 'XGROUP', 'CREATECONSUMER', key, b'g\0\xff', b'unused\0')
    accepted(client, 'XGROUP', 'CREATE', key, b'', first, 'ENTRIESREAD', 17)
    accepted(client, 'XGROUP', 'CREATE', key, 'future', 900, 'ENTRIESREAD', -1)
    accepted(client, 'XCFGSET', key, 'IDMP-DURATION', 1000, 'IDMP-MAXSIZE', 7)
    for sequence in range(1, 4):
        accepted(client, 'XADD', key, f'{FUTURE}-{sequence}', 'idmp', sequence)
    accepted(client, 'XIDMPRECORD', key, b'producer\0\xff', b'token-1', f'{FUTURE}-1')
    accepted(client, 'XIDMPRECORD', key, b'producer\0\xff', b'token-2', f'{FUTURE}-2')
    accepted(client, 'XIDMPRECORD', key, b'producer-b', b'token-1', f'{FUTURE}-3')
    cases.append((key, [b'', b'g\0\xff', b'future']))

    key = prefix + '/empty-pending'
    accepted(client, 'XADD', key, 1, 'field', 'value')
    accepted(client, 'XGROUP', 'CREATE', key, 'g', 0)
    accepted(client, 'XREADGROUP', 'GROUP', 'g', 'consumer', 'STREAMS', key, '>')
    accepted(client, 'XNACK', key, 'g', 'FAIL', 'IDS', 1, 1)
    accepted(client, 'XDEL', key, 1)
    accepted(client, 'XSETID', key, 10, 'ENTRIESADDED', 23, 'MAXDELETEDID', 9)
    cases.append((key, [b'g']))

    key = prefix + '/empty-configured'
    accepted(client, 'XGROUP', 'CREATE', key, 'g', 0, 'MKSTREAM')
    accepted(client, 'XCFGSET', key, 'IDMP-DURATION', 29, 'IDMP-MAXSIZE', 31)
    cases.append((key, [b'g']))

    key = prefix + '/deltas'
    for entry_id, value in [('1-18446744073709551615', '-9223372036854775808'),
                            ('9223372036854775808-2', '00'),
                            ('9223372036854775808-3', '+5'),
                            ('18446744073709551615-18446744073709551615', '9223372036854775807')]:
        accepted(client, 'XADD', key, entry_id, 'same', value, 'same', b'\0\xff')
    accepted(client, 'XDEL', key, '9223372036854775808-2')
    cases.append((key, []))

    key = prefix + '/listpack-boundary'
    for index, size in enumerate((16377, 16378, 16379), 1):
        accepted(client, 'XADD', key, index, 'field', b'x' * size)
    cases.append((key, []))

    if custom_nodes:
        accepted(client, 'CONFIG', 'SET', 'stream-node-max-entries', 1000, 'stream-node-max-bytes', 0)
        key = prefix + '/large-node'
        transaction(client, [('XADD', key, index, 'field', index) for index in range(1, 351)])
        accepted(client, 'XDEL', key, *range(1, 130))
        cases.append((key, []))
        accepted(client, 'CONFIG', 'SET', 'stream-node-max-entries', 100, 'stream-node-max-bytes', 4096)
    return cases


def observations(client, key, groups, full=True):
    commands = [('TYPE', key), ('XLEN', key), ('XRANGE', key, '-', '+'),
                ('XREVRANGE', key, '+', '-', 'COUNT', 3), ('XINFO', 'STREAM', key),
                ('XINFO', 'GROUPS', key)]
    if full:
        commands.append(('XINFO', 'STREAM', key, 'FULL', 'COUNT', 0))
    results = [(command[0], accepted(client, *command)) for command in commands]
    for group in groups:
        results.append(('XPENDING', accepted(client, 'XPENDING', key, group)))
        pending = accepted(client, 'XPENDING', key, group, '-', '+', 1000)
        for _, row in pending[1]:
            assert row[2][0] == ':' and int(row[2][1]) >= -1
            if int(row[2][1]) >= 0:
                row[2][1] = 'elapsed milliseconds'
        results.append(('XPENDING details', pending))
    return results


def mutations(client, key, groups):
    results = []
    if b'g\0\xff' in groups:
        claimed = accepted(client, 'XREADGROUP', 'GROUP', b'g\0\xff', 'reclaimer',
                           'CLAIM', 1, 'COUNT', 3, 'STREAMS', key, '>')
        if claimed[0] in ('*', '%'):
            for stream in claimed[1]:
                entries = stream[1] if claimed[0] == '%' else stream[1][1]
                for entry in entries[1]:
                    # Idle time is wall-clock dependent.
                    entry[1][2] = [':', '0']
        results.append(claimed)
        results.append(accepted(client, 'XADD', key, 'IDMP', b'producer\0\xff', b'token-1', '*', 'f', 'duplicate'))
    if '/deltas' not in key:
        results.append(accepted(client, 'XADD', key, f'{FUTURE + 1000}-0', 'field', 'append-after-load'))
    for options in [('MAXLEN', '~', 2, 'LIMIT', 0), ('MINID', '~', '900-0')]:
        results.append(accepted(client, 'XTRIM', key, *options))
        results.append(accepted(client, 'XINFO', 'STREAM', key))
        results.append(accepted(client, 'XRANGE', key, '-', '+'))
    return results


def cross_load(args):
    failures, formats, expected_reopen = [], [], []
    checked = 0
    with reference(args) as redis_port, TemporaryDirectory() as folder:
        folder = Path(folder)
        with server(args.nazo_server, folder, 'sync-group') as nazo_port:
            for version in (2, 3):
                with closing(Connection(redis_port, version)) as redis, closing(Connection(nazo_port, version)) as nazo:
                    for source_name, source in [('redis', redis), ('nazo', nazo)]:
                        cases = populate(source, f'stream-rdb/{version}/{source_name}', source_name == 'redis')
                        for key, groups in cases:
                            raw = bytes.fromhex(accepted(source, 'DUMP', key)[1])
                            formats.append([version, source_name, key, raw[0]])
                            target = key + '/restored'
                            expected = accepted(redis, 'RESTORE', target, 0, raw)
                            actual = nazo.request('RESTORE', target, 0, raw)
                            checked += 1
                            if actual != expected:
                                failures.append([version, key, 'RESTORE', expected, actual])
                                continue
                            left, right = observations(redis, target, groups), observations(nazo, target, groups)
                            checked += len(left)
                            if left != right: failures.append([version, key, 'contents', left, right])
                            expected_reopen.append((version, target, groups, right))
                            changed = target + '/mutations'
                            accepted(redis, 'RESTORE', changed, 0, raw)
                            accepted(nazo, 'RESTORE', changed, 0, raw)
                            left, right = mutations(redis, changed, groups), mutations(nazo, changed, groups)
                            checked += len(left)
                            if left != right: failures.append([version, key, 'mutation after load', left, right])
        with server(args.nazo_server, folder, 'sync-group') as nazo_port:
            for version, key, groups, expected in expected_reopen:
                with closing(Connection(nazo_port, version)) as nazo:
                    actual = observations(nazo, key, groups)
                    checked += len(actual)
                    if actual != expected: failures.append(['Sync reopen', version, key, expected, actual])
    for failure in failures: print(json.dumps(failure), flush=True)
    print(json.dumps({'stream_dump_restore_sync_checks': checked, 'differences': len(failures),
                      'source_formats': formats}), flush=True)
    assert not failures


def full_snapshot(args, reverse):
    with ExitStack() as stack:
        directory = Path(stack.enter_context(TemporaryDirectory()))
        primary, follower = free_port(), free_port()
        if reverse:
            source = [args.nazo_server, f'127.0.0.1:{primary}', '8']
            destination = [args.redis_server, '--port', str(follower), '--save', '', '--appendonly', 'no',
                           '--replicaof', '127.0.0.1', str(primary)]
        else:
            source = [args.redis_server, '--port', str(primary), '--save', '', '--appendonly', 'no',
                      '--repl-diskless-sync-delay', '0']
            destination = [args.nazo_server, f'127.0.0.1:{follower}', '8', directory / 'durable', 'sync',
                           '--replicaof', '127.0.0.1', str(primary)]
        process(stack, source, directory)
        wait_for(lambda: request(primary, 'PING') == ['+', 'PONG'])
        writer = Connection(primary, 3)
        stack.callback(writer.close)
        cases = populate(writer, 'stream-snapshot', not reverse)
        process(stack, destination, directory)
        wait_for(lambda: fields(follower, 'replication').get('master_link_status') == 'up')
        reader = Connection(follower, 3)
        stack.callback(reader.close)
        checked = 0
        for key, groups in cases:
            left, right = observations(writer, key, groups), observations(reader, key, groups)
            checked += len(left)
            assert left == right, (reverse, key, left, right)
        assert reader.request('REPLICAOF', 'NO', 'ONE') == ['+', 'OK']
        for key, groups in cases:
            left, right = mutations(writer, key, groups), mutations(reader, key, groups)
            checked += len(left)
            assert left == right, (reverse, key, left, right)
        print(json.dumps({'direction': 'Nazo to Redis' if reverse else 'Redis to Nazo',
                          'stream_full_snapshot_checks': checked, 'promotion': True}), flush=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ('redis-server', 'nazo-server'):
        parser.add_argument('--' + name, required=True, type=lambda p: Path(p).resolve())
    args = parser.parse_args()
    cross_load(args)
    full_snapshot(args, False)
    full_snapshot(args, True)


if __name__ == '__main__':
    main()
