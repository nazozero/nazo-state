"""Cross-load real hash/set DUMP encodings and template-bearing full snapshots."""
import argparse
from contextlib import closing, ExitStack
import json
from pathlib import Path
from tempfile import TemporaryDirectory
import time

from hash_expiry import reference, FUTURE
from replica import fields, process
from streams import server
from topology import free_port, request, wait_for
from wire import Connection


def normalized(command, value):
    if value[0] == '*' and value[1] is not None:
        if command == 'HGETALL':
            return ['*', sorted(zip(value[1][::2], value[1][1::2]), key=repr)]
        if command == 'SMEMBERS':
            return ['*', sorted(value[1], key=repr)]
    return value


def populate(client, prefix, long_listpack=False):
    assert client.request('DEBUG', 'SET-ACTIVE-EXPIRE', 0) == ['+', 'OK']
    cases = []
    for kind in ('hash', 'set'):
        for layout, size in (('plain', 3), ('small', 3), ('large', 600), ('past', 3)):
            key = prefix + '/' + kind + '/' + layout
            names = [b'', b'binary\0\xff', b'z'] + [f'field-{i}'.encode() for i in range(3, size)]
            if kind == 'hash':
                command = ('HSET', key, *[part for i, name in enumerate(names) for part in (name, f'value-{i}')])
            else:
                command = ('SADD', key, *names)
            result = client.request(*command)
            assert result == [':', str(size)], (kind, layout, result)
            expiry, noun = ('HPEXPIREAT', 'FIELDS') if kind == 'hash' else ('SPEXPIREAT', 'MEMBERS')
            if layout != 'plain':
                assert client.request(expiry, key, FUTURE, noun, 1, names[0]) == ['*', [[':', '1']]]
                assert client.request(expiry, key, FUTURE + 1000, noun, 1, names[1]) == ['*', [[':', '1']]]
            if layout == 'past':
                relative = 'HPEXPIRE' if kind == 'hash' else 'SPEXPIRE'
                assert client.request(relative, key, 200, noun, 1, names[0]) == ['*', [[':', '1']]]
            cases.append((kind, key, names))
    if long_listpack:
        assert client.request('CONFIG', 'SET', 'hash-max-listpack-value', 65536) == ['+', 'OK']
    key = prefix + '/hash/listpack-boundary'
    names = [b'before', b'boundary', b'after']
    sizes = (16377, 16378, 16379)
    assert client.request('HSET', key, *[part for name, size in zip(names, sizes) for part in (name, b'x' * size)]) == [':', '3']
    cases.append(('hash', key, names))
    if long_listpack:
        assert client.request('CONFIG', 'SET', 'hash-max-listpack-value', 64) == ['+', 'OK']
    for layout, value in (('small', b'v'), ('large', b'x' * 1024)):
        names = [b'longest-field', b'', b'b', b'aa', b'\0\xff', b'10']
        key = prefix + '/template/' + layout
        assert client.request('HIMPORT', 'PREPARE', 'rdb', *names) == ['+', 'OK']
        assert client.request('HIMPORT', 'SET', key, 'rdb', *[value + name for name in names]) == ['+', 'OK']
        cases.append(('hash', key, names))
    return cases


def observations(client, kind, key, names):
    if kind == 'hash':
        commands = [('TYPE', key), ('HLEN', key), ('HPEXPIRETIME', key, 'FIELDS', len(names), *names),
                    ('HGETALL', key), ('HMGET', key, *names), ('HLEN', key)]
    else:
        commands = [('TYPE', key), ('SCARD', key), ('SPEXPIRETIME', key, 'MEMBERS', len(names), *names),
                    ('SMEMBERS', key), ('SMISMEMBER', key, *names), ('SCARD', key)]
    return [(command[0], normalized(command[0], client.request(*command))) for command in commands]


