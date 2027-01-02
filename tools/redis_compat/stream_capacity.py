"""Exercise wide Stream reads, long names, large PELs and shared blocking wakeups."""
import argparse
from concurrent.futures import ThreadPoolExecutor
from contextlib import closing, ExitStack
import hashlib
import json
from pathlib import Path
import sys
from tempfile import TemporaryDirectory
import time

from servers import reference, server
from wire import Connection, frame


def transaction(client, commands):
    client.sock.sendall(b''.join(map(frame, [('MULTI',), *commands, ('EXEC',)])))
    assert client.read() == ['+', 'OK']
    for command in commands:
        assert client.read() == ['+', 'QUEUED'], command[:2]
    result = client.read()
    assert result[0] == '*' and all(row[0] != '-' for row in result[1]), result[0]
    return result


def digest(value):
    return hashlib.sha256(json.dumps(value, sort_keys=True).encode()).hexdigest()


def capacity(port, version):
    key = f'capacity:{version}'
    group, consumer = b'g' * 1100, b'c' * 1100
    results = []
    with closing(Connection(port, version)) as client:
        client.sock.settimeout(30)
        commands = [('XADD', key, index, 'f', 'v') for index in range(1, 4201)]
        results.append(digest(transaction(client, commands)))
        commands = [('XGROUP', 'CREATE', key, group, 0)]
        commands += [('XGROUP', 'CREATE', key, f'group-{index}', 0) for index in range(39)]
        commands += [('XGROUP', 'CREATECONSUMER', key, group, f'consumer-{index}') for index in range(270)]
        results.append(digest(transaction(client, commands)))
        results.append(digest(client.request('XREADGROUP', 'GROUP', group, consumer,
                                             'COUNT', 5000, 'STREAMS', key, '>')))
        rows = client.request('XPENDING', key, group, '-', '+', 5000)
        assert rows[0] == '*' and len(rows[1]) == 4200, rows[0]
        for _, pending in rows[1]:
            assert int(pending[2][1]) >= 0
            pending[2][1] = 'owned idle'
        results.append(digest(rows))
        results.append(digest(client.request('XAUTOCLAIM', key, group, b'd' * 1200, 0, 0,
                                             'COUNT', 5000, 'JUSTID')))
        results.append(client.request('XACK', key, group, '2-0'))
        results.append(client.request('XPENDING', key, group))
        group_rows = client.request('XINFO', 'GROUPS', key)
        assert group_rows[0] == '*' and len(group_rows[1]) == 40
        results.append(len(group_rows[1]))
        consumers = client.request('XINFO', 'CONSUMERS', key, group)
        assert consumers[0] == '*' and len(consumers[1]) == 272
        results.append(len(consumers[1]))
    return results


def blocked_wide(port, version):
    prefix = f'wide:{version}:'.encode()
    keys = [prefix + str(index).encode() + b'k' * 65536 for index in range(80)]
    group, consumer = b'g' * 1100, b'c' * 1200
    with closing(Connection(port, version)) as writer, closing(Connection(port, version)) as reader:
        writer.sock.settimeout(30)
        reader.sock.settimeout(30)
        transaction(writer, [('XGROUP', 'CREATE', key, group, 0, 'MKSTREAM') for key in keys])
        with ThreadPoolExecutor(max_workers=1) as pool:
            waiting = pool.submit(reader.request, 'XREADGROUP', 'GROUP', group, consumer,
                                  'BLOCK', 10000, 'STREAMS', *keys, *(['>'] * len(keys)))
            time.sleep(.1)
            assert writer.request('XADD', keys[-1], 1, 'f', 'group') == ['$', b'1-0'.hex()]
            grouped = waiting.result(timeout=20)
            waiting = pool.submit(reader.request, 'XREAD', 'BLOCK', 10000,
                                  'STREAMS', *keys, *(['$'] * len(keys)))
            time.sleep(.1)
            assert writer.request('XADD', keys[-2], 1, 'f', 'plain') == ['$', b'1-0'.hex()]
            plain = waiting.result(timeout=20)
        assert grouped[0] == plain[0] == ('%' if version == 3 else '*')
        assert len(grouped[1]) == len(plain[1]) == 1
        return [digest(grouped), digest(plain)]


def many_waiters(port, version, count):
    key = f'waiters:{version}'
    with ExitStack() as stack:
        writer = stack.enter_context(closing(Connection(port, version)))
        clients = []
        request = frame(('XREAD', 'BLOCK', 0, 'STREAMS', key, 0))
        for _ in range(count):
            client = stack.enter_context(closing(Connection(port, version)))
            client.sock.settimeout(30)
            client.sock.sendall(request)
            clients.append(client)
        time.sleep(.1)
        assert writer.request('XADD', key, 1, 'f', 'broadcast') == ['$', b'1-0'.hex()]
        replies = [digest(client.read()) for client in clients]
        assert len(set(replies)) == 1
        return [count, replies[0]]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ('redis-server', 'nazo-server'):
        parser.add_argument('--' + name, required=True, type=lambda p: Path(p).resolve())
    parser.add_argument('--waiters', type=int, default=4100)
    args = parser.parse_args()
    clients = max(5000, args.waiters + 8)
    # Keep the full fan-out on Linux builders with a 1024-descriptor soft limit.
    # This process and its disposable children inherit the same hard ceiling.
    if sys.platform == 'linux':
        import resource
        soft, hard = resource.getrlimit(resource.RLIMIT_NOFILE)
        if soft != resource.RLIM_INFINITY and soft < clients:
            resource.setrlimit(resource.RLIMIT_NOFILE, (hard, hard))
    with reference(args, 'bare', debug=True) as redis_port, TemporaryDirectory() as directory:
        directory = Path(directory)
        with server(args.nazo_server, directory, 'sync', clients=clients) as nazo_port:
            for version in (2, 3):
                left, right = capacity(redis_port, version), capacity(nazo_port, version)
                assert left == right, ('capacity', version, left, right)
                left, right = blocked_wide(redis_port, version), blocked_wide(nazo_port, version)
                assert left == right, ('wide blocking', version, left, right)
                left, right = many_waiters(redis_port, version, args.waiters), many_waiters(nazo_port, version, args.waiters)
                assert left == right, ('many waiters', version, left, right)
                print(json.dumps({'resp': version, 'pending_entries': 4200, 'groups': 40, 'consumers': 272,
                                  'blocked_streams': 80, 'key_bytes': 65536, 'waiters': args.waiters,
                                  'large_pending_reclaim_and_ack': True}), flush=True)
        with server(args.nazo_server, directory, 'sync', clients=clients) as nazo_port:
            for version in (2, 3):
                with closing(Connection(redis_port, version)) as redis, closing(Connection(nazo_port, version)) as nazo:
                    for command in [('XPENDING', f'capacity:{version}', b'g' * 1100),
                                    ('XLEN', f'capacity:{version}')]:
                        assert redis.request(*command) == nazo.request(*command), command[0]
        print(json.dumps({'large_stream_sync_reopen': True}), flush=True)


if __name__ == '__main__':
    main()
