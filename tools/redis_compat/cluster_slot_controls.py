"""Single-primary Cluster control replies and native Sync recovery after ACK."""
import argparse
from contextlib import closing
import json
from pathlib import Path
from tempfile import TemporaryDirectory

from persistence import plain, redis_server
from streams import server
from topology import free_port, wait_for
from wire import Connection


def exercise(args, output, protocol, mode, directory, rows):
    extra = ['--cluster-enabled', 'yes', '--cluster-bus-port-protected-mode', 'no',
             '--cluster-port', str(free_port()), '--cluster-node-timeout', '1000',
             '--cluster-config-file', str(directory / 'nodes.conf')]

    def boot():
        if mode == 'redis':
            return redis_server(args, directory, extra_args=extra)
        return server(args.nazo_server, directory, 'sync', extra_args=extra)

    def check(label, command, expected, view=lambda response: response):
        response = client.request(*command)
        actual = view(response)
        row = dict(mode=mode, protocol=protocol, case=label, request=command,
                   response=response, expected=expected, actual=actual, equal=actual == expected)
        rows.append(row)
        output.write(json.dumps(row) + '\n')
        output.flush()
        return response

    def state(label, epoch, slots):
        def view(reply):
            info = dict(line.split(':', 1) for line in plain(reply).splitlines() if ':' in line)
            return [int(info[key]) for key in ('cluster_current_epoch', 'cluster_my_epoch',
                                                'cluster_slots_assigned')]
        check(label, ['CLUSTER', 'INFO'], [epoch, epoch, slots], view)

    def assign():
        check('assign slots', ['CLUSTER', 'ADDSLOTSRANGE', 0, 16383], ok)
        wait_for(lambda: 'cluster_state:ok' in plain(client.request('CLUSTER', 'INFO')))

    def stats(label, tail, expected):
        def row(n, count):
            entry = [['$', b'key-count'.hex()], [':', str(count)]]
            fields = ['*', entry] if protocol == 2 else ['%', [entry]]
            return ['*', [[':', str(n)], fields]]
        check(label, ['CLUSTER', 'SLOT-STATS', *tail],
              ['*', [row(n, count) for n, count in expected]])

    ok = ['+', 'OK']
    queued = ['+', 'QUEUED']
    flush = ['CLUSTER', 'FLUSHSLOTS']
    bump = ['CLUSTER', 'BUMPEPOCH']
    occupied = ['-', 'ERR DB must be empty to perform CLUSTER FLUSHSLOTS.']
    with boot() as port, closing(Connection(port, protocol)) as client:
        identity = client.request('CLUSTER', 'MYID')
        check('local reports', ['CLUSTER', 'COUNT-FAILURE-REPORTS', plain(identity)], [':', '0'])
        check('unknown reports', ['CLUSTER', 'COUNT-FAILURE-REPORTS', 'bad'], ['-', 'ERR Unknown node bad'])
        check('cluster help', ['CLUSTER', 'HELP'], True,
              lambda r: r[0] == '*' and all(t == '+' for t, _ in r[1])
              and ['+', 'BUMPEPOCH'] in r[1] and ['+', 'SLOT-STATS'] in r[1])
        stats('unassigned', ['SLOTSRANGE', 0, 100], [])
        state('fresh', 0, 0)
        check('first bump', bump, ['+', 'BUMPED 1'])
        check('already latest', bump, ['+', 'STILL 1'])
        check('empty slots', flush, ok)
        for command in (bump, flush):
            check('extra argument', command + ['extra'],
                  ['-', f"ERR wrong number of arguments for 'cluster|{command[1].lower()}' command"])
        assign()
        sample = ['{b}:one', '{b}:two', '{a}:one']
        for key in sample:
            check('populate slots', ['SET', key, 1], ok)
        stats('dense range', ['SLOTSRANGE', 3299, 3301], [(3299, 0), (3300, 2), (3301, 0)])
        stats('top counts', ['ORDERBY', 'KEY-COUNT', 'LIMIT', 3], [(3300, 2), (15495, 1), (0, 0)])
        stats('ascending ties', ['ORDERBY', 'KEY-COUNT', 'ASC', 'LIMIT', 2], [(0, 0), (1, 0)])
        check('bad range', ['CLUSTER', 'SLOT-STATS', 'SLOTSRANGE', 3, 2],
              ['-', 'ERR Start slot number 3 is greater than end slot number 2'])
        check('duplicate direction', ['CLUSTER', 'SLOT-STATS', 'ORDERBY', 'KEY-COUNT', 'ASC', 'DESC'],
              ['-', 'ERR Multiple filters of the same type are disallowed.'])
        for key in sample:
            check('clear sample', ['DEL', key], [':', '1'])
        check('flush assigned slots', flush, ok)
        state('cleared outside transaction', 1, 0)
        assign()
        check('seed', ['SET', 'k', 'kept'], ok)
        check('occupied', flush, occupied)
        state('rejected flush retains slots', 1, 16384)
        check('rejected flush retains key', ['GET', 'k'], ['$', b'kept'.hex()])
        check('start discard', ['MULTI'], ok)
        check('queue delete for discard', ['DEL', 'k'], queued)
        check('queue flush for discard', flush, queued)
        check('discard', ['DISCARD'], ok)
        check('discard retains key', ['GET', 'k'], ['$', b'kept'.hex()])
        state('discard retains slots', 1, 16384)
        check('start commit', ['MULTI'], ok)
        for label, command in [('before delete', flush), ('remove', ['DEL', 'k']),
                               ('after delete', flush), ('same epoch', bump)]:
            check(label, command, queued)
        check('atomic removal', ['EXEC'], ['*', [occupied, [':', '1'], ok, ['+', 'STILL 1']]])
        state('cleared', 1, 0)
        check('cleared slot map', ['CLUSTER', 'SLOTS'], ['*', []])
        check('same primary', ['CLUSTER', 'MYID'], identity)

    if mode == 'nazo-sync':
        # Use the same WAL and nodes.conf after both changes were acknowledged.
        with boot() as port, closing(Connection(port, protocol)) as client:
            check('recovered primary', ['CLUSTER', 'MYID'], identity)
            state('recovered epoch and ownership', 1, 0)
            check('recovered slot map', ['CLUSTER', 'SLOTS'], ['*', []])
            check('recovered bump', bump, ['+', 'STILL 1'])
            assign()
            check('deleted key stays absent', ['EXISTS', 'k'], [':', '0'])


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--redis-server', type=Path)
    parser.add_argument('--modules', type=Path)
    parser.add_argument('--nazo-server', type=Path)
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    if not (args.redis_server or args.nazo_server) or (args.redis_server and not args.modules):
        parser.error('supply --redis-server with --modules and/or --nazo-server')
    for name in ('redis_server', 'modules', 'nazo_server'):
        value = getattr(args, name)
        if value:
            setattr(args, name, value.resolve())
    rows = []
    with args.output.open('w') as output:
        for mode, binary in [('redis', args.redis_server), ('nazo-sync', args.nazo_server)]:
            if binary:
                for protocol in (2, 3):
                    with TemporaryDirectory() as folder:
                        exercise(args, output, protocol, mode, Path(folder), rows)
    failures = sum(not row['equal'] for row in rows)
    print(json.dumps(dict(checks=len(rows), failures=failures)))
    raise SystemExit(bool(failures))


if __name__ == '__main__':
    main()
