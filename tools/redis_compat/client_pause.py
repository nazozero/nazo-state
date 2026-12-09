"""Client pause across connections, transactions, blocked requests and expiry."""
import argparse
from concurrent.futures import ThreadPoolExecutor
from contextlib import closing
import json
from pathlib import Path
from tempfile import TemporaryDirectory
import time

from hash_expiry import reference
from client_replies import frame
from streams import server
from wire import Connection


def flow(port, version):
    rows = []
    with closing(Connection(port, version)) as control, closing(Connection(port, version)) as peer, ThreadPoolExecutor(max_workers=2) as pool:
        def query(client, *args):
            value = client.request(*args)
            rows.append([args[0], value])
            return value

        def paused(client, *args):
            future = pool.submit(client.request, *args)
            time.sleep(.03)
            assert not future.done(), (args, future.result())
            return future

        def completed(future, name):
            value = future.result(timeout=3)
            rows.append([name, value])
            return value

        query(control, 'FLUSHDB')
        for args in [(), ('-1',), ('x',), ('+1',), ('01',), (str(2**63-1),),
                     ('x', 'bad'), ('0', 'bad'), ('1', 'WRITE', 'extra'), ('0',), ('0', 'WRITE')]:
            query(control, 'CLIENT', 'PAUSE', *args)
        query(control, 'CLIENT', 'UNPAUSE', 'extra')
        query(control, 'CLIENT', 'UNPAUSE')
        peer_id = peer.request('CLIENT', 'ID')[1]

        query(control, 'SET', 'pause:key', 'old')
        query(control, 'CLIENT', 'PAUSE', 1000, 'WRITE')
        pending = paused(peer, 'SET', 'pause:key', 'new')
        query(control, 'GET', 'pause:key')
        assert query(control, 'CLIENT', 'UNBLOCK', peer_id, 'TIMEOUT') == [':', '0']
        description = control.request('CLIENT', 'LIST', 'ID', peer_id)
        assert b'flags=b ' in bytes.fromhex(description[1]).removeprefix(b'txt:'), description
        query(control, 'CLIENT', 'UNPAUSE')
        completed(pending, 'resumed write')
        query(control, 'GET', 'pause:key')

        query(control, 'CLIENT', 'PAUSE', 1000, 'WRITE')
        peer.sock.sendall(b''.join(map(frame, [('GET', 'pause:key'),
            ('SET', 'pause:key', 'pipeline'), ('GET', 'pause:key')])))
        rows.append(['pipeline read before postponed write', peer.read()])
        pending = pool.submit(lambda: [peer.read(), peer.read()])
        time.sleep(.03)
        assert not pending.done(), 'mixed pipeline bypassed the write pause'
        query(control, 'GET', 'pause:key')
        query(control, 'CLIENT', 'UNPAUSE')
        completed(pending, 'remaining mixed pipeline')

        query(control, 'CLIENT', 'PAUSE', 180, 'ALL')
        started = time.monotonic()
        query(control, 'GET')
        pending = paused(peer, 'GET', 'pause:key')
        # In 8.12 ALL also postpones CLIENT UNPAUSE; WRITE permits it.
        query(control, 'CLIENT', 'UNPAUSE')
        rows.append(['ALL postpones UNPAUSE until the deadline', time.monotonic() - started >= .16])
        completed(pending, 'resumed read')

        query(control, 'CLIENT', 'PAUSE', 220, 'WRITE')
        query(control, 'CLIENT', 'PAUSE', 1, 'WRITE')
        started = time.monotonic()
        completed(paused(peer, 'SET', 'pause:key', 'deadline'), 'retained deadline')
        assert time.monotonic() - started >= .16

        query(peer, 'MULTI')
        query(peer, 'GET', 'pause:key')
        query(control, 'CLIENT', 'PAUSE', 1000, 'WRITE')
        pending = paused(peer, 'SET', 'pause:key', 'queued')
        query(control, 'CLIENT', 'UNPAUSE')
        assert completed(pending, 'queued write after pause') == ['+', 'QUEUED']
        query(peer, 'EXEC')

        query(peer, 'MULTI')
        query(peer, 'SET', 'pause:key', 'exec')
        query(control, 'CLIENT', 'PAUSE', 1000, 'WRITE')
        pending = paused(peer, 'EXEC')
        query(control, 'CLIENT', 'UNPAUSE')
        completed(pending, 'resumed EXEC')
        query(peer, 'MULTI')
        query(peer, 'GET', 'pause:key')
        query(control, 'CLIENT', 'PAUSE', 1000, 'WRITE')
        query(peer, 'EXEC')
        query(control, 'CLIENT', 'UNPAUSE')

        for scoped in (False, True):
            query(peer, 'MULTI')
            query(peer, 'CLIENT', 'PAUSE', 1000, 'WRITE')
            query(peer, 'SET', 'pause:key', 'inside')
            if scoped:
                query(peer, 'EVAL', "return redis.call('SET',KEYS[1],'scoped')", 1, 'pause:key')
            query(peer, 'EXEC')
            query(control, 'GET', 'pause:key')
            pending = paused(peer, 'SET', 'pause:key', 'after')
            query(control, 'CLIENT', 'UNPAUSE')
            completed(pending, 'write after paused EXEC')

        query(peer, 'MULTI')
        query(peer, 'CLIENT', 'PAUSE', 1000, 'WRITE')
        query(peer, 'CLIENT', 'UNPAUSE')
        query(peer, 'EXEC')
        query(peer, 'SET', 'pause:key', 'not paused')

        # Lazy field reads remain logically expired while their metadata is
        # retained; ordinary active expiry resumes after early UNPAUSE.
        query(control, 'HSET', 'pause:hash', 'short', 'x', 'long', 'y')
        query(control, 'HPEXPIRE', 'pause:hash', 80, 'FIELDS', 1, 'short')
        query(control, 'SADD', 'pause:set', 'short', 'long')
        query(control, 'SPEXPIRE', 'pause:set', 80, 'MEMBERS', 1, 'short')
        query(control, 'SET', 'pause:expiry', 'value', 'PX', 80)
        query(control, 'CLIENT', 'PAUSE', 1000, 'WRITE')
        time.sleep(.12)
        query(control, 'HGET', 'pause:hash', 'short')
        query(control, 'HGETALL', 'pause:hash')
        assert query(control, 'HLEN', 'pause:hash') == [':', '2']
        query(control, 'SISMEMBER', 'pause:set', 'short')
        query(control, 'SMEMBERS', 'pause:set')
        assert query(control, 'SCARD', 'pause:set') == [':', '2']
        query(control, 'GET', 'pause:expiry')
        query(control, 'CLIENT', 'UNPAUSE')
        deadline = time.monotonic() + 3
        while control.request('HLEN', 'pause:hash') != [':', '1']:
            assert time.monotonic() < deadline, 'field expiry stayed suspended'
            time.sleep(.02)
        rows.append(['field maintenance resumed', [':', '1']])
        while control.request('SCARD', 'pause:set') != [':', '1']:
            assert time.monotonic() < deadline, 'set member expiry stayed suspended'
            time.sleep(.02)
        rows.append(['set maintenance resumed', [':', '1']])

        pending = paused(peer, 'BLPOP', 'pause:missing', .12)
        query(control, 'CLIENT', 'PAUSE', 1000, 'ALL')
        started = time.monotonic()
        completed(pending, 'already blocked request times out')
        assert time.monotonic() - started < .8
        query(control, 'CLIENT', 'UNPAUSE')
        query(control, 'GET', 'pause:key')
    return rows


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ('redis-server', 'nazo-server'):
        parser.add_argument('--' + name, required=True, type=lambda p: Path(p).resolve())
    args = parser.parse_args()
    checked = 0
    with reference(args) as redis:
        expected = {version: flow(redis, version) for version in (2, 3)}
        assert all(value for rows in expected.values() for name, value in rows
                   if name == 'ALL postpones UNPAUSE until the deadline')
        for mode in (None, 'write-group', 'sync-group'):
            with TemporaryDirectory() as directory, server(args.nazo_server, Path(directory), mode) as nazo:
                for version, before in expected.items():
                    actual = flow(nazo, version)
                    assert actual == before, (mode, version, [pair for pair in zip(before, actual, strict=True) if pair[0] != pair[1]])
                    checked += len(before)
    print(json.dumps({'client_pause_flow_checks': checked, 'differences': 0,
                      'modes': ['memory', 'write-group', 'sync-group'], 'protocols': [2, 3]}), flush=True)


if __name__ == '__main__':
    main()
