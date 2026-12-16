"""Bounded shard-query admission, deadline wakeups and post-timeout connection reuse."""
import argparse
from concurrent.futures import ThreadPoolExecutor
from contextlib import closing
import json
from pathlib import Path
import select
import socket
from tempfile import TemporaryDirectory
from threading import Event, Thread
import time

from streams import server
from persistence import plain
from wire import Connection


def run(args, output):
    checks = 0
    def check(case, passed, **evidence):
        nonlocal checks
        checks += 1
        output.write(json.dumps(dict(case=case, passed=passed, **evidence))+'\n'); output.flush()
        assert passed, case
    with TemporaryDirectory() as temporary, socket.socket() as listener:
        listener.bind(('127.0.0.1', 0)); listener.listen(64); listener.settimeout(.1)
        stop, connections, high_water = Event(), [], [0]
        def accept():
            while not stop.is_set():
                ready, _, _ = select.select([listener, *connections], [], [], .1)
                for connection in list(connections):
                    if connection in ready:
                        try: data = connection.recv(65536)
                        except OSError: data = b''
                        if not data:
                            connections.remove(connection); connection.close()
                if listener in ready:
                    connection, _ = listener.accept(); connections.append(connection)
                    high_water[0] = max(high_water[0], len(connections))
        thread = Thread(target=accept, daemon=True); thread.start()
        try:
            with server(args.nazo_server, Path(temporary), clients=128) as port, closing(Connection(port)) as control:
                assert control.request('TS.ADD', 'one', 1, 1, 'LABELS', 'site', 'one')[0] == ':'
                def configure(remote):
                    command = ['TIMESERIES.CLUSTERSET', 'HASHFUNC', 'CRC16', 'NUMSLOTS', 16384,
                               'MYID', 'a', 'RANGES', 2 if remote else 1,
                               'SHARD', 'a', 'SLOTRANGE', 0, 8191 if remote else 16383,
                               'ADDR', f'@127.0.0.1:{port}', 'MASTER']
                    if remote:
                        command += ['SHARD', 'b', 'SLOTRANGE', 8192, 16383,
                                    'ADDR', f'@127.0.0.1:{listener.getsockname()[1]}', 'MASTER']
                    return control.request(*command)
                check('explicit local test topology', configure(True) == ['+', 'OK'])
                clients = [Connection(port, 2+(index%2)) for index in range(80)]
                for client in clients: client.sock.settimeout(8)
                start = Event()
                def query(client):
                    start.wait()
                    began = time.monotonic()
                    response = client.request('TS.MGET', 'FILTER', 'site=one')
                    return response, time.monotonic()-began
                try:
                    with ThreadPoolExecutor(max_workers=len(clients)) as pool:
                        pending = [pool.submit(query, client) for client in clients]
                        began = time.monotonic(); start.set()
                        pings = []
                        while time.monotonic()-began < .5:
                            at = time.monotonic()
                            pong = control.request('PING')
                            pings.append((pong, time.monotonic()-at)); time.sleep(.02)
                        replies = [item.result(8) for item in pending]
                    timeout = 'A multi-keys command failed because at least one shard did not reply within the given timeframe.'
                    queue = 'ERR Time-series query queue is full'
                    types = {}
                    for response, elapsed in replies:
                        types[response[1]] = types.get(response[1], 0)+1
                    check('every pending task returns an explicit error', all(reply[0] == '-' for reply, _ in replies), replies=types)
                    check('whole-request deadlines bound admitted and queued work',
                          max(elapsed for _, elapsed in replies) < 7, maximum_seconds=max(elapsed for _, elapsed in replies))
                    check('nonresponding shard leaves reactor live',
                          all(reply == ['+', 'PONG'] for reply, _ in pings) and max(elapsed for _, elapsed in pings) < .5,
                          ping_count=len(pings), maximum_seconds=max(elapsed for _, elapsed in pings))
                    check('fanout connections remain bounded', high_water[0] <= 4, high_water=high_water[0])
                    check('queue rejects excess work', any(reply == ['-', queue] for reply, _ in replies), replies=types)
                    check('admitted timeout uses the module reply', any(reply == ['-', timeout] for reply, _ in replies), replies=types)
                    check('topology can be refreshed after a stalled batch', configure(False) == ['+', 'OK'])
                    for index, client in enumerate(clients):
                        check(f'connection{index}/reply framing after timeout', client.request('PING') == ['+', 'PONG'])
                    check('query service remains usable after saturation', control.request('TS.MGET', 'FILTER', 'site=one')[0] == '*')
                    until = time.monotonic()+1
                    calls = failed = 0
                    while time.monotonic() < until:
                        info = plain(control.request('INFO', 'COMMANDSTATS'))
                        row = next((row for row in info.splitlines() if row.startswith('cmdstat_ts.mget:')), '')
                        if row:
                            details = dict(item.split('=', 1) for item in row.split(':', 1)[1].split(','))
                            calls = int(details['calls'])
                            failed = int(details['failed_calls'])
                        if calls == 81 and failed == 80: break
                        time.sleep(.01)
                    check('each async, rejected and local query counted once', calls == 81, calls=calls)
                    check('async errors reach command diagnostics', failed == 80, failed_calls=failed)
                finally:
                    for client in clients: client.close()
        finally:
            stop.set(); thread.join(1)
            for connection in connections: connection.close()
    return dict(checks=checks)


if __name__ == '__main__':
    parser = argparse.ArgumentParser()
    parser.add_argument('--nazo-server', required=True, type=Path)
    parser.add_argument('--output', required=True, type=Path)
    args = parser.parse_args()
    with args.output.open('w') as output:
        result = run(args, output)
    print(json.dumps(result, sort_keys=True))
