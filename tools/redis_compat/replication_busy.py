"""Replica feedback and pre-existing blocked clients during bounded Lua work.

The script always terminates by itself. Observations use causal state, not an
equality assertion on implementation-specific replication byte offsets.
"""
import argparse
from concurrent.futures import ThreadPoolExecutor
from contextlib import ExitStack, closing
import json
from pathlib import Path
import select
import socket
import tempfile
import time

from lua_busy import delay
from matrix import reference
from replication_offsets import Replica, eventually, info, offset
from streams import server
from wire import Connection


def flow(port, protocol, configure_reference=False):
    results, raw = [], []
    with ExitStack() as stack, ThreadPoolExecutor(max_workers=4) as pool:
        control, writer, blocked, script = [
            stack.enter_context(closing(Connection(port, protocol))) for _ in range(4)
        ]
        def query(client, *args):
            value = client.request(*args)
            raw.append([list(args), value])
            return value

        if configure_reference:
            query(control, 'CONFIG', 'SET', 'repl-diskless-sync-delay', 0)
            query(control, 'CONFIG', 'SET', 'repl-ping-replica-period', 3600)
        query(control, 'CONFIG', 'SET', 'lua-time-limit', 15)
        replica = stack.enter_context(closing(Replica(port)))
        leaving = stack.enter_context(closing(Replica(port)))
        query(writer, 'SET', 'busy-replica-warmup', 'value')
        warmup = offset(control)
        for peer in (replica, leaving):
            peer.consume(warmup)
            peer.ack(warmup)
        assert eventually(lambda: writer.request('WAIT', 2, 1) == [':', '2'])

        query(writer, 'SET', 'busy-replica-pending', 'value')
        target = offset(control)
        for peer in (replica, leaving):
            peer.consume(target)
        waiter = pool.submit(writer.request, 'WAIT', 1, 60)
        # GETACK proves WAIT is already registered before starting the script.
        asked = eventually(lambda: (at if (at := offset(control)) > target else False))
        assert asked, 'WAIT did not request a replica ACK'
        for peer in (replica, leaving):
            peer.consume(asked)
        blocked_id = query(blocked, 'CLIENT', 'ID')[1].encode()
        list_waiter = pool.submit(blocked.request, 'BLPOP', 'busy-replica-list', .06)
        def list_is_blocked():
            listing = bytes.fromhex(control.request('CLIENT', 'LIST')[1])
            for row in listing.splitlines():
                fields = dict(part.split(b'=', 1) for part in row.split() if b'=' in part)
                if fields.get(b'id') == blocked_id:
                    return b'b' in fields.get(b'flags', b'')
            return False
        assert eventually(list_is_blocked), 'BLPOP did not enter the blocked state'

        pending = pool.submit(script.request, 'EVAL', delay(.8) + 'return 42', 0)
        def is_busy():
            reply = control.request('PING')
            return reply if reply[0] == '-' and reply[1].startswith('BUSY ') else False
        assert eventually(is_busy), 'bounded Lua work did not enter BUSY'
        stats = query(control, 'FUNCTION', 'STATS')
        results.append(('FUNCTION STATS rejects EVAL promptly with replication active',
                        stats[0] == '-' and stats[1].startswith('BUSY ') and not pending.done()))
        # A downstream that disconnects must be released while the history lock
        # belongs to EVAL. Its worker must continue reading feedback in that time.
        leaving.connection.sock.shutdown(socket.SHUT_WR)
        disconnected = bool(select.select([leaving.connection.sock], [], [], .15)[0])
        if disconnected:
            disconnected = leaving.connection.sock.recv(1) == b''
        results.append(('downstream disconnect completes while the script runs',
                        disconnected and not pending.done()))
        replica.ack(asked)
        time.sleep(.08)
        results.append(('expired WAIT remains blocked during Lua execution', not waiter.done()))
        results.append(('expired BLPOP remains blocked during Lua execution', not list_waiter.done()))
        killed = query(control, 'SCRIPT', 'KILL')
        results.append(('SCRIPT KILL remains reachable with replication active', killed == ['+', 'OK']))
        completed = pending.result(timeout=4)
        raw.append(['bounded script completion', completed])
        results.append(('read-only script is cancelled before its natural completion',
                        completed[0] == '-' and 'Script killed by user with SCRIPT KILL' in completed[1]))
        waited = waiter.result(timeout=4)
        listed = list_waiter.result(timeout=4)
        raw.extend([['WAIT completion', waited], ['BLPOP completion', listed]])
        results.append(('WAIT counts feedback accepted during the script', waited == [':', '1']))
        results.append(('BLPOP timeout resumes after the script', listed == (['*', None] if protocol == 2 else ['_', ''])))
        results.append(('disconnected replica is removed from the live registry',
                        int(info(control)['connected_slaves']) == 1))
    return results, raw


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--redis-server', required=True)
    parser.add_argument('--nazo-server', required=True)
    parser.add_argument('--output', type=Path)
    args = parser.parse_args()
    checks = differences = 0
    with ExitStack() as stack:
        output = stack.enter_context(args.output.open('w')) if args.output else None
        for mode in (None, 'sync-group'):
            directory = Path(stack.enter_context(tempfile.TemporaryDirectory()))
            with reference(args, 'bare') as left, server(args.nazo_server, directory, mode) as right:
                for protocol in (2, 3):
                    expected, lraw = flow(left, protocol, True)
                    assert all(value for _, value in expected), (expected, lraw)
                    actual, rraw = flow(right, protocol)
                    scope = dict(mode=mode or 'memory', protocol=protocol)
                    if output:
                        output.write(json.dumps(dict(scope=scope, reference=expected, candidate=actual,
                                                     reference_raw=lraw, candidate_raw=rraw)) + '\n')
                        output.flush()
                    for index, (a, b) in enumerate(zip(expected, actual, strict=True)):
                        checks += 1
                        differences += a != b
                        if a != b:
                            print(json.dumps(dict(scope=scope, index=index, reference=a, candidate=b)), flush=True)
    print(json.dumps(dict(checks=checks, differences=differences)))
    raise SystemExit(bool(differences))


if __name__ == '__main__':
    main()
