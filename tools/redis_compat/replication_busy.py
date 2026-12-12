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
    origin = time.monotonic()
    timeout = 1.0
    timing = dict(clock='time.monotonic', timeout_seconds=timeout)
    raw.append(['timing', timing])
    def stamp(name):
        timing[name] = time.monotonic() - origin
        return timing[name]

    def timed_request(client, name, *args):
        stamp(name + '_started')
        try:
            return client.request(*args)
        finally:
            stamp(name + '_completed')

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
        blocked_id = query(blocked, 'CLIENT', 'ID')[1].encode()

        query(writer, 'SET', 'busy-replica-pending', 'value')
        target = offset(control)
        for peer in (replica, leaving):
            peer.consume(target)
        # Complete replica setup before starting the timeout window. Both
        # request start and observed registration bound the server deadline.
        waiter = pool.submit(timed_request, writer, 'wait', 'WAIT', 1, int(timeout * 1000))
        # GETACK proves WAIT is already registered before starting the script.
        asked = eventually(lambda: (at if (at := offset(control)) > target else False))
        assert asked, 'WAIT did not request a replica ACK'
        for peer in (replica, leaving):
            commands = peer.consume(asked)
            assert any(c[:2] == [b'REPLCONF', b'GETACK'] for c in commands), commands
        stamp('wait_registered')
        list_waiter = pool.submit(timed_request, blocked, 'blpop', 'BLPOP', 'busy-replica-list', timeout)
        def list_is_blocked():
            listing = bytes.fromhex(control.request('CLIENT', 'LIST')[1])
            for row in listing.splitlines():
                fields = dict(part.split(b'=', 1) for part in row.split() if b'=' in part)
                if fields.get(b'id') == blocked_id:
                    return b'b' in fields.get(b'flags', b'')
            return False
        assert eventually(list_is_blocked), 'BLPOP did not enter the blocked state'
        stamp('blpop_registered')

        pending = pool.submit(timed_request, script, 'script', 'EVAL', delay(3) + 'return 42', 0)
        def is_busy():
            reply = control.request('PING')
            return reply if reply[0] == '-' and reply[1].startswith('BUSY ') else False
        assert eventually(is_busy), 'bounded Lua work did not enter BUSY'
        busy = stamp('busy_observed')
        earliest_deadline = min(timing[name + '_started'] + timeout for name in ('wait', 'blpop'))
        latest_deadline = max(timing[name + '_registered'] + timeout for name in ('wait', 'blpop'))
        # A slow setup must fail as an invalid timing window, not be reported
        # as a server completing WAIT during Lua. Do not retry until it passes.
        assert busy < earliest_deadline, ('setup exceeded the timeout before BUSY', timing)
        timing['wait_pending_at_busy'] = not waiter.done()
        timing['blpop_pending_at_busy'] = not list_waiter.done()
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
        time.sleep(max(0, origin + latest_deadline + .05 - time.monotonic()))
        stamp('deadlines_elapsed')
        assert not pending.done(), ('bounded script ended before the timeout observation', timing)
        timing['wait_pending_before_ack'] = not waiter.done()
        timing['blpop_pending_before_ack'] = not list_waiter.done()
        replica.ack(asked)
        stamp('ack_sent')
        time.sleep(.02)
        stamp('after_ack_observed')
        results.append(('expired WAIT remains blocked during Lua execution',
                        timing['wait_pending_at_busy'] and timing['wait_pending_before_ack'] and not waiter.done()))
        results.append(('expired BLPOP remains blocked during Lua execution',
                        timing['blpop_pending_at_busy'] and timing['blpop_pending_before_ack'] and not list_waiter.done()))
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