def cross_load(args):
    failures, formats, expected_reopen = [], [], []
    checked = 0
    with reference(args) as redis_port, TemporaryDirectory() as directory:
        directory = Path(directory)
        with server(args.nazo_server, directory, 'sync-group', ['--enable-debug-command', 'yes']) as nazo_port:
            for version in (2, 3):
                with closing(Connection(redis_port, version)) as redis, closing(Connection(nazo_port, version)) as nazo:
                    prefix = f'rdb{version}'
                    cases = populate(redis, prefix, long_listpack=True)
                    assert cases == populate(nazo, prefix)
                    time.sleep(.25)
                    for kind, key, names in cases:
                        payloads = []
                        for label, client in (('redis', redis), ('nazo', nazo)):
                            dump = client.request('DUMP', key)
                            assert dump[0] == '$' and dump[1] is not None, (key, label, dump)
                            raw = bytes.fromhex(dump[1])
                            formats.append([version, key, label, raw[0]])
                            payloads.append((label, raw))
                        for label, payload in payloads:
                            target = key + '/from-' + label
                            left, right = redis.request('RESTORE', target, 0, payload), nazo.request('RESTORE', target, 0, payload)
                            checked += 1
                            if left != right or left != ['+', 'OK']:
                                failures.append([version, target, 'RESTORE', left, right])
                                continue
                            left, right = observations(redis, kind, target, names), observations(nazo, kind, target, names)
                            checked += len(left)
                            if left != right: failures.append([version, target, 'contents', left, right])
                            expected_reopen.append((version, kind, target, names))
                        invalid = payloads[0][1][:-1]
                        left, right = redis.request('RESTORE', key + '/invalid', 0, invalid), nazo.request('RESTORE', key + '/invalid', 0, invalid)
                        checked += 2
                        if left != right: failures.append([version, key, 'checksum', left, right])
                        assert redis.request('PING') == nazo.request('PING') == ['+', 'PONG']
        with server(args.nazo_server, directory, 'sync-group', ['--enable-debug-command', 'yes']) as nazo_port:
            for version, kind, key, names in expected_reopen:
                with closing(Connection(redis_port, version)) as redis, closing(Connection(nazo_port, version)) as nazo:
                    left, right = observations(redis, kind, key, names), observations(nazo, kind, key, names)
                    checked += len(left)
                    if left != right: failures.append(['Sync reopen', version, key, left, right])
    for failure in failures: print(json.dumps(failure), flush=True)
    print(json.dumps({'dump_restore_and_sync_checks': checked, 'differences': len(failures), 'source_formats': formats}), flush=True)
    assert not failures


def full_snapshot(args, reverse):
    with ExitStack() as stack:
        directory = Path(stack.enter_context(TemporaryDirectory()))
        primary, follower = free_port(), free_port()
        if reverse:
            source = [args.nazo_server, f'127.0.0.1:{primary}', '8', '--enable-debug-command', 'yes']
            destination = [args.redis_server, '--port', str(follower), '--save', '', '--appendonly', 'no',
                           '--replicaof', '127.0.0.1', str(primary), '--enable-debug-command', 'yes']
        else:
            source = [args.redis_server, '--port', str(primary), '--save', '', '--appendonly', 'no',
                      '--repl-diskless-sync-delay', '0', '--enable-debug-command', 'yes']
            destination = [args.nazo_server, f'127.0.0.1:{follower}', '8', directory / 'durable', 'sync',
                           '--replicaof', '127.0.0.1', str(primary), '--enable-debug-command', 'yes']
        process(stack, source, directory)
        wait_for(lambda: request(primary, 'PING') == ['+', 'PONG'])
        writer = Connection(primary, 3)
        stack.callback(writer.close)
        cases = populate(writer, 'snapshot', long_listpack=not reverse)
        time.sleep(.25)
        process(stack, destination, directory)
        wait_for(lambda: fields(follower, 'replication').get('master_link_status') == 'up')
        reader = Connection(follower, 3)
        stack.callback(reader.close)
        checked = 0
        # Full sync must retain physical expired members while the master has
        # active expiration disabled. Reading metadata does not reclaim them.
        for kind, key, names in cases:
            for command in [('TYPE', key), ('HLEN' if kind == 'hash' else 'SCARD', key),
                            ('HPEXPIRETIME' if kind == 'hash' else 'SPEXPIRETIME', key,
                             'FIELDS' if kind == 'hash' else 'MEMBERS', len(names), *names)]:
                left, right = writer.request(*command), reader.request(*command)
                checked += 1
                assert left == right, (reverse, command, left, right)
        time.sleep(.3)
        for kind in ('hash', 'set'):
            command = ('HLEN' if kind == 'hash' else 'SCARD', 'snapshot/' + kind + '/past')
            assert writer.request(*command) == reader.request(*command) == [':', '3']
            checked += 1
        for kind, key, names in cases:
            if key.endswith('/past'):
                command = ('HGET', key, names[0]) if kind == 'hash' else ('SISMEMBER', key, names[0])
                writer.request(*command)
            assert writer.request('WAIT', 1, 5000) == [':', '1']
            left, right = observations(writer, kind, key, names), observations(reader, kind, key, names)
            checked += len(left)
            assert left == right, (reverse, key, left, right)
        assert reader.request('REPLICAOF', 'NO', 'ONE') == ['+', 'OK']
        assert reader.request('HSET', 'snapshot/template/small', 'promotion', 'works') == [':', '1']
        checked += 2
        result = {'direction': 'Nazo to Redis' if reverse else 'Redis to Nazo',
                  'full_snapshot_checks': checked, 'template_and_subkey_deadlines': True,
                  'replica_expiration_suppression': True, 'promotion': True}
        print(json.dumps(result), flush=True)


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
