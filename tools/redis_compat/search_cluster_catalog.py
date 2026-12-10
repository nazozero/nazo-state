#!/usr/bin/env python3
"""Three actual primaries: Search directory propagation and native WAL recovery.

Search queries name exactly one document on their receiving shard, so this
fixture does not assume global query merging has already been implemented.
Reference observations are cached separately and retain exact RESP2/3 types.
"""
import argparse
import binascii
from contextlib import ExitStack, closing
import json
from pathlib import Path
import subprocess
from tempfile import TemporaryDirectory

from persistence import plain, redis_server
from replication_offsets import info
from streams import server
from topology import free_port, wait_for
from wire import Connection


def trace_request(rows, clients, label, node, protocol, *command, client=None, view=None):
    response = (client or clients[node]).request(*command)
    value = response if view is None else view(response)
    rows.append(dict(case=label, node=node, protocol=protocol, phase='live',
                     command=command, response=response, value=value))
    return response


def exercise(args, implementation, mode, protocol):
    rows, retained = [], []
    with TemporaryDirectory(prefix='nazo-search-cluster-') as temporary:
        root = Path(temporary)
        directories = [root / str(node) for node in range(3)]
        with ExitStack() as stack:
            ports, clients = [], []
            for directory in directories:
                directory.mkdir()
                extra = ['--cluster-enabled', 'yes', '--cluster-bus-port-protected-mode', 'no',
                         '--cluster-port', str(free_port()), '--cluster-node-timeout', '1000',
                         '--cluster-config-file', str(directory / 'nodes.conf')]
                process = (redis_server(args, directory, extra_args=extra)
                           if implementation == 'redis'
                           else server(args.nazo_server, directory, mode, extra_args=extra))
                ports.append(stack.enter_context(process))
                clients.append(stack.enter_context(closing(Connection(ports[-1], protocol))))
            created = subprocess.run([str(args.redis_server.parent / 'redis-cli'), '--cluster', 'create',
                                      *[f'127.0.0.1:{port}' for port in ports], '--cluster-replicas', '0', '--cluster-yes'],
                                     stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=35)
            assert created.returncode == 0, created.stdout.decode()
            wait_for(lambda: all('cluster_state:ok' in plain(c.request('CLUSTER', 'INFO')) for c in clients))

            def q(label, node, *command, client=None, view=None):
                return trace_request(rows, clients, label, node, protocol, *command, client=client, view=view)

            tags = [next(f'catalog-{i}' for i in range(10000)
                         if lo <= binascii.crc_hqx(f'catalog-{i}'.encode(), 0) & 16383 < hi)
                    for lo, hi in ((0, 5461), (5461, 10923), (10923, 16384))]
            keys = [f'doc:{{{tag}}}' for tag in tags]
            others = [f'other:{{{tag}}}' for tag in tags]
            q('create', 0, 'FT.CREATE', 'idx', 'PREFIX', 1, 'doc:', 'SCHEMA', 'body', 'TEXT')
            for node, key in enumerate(keys):
                q('seed original', node, 'HSET', key, 'body', 'apple', 'extra', 'added')
            q('alter from second shard', 1, 'FT.ALTER', 'idx', 'SCHEMA', 'ADD', 'extra', 'TEXT')
            q('alias from third shard', 2, 'FT.ALIASADD', 'alias', 'idx')
            q('synonyms from second shard', 1, 'FT.SYNUPDATE', 'idx', 'fruit', 'apple', 'fruit')
            for node, key in enumerate(keys):
                command = ['FT.SEARCH', 'alias', 'fruit @extra:added', 'NOCONTENT', 'INKEYS', 1, key]
                if implementation == 'redis':
                    wait_for(lambda node=node, command=command: total(clients[node].request(*command)) == 1)
                q('local document proves altered alias and synonym', node, *command)
                q('synonym directory on each shard', node, 'FT.SYNDUMP', 'idx')

            q('second index', 2, 'FT.CREATE', 'second', 'PREFIX', 1, 'other:', 'SCHEMA', 'body', 'TEXT')
            for node, key in enumerate(others):
                q('seed second index', node, 'HSET', key, 'body', 'pear')
            q('alias update', 1, 'FT.ALIASUPDATE', 'alias', 'second')
            for node, key in enumerate(others):
                command = ['FT.SEARCH', 'alias', 'pear', 'NOCONTENT', 'INKEYS', 1, key]
                if implementation == 'redis':
                    wait_for(lambda node=node, command=command: total(clients[node].request(*command)) == 1)
                q('updated alias on each shard', node, *command)
            q('alias delete', 0, 'FT.ALIASDEL', 'alias')
            for node, key in enumerate(others):
                q('deleted alias on each shard', node, 'FT.SEARCH', 'alias', '*', 'NOCONTENT', 'INKEYS', 1, key)

            q('coordinator-only ACL user', 0, 'ACL', 'SETUSER', 'reader', 'on', 'nopass', '%R~doc:*',
              '+ft.create', '+ft.alter', '+ft.aliasadd', '+ft.dropindex', '+ft.search')
            caller = stack.enter_context(closing(Connection(ports[0], protocol)))
            q('caller authentication', 0, 'AUTH', 'reader', '', client=caller)
            q('alter with absent remote user', 0, 'FT.ALTER', 'idx', 'SCHEMA', 'ADD', 'allowed', 'TEXT', client=caller)
            q('remote disabled same-name user', 1, 'ACL', 'SETUSER', 'reader', 'off', 'resetkeys', '-@all')
            q('remote denied same-name user', 2, 'ACL', 'SETUSER', 'reader', 'on', 'nopass', 'resetkeys', '-@all')
            q('alias ignores remote user ACL', 0, 'FT.ALIASADD', 'permitted', 'idx', client=caller)
            for node, key in enumerate(keys):
                q('authorized propagation reached shard', node, 'FT.SEARCH', 'permitted', 'apple', 'NOCONTENT', 'INKEYS', 1, key)
            q('revoke coordinator read prefix', 0, 'ACL', 'SETUSER', 'reader', 'resetkeys', '%W~doc:*')
            q('deny alter without read prefix', 0, 'FT.ALTER', 'idx', 'SCHEMA', 'ADD', 'denied', 'TEXT', client=caller)
            q('deny drop without read prefix', 0, 'FT.DROPINDEX', 'idx', 'DD', client=caller)
            q('create needs command permission', 0, 'FT.CREATE', 'created-without-prefix', 'PREFIX', 1, 'unrelated:',
              'SCHEMA', 'body', 'TEXT', client=caller)
            for node in range(3):
                q('new schema on each shard', node, 'FT.EXPLAIN', 'created-without-prefix', '@body:hello')

            q('multi', 0, 'MULTI')
            q('queued catalog write', 0, 'FT.CREATE', 'blocked', 'SCHEMA', 'body', 'TEXT')
            q('queued catalog alter', 0, 'FT.ALTER', 'idx', 'SCHEMA', 'ADD', 'blocked', 'TEXT')
            q('exec refuses distributed directory work', 0, 'EXEC')
            q('lua refuses distributed directory work', 0, 'EVAL',
              "return redis.call('FT.CREATE','blocked','SCHEMA','body','TEXT')", 0)
            q('lua refuses distributed search', 0, 'EVAL', "return redis.call('FT.SEARCH','idx','*')", 0)
            q('ordinary client cannot enter shard handler', 0, '_FT._LOCAL', 'default', 'FT.DROPINDEX', 'idx',
              view=lambda reply: reply[0] == '-' and reply[1].startswith('ERR unknown command'))

            q('drop documents on all shards', 1, 'FT.DROPINDEX', 'idx', 'DD')
            for node, key in enumerate(keys):
                q('document removed on each shard', node, 'EXISTS', key)
                q('index removed on each shard', node, 'FT.SEARCH', 'idx', '*', 'NOCONTENT', 'INKEYS', 1, key)
            q('partial index seed', 2, 'FT.CREATE', 'split', 'PREFIX', 1, 'none:', 'SCHEMA', 'original', 'TEXT')
            q('flush only first shard', 0, 'FLUSHDB')
            q('partial conflict retains successful shard', 0, 'FT.CREATE', 'split', 'PREFIX', 1, 'none:', 'SCHEMA', 'fork', 'TEXT')
            for node in range(3):
                q('schema after partial success', node, 'FT.EXPLAIN', 'split', '@fork:hello')

            q('retained native schema', 0, 'FT.CREATE', 'retained', 'PREFIX', 1, 'kept:', 'SCHEMA', 'body', 'TEXT')
            q('retained native synonym', 1, 'FT.SYNUPDATE', 'retained', 'fruit', 'apple', 'fruit')
            q('retained native alias', 2, 'FT.ALIASADD', 'kept-alias', 'retained')
            for node, tag in enumerate(tags):
                key = f'kept:{{{tag}}}'
                q('retained native document', node, 'HSET', key, 'body', 'apple')
                command = ['FT.SEARCH', 'kept-alias', 'fruit', 'NOCONTENT', 'INKEYS', 1, key]
                if implementation == 'redis':
                    wait_for(lambda node=node, command=command: total(clients[node].request(*command)) == 1)
                q('retained native query', node, *command)
                retained.append((node, command))
        if implementation == 'nazo' and mode is not None:
            # Reopen every native WAL independently, without Redis snapshots or
            # AOF replay. The public query equals its live reference observation.
            for node, command in retained:
                with server(args.nazo_server, directories[node], mode) as port, closing(Connection(port, protocol)) as client:
                    response = client.request(*command)
                    rows.append(dict(case='retained native query', node=node, protocol=protocol,
                                     phase='reopen', command=command, response=response, value=response))
    return rows


