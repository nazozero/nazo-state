"""Replication client roles, lifecycle, pause admission and observed command order."""
import argparse
from contextlib import ExitStack, closing
import json
from pathlib import Path
import queue
import re
from tempfile import TemporaryDirectory
import threading

from matrix import reference
from monitor import normalize
from replication_offsets import eventually, info
from streams import server
from wire import Connection


def clients(connection, kind):
    reply = connection.request('CLIENT', 'LIST', 'TYPE', kind)
    assert reply[0] in ('$', '='), reply
    raw = bytes.fromhex(reply[1])
    if reply[0] == '=':
        raw = raw[4:]
    return [dict(part.split('=', 1) for part in line.split())
            for line in raw.decode().splitlines()]


def exercise(primary_port, replica_port, version):
    rows = []
    with ExitStack() as stack:
        primary = stack.enter_context(closing(Connection(primary_port, version)))
        replica = stack.enter_context(closing(Connection(replica_port, version)))
        primary.request('CONFIG', 'SET', 'repl-diskless-sync-delay', 0)
        primary.request('CONFIG', 'SET', 'repl-ping-replica-period', 3600)
        assert replica.request('REPLICAOF', '127.0.0.1', primary_port) == ['+', 'OK']
        assert eventually(lambda: info(replica).get('master_link_status') == 'up', 8)
        assert primary.request('SET', 'replication-role-warmup', 'ready') == ['+', 'OK']
        assert primary.request('WAIT', 1, 2000) == [':', '1']
        masters, replicas = clients(replica, 'master'), clients(primary, 'replica')
        assert len(masters) == len(replicas) == 1, (masters, replicas)
        rows.append(('replication flags', 'M' in masters[0]['flags'], 'S' in replicas[0]['flags']))
        rows.append(('slave alias', [r['id'] for r in clients(primary, 'slave')] == [replicas[0]['id']]))
        rows.append(('master excluded from normal', masters[0]['id'] not in [r['id'] for r in clients(replica, 'normal')]))
        rows.append(('replica excluded from normal', replicas[0]['id'] not in [r['id'] for r in clients(primary, 'normal')]))

        monitor = stack.enter_context(closing(Connection(replica_port, version)))
        assert monitor.request('MONITOR') == ['+', 'OK']
        primary.request('SET', 'replica-monitor-one', '1')
        primary.request('MULTI')
        primary.request('SET', 'replica-monitor-two', '2')
        primary.request('SET', 'replica-monitor-three', '3')
        primary.request('EXEC')
        assert primary.request('WAIT', 1, 2000) == [':', '1']
        replica.request('ECHO', 'replica-monitor-end')
        frames = []
        while True:
            event = normalize(monitor.read())
            if event[0] != 'monitor':
                continue
            command = event[-1]
            if command == '"ECHO" "replica-monitor-end"':
                break
            if 'replica-monitor-' in command or command in ('"MULTI"', '"EXEC"'):
                frames.append([event[1], command])
        rows.append(('replicated monitor commands once and ordered', frames))

        # An upstream MASTER obeys CLIENT PAUSE; only downstream SLAVE
        # connections are exempt from the local client pause.
        assert replica.request('CLIENT', 'PAUSE', 3000, 'ALL') == ['+', 'OK']
        primary.request('SET', 'replica-paused-write', 'caught-up')
        rows.append(('local pause postpones upstream writes', primary.request('WAIT', 1, 500)))
        replica.request('CLIENT', 'UNPAUSE')
        # UNPAUSE/expiry releases independent connections; it is not a
        # replication visibility barrier. Observe the same acknowledged offset
        # before reading data from the other socket.
        assert primary.request('WAIT', 1, 2000) == [':', '1']
        rows.append(('paused write applied', replica.request('GET', 'replica-paused-write')))
        replica.request('CLIENT', 'PAUSE', 30, 'ALL')
        primary.request('SET', 'replica-timed-pause', 'resumed')
        rows.append(('timed pause resumes upstream without another client', primary.request('WAIT', 1, 1000)))
        # RESET disables this stream before the separate causal test below.
        monitor.request('RESET')

        first_master = masters[0]['id']
        first_replica = replicas[0]['id']
        rows.append(('kill upstream connection', replica.request('CLIENT', 'KILL', 'ID', first_master)))
        assert eventually(lambda: (r if len(r := clients(primary, 'replica')) == 1 and r[0]['id'] != first_replica else False), 8)
        assert eventually(lambda: info(replica).get('master_link_status') == 'up', 8)
        masters = clients(replica, 'master')
        assert len(masters) == 1, masters
        rows.append(('partial resync keeps master client identity', masters[0]['id'] == first_master))
        rows.append(('upstream bypasses local user grants', masters[0]['user']))
        first_replica = clients(primary, 'replica')[0]['id']
        rows.append(('kill downstream connection', primary.request('CLIENT', 'KILL', 'ID', first_replica)))
        assert eventually(lambda: (r if len(r := clients(primary, 'replica')) == 1 and r[0]['id'] != first_replica else False), 8)
        assert eventually(lambda: info(replica).get('master_link_status') == 'up', 8)
        primary.request('SET', 'replication-role-resumed', 'yes')
        assert primary.request('WAIT', 1, 2000) == [':', '1']
        rows.append(('reconnected replication applies', replica.request('GET', 'replication-role-resumed')))

        rows.extend(script_snapshot(primary_port, replica_port, version))
        rows.append(causal_order(primary_port, replica_port, version))
        rows.append(('detach upstream', replica.request('REPLICAOF', 'NO', 'ONE')))
        rows.append(('master role removed after detach', eventually(lambda: not clients(replica, 'master'))))
        rows.append(('replica role removed after detach', eventually(lambda: not clients(primary, 'replica'))))
    return rows


