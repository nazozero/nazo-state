"""Check native cluster controls and Redis SYNCSLOTS rejection.

Failed mutations must leave node, slot, keyspace and WAL state unchanged.
Successful resets run only after checking the committed prefix on restart.
"""
import argparse
from contextlib import closing
import hashlib
import json
from pathlib import Path
from tempfile import TemporaryDirectory

from persistence import plain
from streams import server
from topology import free_port
from wire import Connection


SYNCSLOTS = ['-', 'ERR atomic slot migration is not supported by Nazo-State']
POPULATED = ['-', "ERR CLUSTER RESET can't be called with master nodes containing keys"]
EMPTY = ['*', []]


def digest_files(root):
    paths = [root / 'nodes.conf', *(root / 'data').rglob('*'),
             *root.glob('nodes.pending-*'), *root.glob('*.stream')]
    return {str(path.relative_to(root)): hashlib.sha256(path.read_bytes()).hexdigest()
            for path in sorted(paths) if path.is_file()}


def run(args, output):
    checks = 0
    for mode in (None, 'write', 'sync'):
        for protocol in (2, 3):
            with TemporaryDirectory() as temporary:
                root = Path(temporary)
                extra = ['--cluster-enabled', 'yes', '--cluster-bus-port-protected-mode', 'no',
                         '--cluster-port', str(free_port()),
                         '--cluster-config-file', str(root / 'nodes.conf')]

                def check(case, actual, expected, **details):
                    nonlocal checks
                    row = dict(mode=mode or 'memory', protocol=protocol,
                               scope='cluster_boundaries', kind='boundary assertion',
                               case=case, actual=actual, expected=expected,
                               equal=actual == expected, **details)
                    output.write(json.dumps(row) + '\n')
                    output.flush()
                    checks += 1
                    if not row['equal']:
                        raise AssertionError(row)

                def request(command, expected):
                    check(' '.join(map(str, command)), client.request(*command), expected,
                          request=command)

                def migration_error(*args):
                    command = ('CLUSTER', 'MIGRATION', *args)
                    reply = client.request(*command)
                    check(' '.join(map(str, command)), reply[0] == '-' and reply[1].startswith('ERR ')
                          and reply != SYNCSLOTS, True, request=command, reply=reply)

                def reset():
                    node = client.request('CLUSTER', 'MYID')
                    request(('DEL', 'counter'), [':', '1'])
                    request(('CLUSTER', 'RESET'), ['+', 'OK'])
                    request(('CLUSTER', 'MYID'), node)
                    check('soft reset releases slots',
                          'cluster_slots_assigned:0\r\n' in plain(client.request('CLUSTER', 'INFO')), True)
                    request(('CLUSTER', 'RESET', 'HARD'), ['+', 'OK'])
                    new = client.request('CLUSTER', 'MYID')
                    check('hard reset rotates id', new[0] == '$' and len(plain(new)) == 40 and new != node, True)

                def verify(value):
                    request(('GET', 'counter'), ['$', str(value).encode().hex()])
                    request(('DBSIZE',), [':', '1'])
                    request(('CLUSTER', 'COUNTKEYSINSLOT', slot), [':', '1'])
                    request(('CLUSTER', 'GETKEYSINSLOT', slot, 2),
                            ['*', [['$', b'counter'.hex()]]])
                    check('all slots remain assigned to this node',
                          'cluster_slots_assigned:16384' in plain(client.request('CLUSTER', 'INFO')),
                          True)

                with server(args.nazo_server, root, mode, extra_args=extra) as port, \
                        closing(Connection(port, protocol)) as client:
                    request(('CLUSTER', 'ADDSLOTSRANGE', 0, 16383), ['+', 'OK'])
                    request(('SET', 'counter', 1), ['+', 'OK'])
                    slot = int(plain(client.request('CLUSTER', 'KEYSLOT', 'counter')))
                    verify(1)
                    if mode:
                        request(('NZSYNC',), ['+', 'OK'])
                    before = digest_files(root)
                    nodes = client.request('CLUSTER', 'NODES')
                    task = 'a' * 40
                    unknown = ['-', f'ERR Unknown node {task}']
                    for tail in [('RESET',), ('RESET', 'HARD'), ('RESET', 'SOFT')]:
                        request(('CLUSTER', *tail), POPULATED)
                    request(('CLUSTER', 'FORGET', task), unknown)
                    request(('CLUSTER', 'REPLICAS', task), unknown)
                    request(('CLUSTER', 'REPLICAS', plain(client.request('CLUSTER', 'MYID'))), EMPTY)
                    request(('CLUSTER', 'LINKS'), EMPTY)
                    request(('CLUSTER', 'MIGRATION', 'STATUS', 'ALL'), EMPTY)
                    request(('CLUSTER', 'MIGRATION', 'STATUS', 'ID', task), EMPTY)
                    migration_error('IMPORT', slot, slot)
                    migration_error('IMPORT', 0, 16383)
                    request(('CLUSTER', 'MIGRATION', 'CANCEL', 'ID', task), [':', '0'])
                    request(('CLUSTER', 'MIGRATION', 'CANCEL', 'ALL'), [':', '0'])
                    for command in [
                            ('CLUSTER', 'SYNCSLOTS', 'CONF', 'NODE-ID', task),
                            ('CLUSTER', 'SYNCSLOTS', 'SYNC', task, slot, slot),
                            ('CLUSTER', 'SYNCSLOTS', 'RDBCHANNEL', task),
                            ('CLUSTER', 'SYNCSLOTS', 'ACK', 'wait-stream-eof', 0),
                            ('cluster', 'syncslots', 'STREAM-EOF')]:
                        request(command, SYNCSLOTS)
                    verify(1)
                    request(('CLUSTER', 'NODES'), nodes)
                    check('no routing, native persistence, pending or spool changes',
                          digest_files(root), before)
                    # An ordinary queued write on either side must still commit;
                    # failed children retain their own ordered error frames.
                    request(('MULTI',), ['+', 'OK'])
                    for command in [('INCR', 'counter'),
                                    ('CLUSTER', 'MIGRATION', 'STATUS', 'ALL'),
                                    ('CLUSTER', 'SYNCSLOTS', 'SYNC', task, slot, slot),
                                    ('CLUSTER', 'RESET', 'HARD'),
                                    ('CLUSTER', 'FORGET', task),
                                    ('CLUSTER', 'LINKS'),
                                    ('INCR', 'counter')]:
                        request(command, ['+', 'QUEUED'])
                    request(('EXEC',), ['*', [[':', '2'], EMPTY, SYNCSLOTS, POPULATED, unknown, EMPTY, [':', '3']]])
                    verify(3)
                    request(('CLUSTER', 'NODES'), nodes)
                    # Existing classic slot controls still take their real path.
                    request(('CLUSTER', 'SETSLOT', slot, 'STABLE'), ['+', 'OK'])
                    if mode:
                        request(('NZSYNC',), ['+', 'OK'])
                    else:
                        reset()
                if mode:
                    with server(args.nazo_server, root, mode, extra_args=extra) as port, \
                            closing(Connection(port, protocol)) as client:
                        verify(3)
                        request(('CLUSTER', 'MIGRATION', 'STATUS', 'ALL'), EMPTY)
                        request(('INCR', 'counter'), [':', '4'])
                        request(('NZSYNC',), ['+', 'OK'])
                        reset()
    return dict(kind='boundary assertions', checks=checks, failures=0,
                redis_compatibility_matches=0)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--nazo-server', required=True, type=lambda path: Path(path).resolve())
    parser.add_argument('--output', required=True, type=Path)
    args = parser.parse_args()
    with args.output.open('w') as output:
        print(json.dumps(run(args, output), sort_keys=True))
