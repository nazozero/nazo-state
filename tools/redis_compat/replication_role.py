"""ROLE exposes a replication cursor only while the upstream is connected."""
import argparse
from contextlib import ExitStack, closing
import json
from pathlib import Path
import socket
from tempfile import TemporaryDirectory
import time

from persistence import plain, redis_server
from streams import server
from topology import wait_for
from wire import Connection


def run(args, output):
    checks = failures = 0
    modes = [('redis', None)]
    if args.nazo_server:
        modes += [('nazo-memory', None), ('nazo-sync', 'sync')]
    for mode, durability in modes:
      for protocol in (2, 3):
        with TemporaryDirectory() as temporary, ExitStack() as stack:
            root = Path(temporary)
            def instance(directory):
                directory.mkdir()
                return (redis_server(args, directory) if mode == 'redis'
                        else server(args.nazo_server, directory, durability))
            replica = stack.enter_context(instance(root / 'replica'))
            c = stack.enter_context(closing(Connection(replica, protocol)))

            def check(label, actual, expected):
                nonlocal checks, failures
                checks += 1
                equal = actual == expected
                failures += not equal
                output.write(json.dumps(dict(mode=mode, protocol=protocol, case=label,
                                             actual=actual, expected=expected, equal=equal)) + '\n')
                output.flush()

            def role(label, reply=None):
                reply = c.request('ROLE') if reply is None else reply
                output.write(json.dumps(dict(mode=mode, protocol=protocol, observation=label,
                                             monotonic=time.monotonic(), reply=reply)) + '\n')
                output.flush()
                return plain(reply)

            # A locally owned listening socket accepts no handshake. This
            # guarantees a configured upstream without an established master.
            with socket.socket() as unavailable:
                unavailable.bind(('127.0.0.1', 0))
                unavailable.listen()
                port = unavailable.getsockname()[1]
                check('configure unavailable upstream', c.request('REPLICAOF', '127.0.0.1', port), ['+', 'OK'])
                current = role('initial disconnected ROLE')
                check('disconnected identity and cursor', current[:3] + current[4:],
                      ['slave', '127.0.0.1', port, -1])
                check('initial upstream is not connected', current[3] == 'connected', False)
                check('begin ROLE transaction', c.request('MULTI'), ['+', 'OK'])
                check('queue ROLE', c.request('ROLE'), ['+', 'QUEUED'])
                reply = c.request('EXEC')
                check('one ROLE result in EXEC', (reply[0], len(reply[1])), ('*', 1))
                current = role('disconnected ROLE in EXEC', reply[1][0])
                check('EXEC disconnected cursor', current[4], -1)

            with ExitStack() as upstream:
                primary = upstream.enter_context(instance(root / 'primary'))
                p = upstream.enter_context(closing(Connection(primary, protocol)))
                check('switch to real upstream', c.request('REPLICAOF', '127.0.0.1', primary), ['+', 'OK'])
                wait_for(lambda: (value := plain(c.request('ROLE')))[0] == 'slave'
                         and value[3] == 'connected', timeout=15)
                check('write replicated value', p.request('SET', 'role:cursor', 'committed'), ['+', 'OK'])
                check('upstream acknowledges committed prefix', p.request('WAIT', 1, 3000), [':', '1'])
                current = role('connected ROLE')
                check('connected role has a positive cursor', current[3] == 'connected' and current[4] > 0, True)
                check('replica received committed value', c.request('GET', 'role:cursor'), ['$', b'committed'.hex()])
            # Exiting the owned primary closes its sockets. A cached resume
            # offset remains useful internally but ROLE must now report -1.
            wait_for(lambda: plain(c.request('ROLE'))[3] != 'connected', timeout=8)
            current = role('disconnected ROLE after an established stream')
            check('disconnect hides the cached cursor', current[4], -1)
    return dict(checks=checks, failures=failures)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--redis-server', type=Path, required=True)
    parser.add_argument('--modules', type=Path, required=True)
    parser.add_argument('--nazo-server', type=Path)
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    with args.output.open('w') as output:
        summary = run(args, output)
    print(json.dumps(summary, sort_keys=True))
    raise SystemExit(bool(summary['failures']))