def script_snapshot(primary_port, replica_port, version):
    with closing(Connection(primary_port, version)) as primary, closing(Connection(replica_port, version)) as control, closing(Connection(replica_port, version)) as monitor:
        control.request('CONFIG', 'SET', 'busy-reply-threshold', 1)
        monitor.request('MONITOR')
        completed = queue.Queue()

        def script():
            try:
                with closing(Connection(replica_port, version)) as c:
                    completed.put(c.request('EVAL_RO', 'while true do end', 0))
            except BaseException as error:
                completed.put(error)

        worker = threading.Thread(target=script, daemon=True)
        worker.start()
        while True:
            event = normalize(monitor.read())
            if event[0] == 'monitor' and event[-1].startswith('"EVAL_RO"'):
                break
        primary.request('SET', 'replica-script-snapshot', 'after-script')
        waiting = primary.request('WAIT', 1, 40)
        killed = control.request('SCRIPT', 'KILL')
        assert killed == ['+', 'OK'], killed
        reply = completed.get(timeout=4)
        worker.join(timeout=1)
        assert isinstance(reply, list) and reply[0] == '-' and 'Script killed by user' in reply[1], reply
        caught_up = primary.request('WAIT', 1, 2000)
        value = control.request('GET', 'replica-script-snapshot')
        return [('upstream waits for script snapshot', waiting),
                ('SCRIPT KILL reachable with pending upstream', killed),
                ('upstream resumes after script', caught_up, value)]


def causal_order(primary_port, replica_port, version):
    count = 200
    with closing(Connection(primary_port, version)) as setup, closing(Connection(replica_port, version)) as observer, closing(Connection(replica_port, version)) as monitor:
        setup.request('SET', 'replica-causal', 0)
        assert setup.request('WAIT', 1, 2000) == [':', '1']
        monitor.request('MONITOR')
        completed = queue.Queue()

        def worker(read):
            try:
                values = []
                with closing(Connection(replica_port if read else primary_port, version)) as c:
                    for i in range(1, count + 1):
                        reply = c.request('GET', 'replica-causal') if read else c.request('SET', 'replica-causal', i)
                        if read:
                            values.append(int(bytes.fromhex(reply[1])))
                    if not read:
                        assert c.request('WAIT', 1, 2000) == [':', '1']
                completed.put((read, values))
            except BaseException as error:
                completed.put(error)

        workers = [threading.Thread(target=worker, args=(read,), daemon=True) for read in (False, True)]
        for worker_thread in workers:
            worker_thread.start()
        actual = []
        for _ in workers:
            result = completed.get(timeout=8)
            if isinstance(result, BaseException):
                raise result
            if result[0]:
                actual = result[1]
        for worker_thread in workers:
            worker_thread.join(timeout=1)
        observer.request('ECHO', 'replica-causal-end')
        last, replayed = 0, []
        while True:
            event = normalize(monitor.read())
            if event[0] != 'monitor':
                continue
            command = event[-1]
            if command == '"ECHO" "replica-causal-end"':
                break
            if command == '"GET" "replica-causal"':
                replayed.append(last)
            match = re.fullmatch(r'"SET" "replica-causal" "(\d+)"', command)
            if match:
                last = int(match[1])
        assert len(actual) == len(replayed) == count, (len(actual), len(replayed))
        inversions = sum(left != right for left, right in zip(actual, replayed))
        assert not inversions, (inversions, 'replicated MONITOR causal inversions')
        return ('replicated causal reads', count, inversions)


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('--redis-server', required=True)
    p.add_argument('--nazo-server')
    p.add_argument('--output', type=Path, required=True)
    args = p.parse_args()
    rows, checks, differences = [], 0, 0
    for version in (2, 3):
        with reference(args, 'bare') as primary, reference(args, 'bare') as replica:
            expected = exercise(primary, replica, version)
        if not args.nazo_server:
            rows.append(dict(version=version, reference=expected))
            continue
        for mode in (None, 'write-group', 'sync-group'):
            with TemporaryDirectory() as directory, ExitStack() as stack:
                root = Path(directory)
                (root / 'primary').mkdir()
                (root / 'replica').mkdir()
                actual = exercise(stack.enter_context(server(args.nazo_server, root / 'primary', mode)),
                                  stack.enter_context(server(args.nazo_server, root / 'replica', mode)), version)
            assert len(actual) == len(expected)
            for index, (left, right) in enumerate(zip(expected, actual)):
                checks += 1
                if left != right:
                    differences += 1
                    print(json.dumps(dict(version=version, mode=mode, index=index, reference=left, candidate=right)), flush=True)
            rows.append(dict(version=version, mode=mode or 'memory', reference=expected, candidate=actual))
    args.output.write_text(json.dumps(dict(checks=checks, differences=differences, rows=rows), separators=(',', ':')) + '\n')
    print(json.dumps(dict(checks=checks, differences=differences)))
    raise SystemExit(bool(differences))


if __name__ == '__main__':
    main()