def total(response):
    value = plain(response)
    return value.get('total_results') if isinstance(value, dict) else value[0] if isinstance(value, list) else None


def replication_exercise(args, implementation, mode, protocol):
    """An actual PSYNC replica proves the own-shard reply offset and effects.

    A standalone Redis replica keeps queries local. Every directory command is
    followed by WAIT on its original connection, with no intervening SET that
    could hide a missing directory write offset. This uses a separate cache so
    previously verified three-primary observations need not be repeated.
    """
    rows = []
    with TemporaryDirectory(prefix='nazo-search-catalog-repl-') as temporary, ExitStack() as stack:
        root = Path(temporary)
        ports, clients = [], []
        for node in range(3):
            directory = root / str(node)
            directory.mkdir()
            extra = ['--cluster-enabled', 'yes', '--cluster-bus-port-protected-mode', 'no',
                     '--cluster-port', str(free_port()), '--cluster-node-timeout', '1000',
                     '--cluster-config-file', str(directory / 'nodes.conf')]
            process = (redis_server(args, directory, extra_args=extra)
                       if implementation == 'redis'
                       else server(args.nazo_server, directory, mode, extra_args=extra))
            ports.append(stack.enter_context(process))
            clients.append(stack.enter_context(closing(Connection(ports[-1], protocol))))
        created = subprocess.run([str(args.redis_server.parent / 'redis-cli'), '--cluster', 'create',
                                  *[f'127.0.0.1:{port}' for port in ports], '--cluster-replicas', '0', '--cluster-yes'],
                                 stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=35)
        assert created.returncode == 0, created.stdout.decode()
        wait_for(lambda: all('cluster_state:ok' in plain(c.request('CLUSTER', 'INFO')) for c in clients))
        directory = root / 'replica'
        directory.mkdir()
        replica_port = stack.enter_context(redis_server(args, directory))
        replica = stack.enter_context(closing(Connection(replica_port, protocol)))
        assert replica.request('REPLICAOF', '127.0.0.1', ports[0]) == ['+', 'OK']
        wait_for(lambda: info(replica).get('master_link_status') == 'up', timeout=10)
        initial = info(clients[0])['master_replid']

        def q(label, node, *command, client=None, view=None):
            return trace_request(rows, clients, label, node, protocol, *command, client=client, view=view)

        def synced(label, client=None):
            reply = q(label + ' WAIT on original connection', 0, 'WAIT', 1, 5000, client=client)
            assert reply == [':', '1'], (label, reply, info(replica))

        tag = next(f'catalog-repl-{i}' for i in range(10000)
                   if binascii.crc_hqx(f'catalog-repl-{i}'.encode(), 0) & 16383 < 5461)
        key = f'copy:{{{tag}}}'
        q('replicated create', 0, 'FT.CREATE', 'copied', 'PREFIX', 1, 'copy:', 'SCHEMA', 'body', 'TEXT')
        synced('create')
        q('replica create catalog', 3, 'FT.EXPLAIN', 'copied', '@body:apple', client=replica)
        q('replicated original document', 0, 'HSET', key, 'body', 'apple', 'extra', 'added')
        synced('document')
        q('replicated alter', 0, 'FT.ALTER', 'copied', 'SCHEMA', 'ADD', 'extra', 'TEXT')
        synced('alter')
        q('replica altered catalog', 3, 'FT.EXPLAIN', 'copied', '@extra:added', client=replica)
        q('replicated synonym', 0, 'FT.SYNUPDATE', 'copied', 'fruit', 'apple', 'fruit')
        synced('synonym')
        q('replica synonym catalog', 3, 'FT.SYNDUMP', 'copied', client=replica)
        query = ['FT.SEARCH', 'copied', 'fruit @extra:added', 'NOCONTENT', 'INKEYS', 1, key]
        wait_for(lambda: total(replica.request(*query)) == 1)
        q('replica query proves create alter and synonym', 3, *query, client=replica)
        q('replicated alias', 0, 'FT.ALIASADD', 'copied-alias', 'copied')
        synced('alias')
        query[1] = 'copied-alias'
        q('replica alias query', 3, *query, client=replica)

        # Redis Search checks command permission and the complete index prefix
        # domain separately. The two grants may belong to different selectors.
        selectors = [
            ('root command selector prefix', ['+ft.alter', '(%R~copy:*)'], True),
            ('root prefix selector command', ['%R~copy:*', '(+ft.alter)'], True),
            ('separate selectors', ['(+ft.alter)', '(%R~copy:*)'], True),
            ('write-only prefix selector', ['(+ft.alter)', '(%W~copy:*)'], False),
            ('prefix without command', ['(%R~copy:*)'], False),
        ]
        for number, (label, rules, permitted) in enumerate(selectors):
            q(label + ' setup', 0, 'ACL', 'SETUSER', 'selector-reader', 'reset', 'on', 'nopass', '+wait', *rules)
            with closing(Connection(ports[0], protocol)) as caller:
                assert caller.request('AUTH', 'selector-reader', '') == ['+', 'OK']
                field = f'selector-{number}'
                response = q(label + ' alter', 0, 'FT.ALTER', 'copied', 'SCHEMA', 'ADD', field, 'TEXT', client=caller)
                assert (response == ['+', 'OK']) == permitted, (label, response)
                if permitted:
                    synced(label, caller)
                q(label + ' replica catalog', 3, 'FT.EXPLAIN', 'copied', f'@{field}:value', client=replica)
        q('continuous PSYNC history', 0, 'INFO', 'REPLICATION',
          view=lambda response: dict(line.split(':', 1) for line in plain(response).splitlines()
                                     if ':' in line and not line.startswith('#')).get('master_replid') == initial)
    return rows


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--redis-server', type=Path, required=True)
    parser.add_argument('--modules', type=Path, required=True)
    parser.add_argument('--nazo-server', type=Path)
    parser.add_argument('--reference-cache', type=Path, required=True)
    parser.add_argument('--output', type=Path, required=True)
    parser.add_argument('--reference-only', action='store_true')
    parser.add_argument('--replication-only', action='store_true',
                        help='separate PSYNC/WAIT and ACL selector proof; use its own reference cache')
    parser.add_argument('--modes', nargs='+', default=['memory', 'write-group', 'sync-group'])
    args = parser.parse_args()
    args.redis_server = args.redis_server.resolve()
    args.modules = args.modules.resolve()
    if args.nazo_server:
        args.nazo_server = args.nazo_server.resolve()
    scenario = replication_exercise if args.replication_only else exercise
    if args.reference_cache.exists():
        reference = json.loads(args.reference_cache.read_text())
    else:
        reference = [row for protocol in (2, 3) for row in scenario(args, 'redis', None, protocol)]
        args.reference_cache.write_text(json.dumps(reference, indent=2) + '\n')
    if args.reference_only:
        print(json.dumps(dict(reference_observations=len(reference), cache=str(args.reference_cache))))
        return
    assert args.nazo_server is not None, '--nazo-server is required for comparison'
    indexed = {(row['case'], row['node'], row['protocol']): row for row in reference}
    assert len(indexed) == len(reference), 'duplicate cached reference identity'
    checks = differences = 0
    with args.output.open('w') as output:
        for mode in args.modes:
            for protocol in (2, 3):
                for actual in scenario(args, 'nazo', None if mode == 'memory' else mode, protocol):
                    expected = indexed[(actual['case'], actual['node'], actual['protocol'])]
                    assert list(expected['command']) == list(actual['command']), (expected, actual)
                    equal = expected['value'] == actual['value']
                    checks += 1; differences += not equal
                    output.write(json.dumps(dict(mode=mode, equal=equal, expected=expected, actual=actual)) + '\n')
                    output.flush()
    print(json.dumps(dict(checks=checks, differences=differences, output=str(args.output))))
    raise SystemExit(bool(differences))


if __name__ == '__main__':
    main()
