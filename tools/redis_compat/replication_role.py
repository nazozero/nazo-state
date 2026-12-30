"""ROLE exposes a replication cursor only while the upstream is connected."""
from functools import partial
from compat_support import record_check, run_checks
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


def check_replication_protocol(args, mode, durability, protocol, summary, output):
    with TemporaryDirectory() as temporary, ExitStack() as stack:
        root = Path(temporary)
        def instance(directory):
            directory.mkdir()
            return (redis_server(args, directory) if mode == 'redis'
                    else server(args.nazo_server, directory, durability))
        replica = stack.enter_context(instance(root / 'replica'))
        c = stack.enter_context(closing(Connection(replica, protocol)))

        check = partial(record_check, summary, output, mode=mode, protocol=protocol)

        def role(label, reply=None):
            reply = c.request('ROLE') if reply is None else reply
            output.write(json.dumps({'mode': mode, 'protocol': protocol, 'observation': label,
                                     'monotonic': time.monotonic(), 'reply': reply}) + '\n')
            output.flush()
            return plain(reply)

        # A locally owned listening socket accepts no handshake. This
        # guarantees a configured upstream without an established master.
        with socket.socket() as unavailable:
            unavailable.bind(('127.0.0.1', 0))
            unavailable.listen()
            port = unavailable.getsockname()[1]
            check('configure unavailable upstream', actual=c.request('REPLICAOF', '127.0.0.1', port), expected=['+', 'OK'])
            current = role('initial disconnected ROLE')
            check('disconnected identity and cursor', actual=current[:3] + current[4:],
                  expected=['slave', '127.0.0.1', port, -1])
            check('initial upstream is not connected', actual=current[3] == 'connected', expected=False)
            check('begin ROLE transaction', actual=c.request('MULTI'), expected=['+', 'OK'])
            check('queue ROLE', actual=c.request('ROLE'), expected=['+', 'QUEUED'])
            reply = c.request('EXEC')
            check('one ROLE result in EXEC', actual=(reply[0], len(reply[1])), expected=('*', 1))
            current = role('disconnected ROLE in EXEC', reply[1][0])
            check('EXEC disconnected cursor', actual=current[4], expected=-1)

        with ExitStack() as upstream:
            primary = upstream.enter_context(instance(root / 'primary'))
            p = upstream.enter_context(closing(Connection(primary, protocol)))
            check('switch to real upstream', actual=c.request('REPLICAOF', '127.0.0.1', primary), expected=['+', 'OK'])
            wait_for(lambda: (value := plain(c.request('ROLE')))[0] == 'slave'
                     and value[3] == 'connected', timeout=15)
            check('write replicated value', actual=p.request('SET', 'role:cursor', 'committed'), expected=['+', 'OK'])
            check('upstream acknowledges committed prefix', actual=p.request('WAIT', 1, 3000), expected=[':', '1'])
            current = role('connected ROLE')
            check('connected role has a positive cursor', actual=current[3] == 'connected' and current[4] > 0, expected=True)
            check('replica received committed value', actual=c.request('GET', 'role:cursor'), expected=['$', b'committed'.hex()])
        # Exiting the owned primary closes its sockets. A cached resume
        # offset remains useful internally but ROLE must now report -1.
        wait_for(lambda: plain(c.request('ROLE'))[3] != 'connected', timeout=8)
        current = role('disconnected ROLE after an established stream')
        check('disconnect hides the cached cursor', actual=current[4], expected=-1)


def run(args, output):
    summary = {'checks': 0, 'failures': 0}
    modes = [('redis', None)]
    if args.nazo_server:
        modes += [('nazo-memory', None), ('nazo-sync', 'sync')]
    for mode, durability in modes:
        for protocol in (2, 3):
            check_replication_protocol(args, mode, durability, protocol, summary, output)
    return summary


if __name__ == '__main__':
    run_checks(__doc__, run)
