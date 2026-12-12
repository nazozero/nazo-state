#!/usr/bin/env python3
"""Distributed Search against actual three-primary Redis 8.12.

Retain exact RESP types, rows, scores, and counts. Two independent reference
clusters must agree; unstable references are reported separately, never silently
normalized. Storage remains each shard's native store; no AOF/RDB fixture is used.
"""
import argparse
import binascii
from contextlib import ExitStack, closing
import json
from pathlib import Path
import struct
import subprocess
from tempfile import TemporaryDirectory

from persistence import plain, redis_server
from streams import server
from topology import free_port, wait_for
from wire import Connection


def total(response):
    value = plain(response)
    return value.get('total_results') if isinstance(value, dict) else value[0] if isinstance(value, list) else None


def topology_queries(clients, protocol, q):
    # Validate all dynamic fields against the actual servers, then compare
    # typed responses across runs using node numbers in place of IDs and ports.
    nodes = [(plain(c.request('CLUSTER', 'MYID')), c.port) for c in clients]
    assert len({node for node, _ in nodes}) == len(nodes) == 3

    def topology(reply):
        if reply[0] == '-':
            return reply
        def fields(frame, names):
            if protocol == 2:
                assert frame[0] == '*' and frame[1][::2] == [['+', name] for name in names], frame
                return frame[1][1::2]
            assert frame[0] == '%' and len(frame[1]) == len(names), frame
            pairs = {tuple(key): value for key, value in frame[1]}
            return [pairs['+', name] for name in names]

        count, kind, shards = fields(reply, ['num_partitions', 'cluster_type', 'shards'])
        assert count == [':', '3'] and kind == ['+', 'redis_oss']
        assert shards[0] == '*' and len(shards[1]) == 3
        ranges = {}
        for shard in shards[1]:
            slots, node, host, port = fields(shard, ['slots', 'id', 'host', 'port'])
            assert host == ['+', '127.0.0.1'] and node[0] == '+' and port[0] == ':'
            index = nodes.index((node[1], int(port[1])))
            assert index not in ranges
            ranges[index] = slots
        return [ranges[i] for i in range(3)]

    def snapshot(label, bounds):
        expected = [['*', [[':', str(n)] for n in group]] for group in bounds]
        assert q(label + ' refresh', 0, 'SEARCH.CLUSTERREFRESH') == ['+', 'OK']
        wait_for(lambda: topology(clients[0].request('SEARCH.CLUSTERINFO')) == expected)
        q(label + ' info', 0, 'SEARCH.CLUSTERINFO', view=topology)

    snapshot('initial', [[0, 5460], [5461, 10922], [10923, 16383]])
    q('refresh extra argument', 1, 'SEARCH.CLUSTERREFRESH', 'ignored')
    q('info extra argument', 1, 'SEARCH.CLUSTERINFO', 'ignored', view=topology)
    q('start', 2, 'MULTI')
    q('queue refresh', 2, 'SEARCH.CLUSTERREFRESH')
    q('queue info', 2, 'SEARCH.CLUSTERINFO')
    q('execute', 2, 'EXEC')
    for name in ('SEARCH.CLUSTERINFO', 'SEARCH.CLUSTERREFRESH'):
        q('script ' + name, 0, 'EVAL', f"return redis.call('{name}')", 0)
    # Moving an empty slot forces two primaries to own disjoint ranges.
    for node in (1, 0, 2):
        assert clients[node].request('CLUSTER', 'SETSLOT', 101, 'NODE', nodes[1][0]) == ['+', 'OK']
    snapshot('split slots', [[0, 100, 102, 5460], [101, 101, 5461, 10922], [10923, 16383]])


def vector_queries(clients, tags, q):
    # The page is intentionally smaller than K in several cases. The highest
    # numeric rank on a shard need not belong to the global nearest K vectors.
    documents = [[(4, 0, 10, 'apple'), (3, 1, 90, 'apple apple'), (2, 2, 80, 'pear')],
                 [(1, 1, 70, 'apple')], [(2, 3, 99, 'pear'), (1, 1, 60, 'apple banana')]]
    for algorithm in ('FLAT', 'HNSW'):
        name = algorithm.lower()
        q(name + ' schema', 0, 'FT.CREATE', name, 'PREFIX', 1, name + ':', 'SKIPINITIALSCAN', 'SCHEMA',
          'body', 'TEXT', 'num', 'NUMERIC', 'SORTABLE', 'vec', 'VECTOR', algorithm, 6,
          'TYPE', 'FLOAT32', 'DIM', 2, 'DISTANCE_METRIC', 'L2')
        for node, local in enumerate(documents):
            for suffix, x, num, body in local:
                q(f'{name} seed {suffix}', node, 'HSET', f'{name}:{{{tags[node]}}}:{suffix}',
                  'vec', struct.pack('<2f', x, 0), 'num', num, 'body', body)
        wait_for(lambda: total(clients[0].request('FT.SEARCH', name, '*', 'NOCONTENT', 'LIMIT', 0, 0)) == 6)

        def search(case, expression, *options, node=1, page=(0, 100), vector=bytes(8), params=()):
            q(f'{name} {case}', node, 'FT.SEARCH', name, expression, *options, 'PARAMS', 2 + len(params),
              'q', vector, *params, 'LIMIT', *page, 'DIALECT', 2)

        projection = ['RETURN', 2, 'num', 'distance']
        for k in (1, 3, 5, 10):
            expression = f'(*)=>[KNN {k} @vec $q AS distance]'
            search(f'k={k} implicit order', expression, 'NOCONTENT', node=0)
            search(f'k={k} scores', expression, 'NOCONTENT', 'WITHSCORES', node=2)
            for direction in ('ASC', 'DESC'):
                search(f'k={k} distance {direction}', expression, 'SORTBY', 'distance', direction,
                       'WITHSORTKEYS', *projection)
                search(f'k={k} rank {direction}', expression, 'SORTBY', 'num', direction, *projection, page=(0, 1))
            search(f'k={k} count', expression, 'NOCONTENT', 'WITHCOUNT', page=(0, 0))
        expression = '*=>[KNN 3 @vec $q AS distance]'
        for page in ((0, 0), (0, 1), (1, 2), (3, 1), (4, 2)):
            for counting in ('WITHCOUNT', 'WITHOUTCOUNT'):
                search(f'page {page} {counting}', expression, 'NOCONTENT', counting, page=page)
        for scorer in ('DOCSCORE', 'BM25STD', 'BM25STD.NORM', 'TFIDF'):
            search(f'text filter {scorer}', '@body:apple=>[KNN 3 @vec $q AS distance]',
                   'NOCONTENT', 'WITHSCORES', 'SCORER', scorer)
        search('default alias', '*=>[KNN 3 @vec $q]', 'SORTBY', '__vec_score', 'ASC', 'RETURN', 2, 'num', '__vec_score')
        search('parameterized K', '*=>[KNN $n @vec $q AS distance]', 'SORTBY', 'distance', 'ASC', *projection, params=('n', 3))
        search('numeric filter', '(@num:[50 +inf])=>[KNN 3 @vec $q AS distance]', 'SORTBY', 'distance', 'ASC', *projection)
        search('no matches', '@body:nothing=>[KNN 3 @vec $q AS distance]', 'NOCONTENT')
        search('malformed vector', expression, 'NOCONTENT', page=(0, 0), vector=b'bad')
        distance_range = '@vec:[VECTOR_RANGE $radius $q]=>{$YIELD_DISTANCE_AS:distance}'
        for direction in ('ASC', 'DESC'):
            search(f'range {direction}', distance_range, 'SORTBY', 'distance', direction, *projection,
                   page=(1, 3), params=('radius', 4))
        search('range total', distance_range, 'NOCONTENT', 'WITHCOUNT', page=(0, 0), params=('radius', 4))


def exercise(args, implementation, mode, protocol):
    rows = []
    with TemporaryDirectory(prefix='nazo-search-query-') as temporary, ExitStack() as stack:
        root = Path(temporary)
        ports, clients = [], []
        for node in range(3):
            directory = root / str(node)
            directory.mkdir()
            extra = ['--cluster-enabled', 'yes', '--cluster-bus-port-protected-mode', 'no',
                     '--cluster-port', str(free_port()), '--cluster-node-timeout', '1000',
                     '--cluster-config-file', str(directory / 'nodes.conf')]
            process = (redis_server(args, directory, extra_args=extra) if implementation == 'redis'
                       else server(args.nazo_server, directory, mode, extra_args=extra))
            ports.append(stack.enter_context(process))
            clients.append(stack.enter_context(closing(Connection(ports[-1], protocol))))
        formed = subprocess.run([str(args.redis_server.parent / 'redis-cli'), '--cluster', 'create',
                                 *[f'127.0.0.1:{port}' for port in ports], '--cluster-replicas', '0', '--cluster-yes'],
                                stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=35)
        assert formed.returncode == 0, formed.stdout.decode()
        wait_for(lambda: all('cluster_state:ok' in plain(c.request('CLUSTER', 'INFO')) for c in clients))

        def q(case, node, *command, client=None, view=None, cursor=None):
            sent = [cursor if part == '<cursor>' else part for part in command] if cursor is not None else command
            response = (client or clients[node]).request(*sent)
            encoded = [{'hex': part.hex()} if isinstance(part, bytes) else part for part in command]
            rows.append(dict(case=case, node=node, protocol=protocol, command=encoded,
                             response=response, value=response if view is None else view(response)))
            if cursor is not None:
                rows[-1]['sent'] = sent
            return response

        if args.topology_only:
            topology_queries(clients, protocol, q)
            return rows
        tags = [next(f'coord-{i}' for i in range(10000)
                     if lo <= binascii.crc_hqx(f'coord-{i}'.encode(), 0) & 16383 < hi)
                for lo, hi in ((0, 5461), (5461, 10923), (10923, 16384))]
        if args.aggregates_only:
            from search_cluster_aggregate import aggregate_queries
            aggregate_queries(clients, tags, protocol, q, total)
            return rows
        if args.vectors_only:
            vector_queries(clients, tags, q)
            return rows
        q('hash schema', 0, 'FT.CREATE', 'idx', 'PREFIX', 1, 'doc:', 'SCHEMA',
          'body', 'TEXT', 'rank', 'NUMERIC', 'SORTABLE', 'tie', 'TEXT', 'SORTABLE', 'live', 'NUMERIC')
        texts = [('apple', 'apple apple', 'pear pear pear', 'pear'), ('apple',), ('apple banana banana', 'pear')]
        keys, rank = [], 0
        for node, documents in enumerate(texts):
            for position, body in enumerate(documents):
                key = f'doc:{{{tags[node]}}}:{len(documents)-position}'
                keys.append((node, key))
                q(f'hash document {position}', node, 'HSET', key, 'body', body, 'rank', rank, 'tie', 'same', 'live', 6-rank)
                rank += 1
        wait_for(lambda: total(clients[0].request('FT.SEARCH', 'idx', '*', 'NOCONTENT', 'LIMIT', 0, 0)) == 7)

        for scorer in ('BM25STD', 'TFIDF', 'DOCSCORE', 'BM25STD.NORM'):
            for offset, limit in ((0, 100), (1, 2), (20, 2)):
                for node in (0, 2):
                    q(f'score {scorer} page {offset} {limit}', node, 'FT.SEARCH', 'idx', 'apple', 'NOCONTENT',
                      'WITHSCORES', 'SCORER', scorer, 'LIMIT', offset, limit, 'DIALECT', 2)
        for field in ('rank', 'tie', 'live'):
            for direction in ('ASC', 'DESC'):
                q(f'global sort {field} {direction}', 1, 'FT.SEARCH', 'idx', '*', 'NOCONTENT', 'SORTBY', field,
                  direction, 'WITHSORTKEYS', 'LIMIT', 2, 3, 'DIALECT', 2)
        local_keys = [key for node, key in keys if node == 0]
        for direction in ('ASC', 'DESC'):
            for offset, limit in ((0, 1), (0, 2), (1, 2), (3, 1)):
                q(f'local tie cutoff {direction} page {offset} {limit}', 2, 'FT.SEARCH', 'idx', '*',
                  'NOCONTENT', 'INKEYS', len(local_keys), *local_keys, 'SORTBY', 'tie', direction,
                  'LIMIT', offset, limit, 'DIALECT', 2)
        for query in ('*', 'apple'):
            for dialect in (2, 4):
                for counting in ((), ('WITHCOUNT',), ('WITHOUTCOUNT',)):
                    q(f'count {query} dialect {dialect} {counting}', 0, 'FT.SEARCH', 'idx', query, 'NOCONTENT',
                      *counting, 'LIMIT', 1, 2, 'DIALECT', dialect)
                q(f'zero page {query} dialect {dialect}', 2, 'FT.SEARCH', 'idx', query, 'NOCONTENT',
                  'LIMIT', 0, 0, 'DIALECT', dialect)
        q('loaded fields and payloads', 0, 'FT.SEARCH', 'idx', '*', 'WITHSCORES', 'WITHPAYLOADS',
          'WITHSORTKEYS', 'SORTBY', 'rank', 'DESC', 'RETURN', 5, 'body', 'AS', 'text', 'rank', 'tie',
          'LIMIT', 1, 4, 'DIALECT', 2)
        q('return zero', 2, 'FT.SEARCH', 'idx', 'apple', 'SORTBY', 'rank', 'ASC', 'RETURN', 0, 'DIALECT', 2)
        q('keys on two shards', 1, 'FT.SEARCH', 'idx', '*', 'NOCONTENT', 'INKEYS', 2,
          keys[0][1], keys[-1][1], 'SORTBY', 'rank', 'ASC', 'DIALECT', 2)
        q('typed parameters', 2, 'FT.SEARCH', 'idx', '@body:$word @rank:[$lo $hi]', 'NOCONTENT',
          'SORTBY', 'rank', 'ASC', 'PARAMS', 6, 'word', 'apple', 'lo', 0, 'hi', 6, 'DIALECT', 2)
        q('schema alias', 2, 'FT.ALIASADD', 'alias', 'idx')
        q('query alias', 1, 'FT.SEARCH', 'alias', 'apple', 'NOCONTENT', 'SORTBY', 'rank', 'ASC', 'DIALECT', 2)
        q('empty result', 0, 'FT.SEARCH', 'idx', 'absenttoken', 'WITHSCORES', 'DIALECT', 2)
        q('missing index', 0, 'FT.SEARCH', 'missing', '*', 'NOCONTENT')
        q('invalid numeric limit', 0, 'FT.SEARCH', 'idx', '*', 'LIMIT', -1, 2)
        q('invalid timeout argument', 0, 'FT.SEARCH', 'idx', '*', 'TIMEOUT', -1)
        q('invalid sortable field', 0, 'FT.SEARCH', 'idx', '*', 'SORTBY', 'missing', 'ASC')
        q('invalid syntax', 0, 'FT.SEARCH', 'idx', '(')
        if implementation == 'nazo':
            # Framing invariants are not additional Redis comparisons.
            for command in [('FT.SEARCH', 'bad\r\nindex', '*'),
                            ('FT.SEARCH', 'idx', '*', 'SORTBY', 'bad\r\nfield')]:
                error = clients[0].request(*command)
                assert error[0] == '-' and 'bad  ' in error[1], error
                assert clients[0].request('PING') == ['+', 'PONG']
        q('valid no timeout budget', 0, 'FT.SEARCH', 'idx', 'apple', 'NOCONTENT', 'TIMEOUT', 0, 'DIALECT', 2)

        q('json schema', 0, 'FT.CREATE', 'json-idx', 'ON', 'JSON', 'PREFIX', 1, 'json:', 'SCHEMA',
          '$.body', 'AS', 'body', 'TEXT', '$.rank', 'AS', 'rank', 'NUMERIC', 'SORTABLE',
          '$.label', 'AS', 'label', 'TEXT', 'SORTABLE')
        for node in range(3):
            value = dict(body='apple' if node < 2 else 'pear', label='same', payload=['a', None, node])
            if node < 2:
                value['rank'] = 2-node
            q('json document', node, 'JSON.SET', f'json:{{{tags[node]}}}', '$', json.dumps(value, separators=(',', ':')))
        wait_for(lambda: total(clients[0].request('FT.SEARCH', 'json-idx', '*', 'NOCONTENT', 'LIMIT', 0, 0)) == 3)
        for direction in ('ASC', 'DESC'):
            q(f'json nullable sort {direction}', 0, 'FT.SEARCH', 'json-idx', '*', 'NOCONTENT',
              'SORTBY', 'rank', direction, 'WITHSORTKEYS', 'DIALECT', 3)
            q(f'json loaded projection {direction}', 2, 'FT.SEARCH', 'json-idx', '*',
              'SORTBY', 'rank', direction, 'RETURN', 3, '$.payload[*]', 'AS', 'values', 'DIALECT', 3)
        if protocol == 3:
            q('json expanded projection', 1, 'FT.SEARCH', 'json-idx', '*', 'SORTBY', 'rank', 'ASC',
              'RETURN', 3, '$', 'AS', 'document', 'FORMAT', 'EXPAND', 'DIALECT', 3)

        q('origin read-only user', 0, 'ACL', 'SETUSER', 'reader', 'on', 'nopass', '%R~doc:*', '+ft.search')
        caller = stack.enter_context(closing(Connection(ports[0], protocol)))
        q('authenticate origin reader', 0, 'AUTH', 'reader', '', client=caller)
        q('search with absent remote user', 0, 'FT.SEARCH', 'idx', 'apple', 'NOCONTENT',
          'SORTBY', 'rank', 'ASC', 'DIALECT', 2, client=caller)
        for node in (1, 2):
            q('remote denies same-name user', node, 'ACL', 'SETUSER', 'reader', 'off', 'resetkeys', '-@all')
        q('origin grants govern remote queries', 0, 'FT.SEARCH', 'idx', '*', 'NOCONTENT',
          'SORTBY', 'rank', 'DESC', 'DIALECT', 2, client=caller)
        q('revoke read prefix', 0, 'ACL', 'SETUSER', 'reader', 'resetkeys', '%W~doc:*')
        q('deny missing index domain read', 0, 'FT.SEARCH', 'idx', '*', 'NOCONTENT', client=caller)
        q('restore prefix and deny command', 0, 'ACL', 'SETUSER', 'reader', 'resetkeys', '%R~doc:*', '-ft.search')
        q('deny originating command', 0, 'FT.SEARCH', 'idx', '*', 'NOCONTENT', client=caller)
        q('readonly connection mode', 0, 'READONLY')
        q('search in readonly mode', 0, 'FT.SEARCH', 'idx', 'apple', 'NOCONTENT', 'SORTBY', 'rank', 'ASC', 'DIALECT', 2)
        q('restore readwrite connection mode', 0, 'READWRITE')
        q('internal candidate handler is hidden', 0, '_FT._QUERY', 'default', 2, 1000, 'FT.SEARCH', 'idx', '*',
          view=lambda reply: reply[0] == '-' and reply[1].startswith('ERR unknown command'))
        q('multi', 0, 'MULTI')
        q('queued distributed query', 0, 'FT.SEARCH', 'idx', '*', 'NOCONTENT')
        q('exec rejects distributed query', 0, 'EXEC')
        q('lua rejects distributed query', 0, 'EVAL', "return redis.call('FT.SEARCH','idx','*')", 0)
    return rows


def key(row):
    return row['case'], row['node'], row['protocol']


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--redis-server', type=Path, required=True)
    parser.add_argument('--modules', type=Path, required=True)
    parser.add_argument('--nazo-server', type=Path)
    parser.add_argument('--reference-cache', type=Path, required=True)
    parser.add_argument('--output', type=Path, required=True)
    subset = parser.add_mutually_exclusive_group()
    subset.add_argument('--aggregates-only', action='store_true', help='aggregate and cursor queries in a separate cache')
    subset.add_argument('--topology-only', action='store_true', help='use a separate cache for Search topology')
    subset.add_argument('--vectors-only', action='store_true', help='use a separate reference cache for vector queries')
    parser.add_argument('--reference-only', action='store_true')
    parser.add_argument('--modes', nargs='+', default=['memory', 'write-group', 'sync-group'])
    args = parser.parse_args()
    for name in ('redis_server', 'modules', 'nazo_server', 'reference_cache', 'output'):
        value = getattr(args, name)
        if value is not None:
            setattr(args, name, value.resolve())
    if args.reference_cache.exists():
        reference = json.loads(args.reference_cache.read_text())
    else:
        reference = [[row for protocol in (2, 3) for row in exercise(args, 'redis', None, protocol)] for _ in range(2)]
        args.reference_cache.write_text(json.dumps(reference, indent=2) + '\n')
    indexed = [{key(row): row for row in run} for run in reference]
    assert all(len(index) == len(run) for index, run in zip(indexed, reference)), 'duplicate fixture case'
    assert indexed[0].keys() == indexed[1].keys(), 'reference cases changed between runs'
    assert all(indexed[0][case]['command'] == indexed[1][case]['command'] for case in indexed[0]), 'reference command identity mismatch'
    unstable = {case for case in indexed[0] if indexed[0][case]['value'] != indexed[1][case]['value']}
    if args.reference_only:
        print(json.dumps(dict(reference_observations=sum(map(len, reference)), cases=len(indexed[0]),
                              reference_unstable=len(unstable), cache=str(args.reference_cache))))
        raise SystemExit(bool(unstable))
    assert args.nazo_server is not None, '--nazo-server is required for comparison'
    checks = differences = unverified = 0
    with args.output.open('w') as output:
        for mode in args.modes:
            for protocol in (2, 3):
                for actual in exercise(args, 'nazo', None if mode == 'memory' else mode, protocol):
                    case = key(actual)
                    expected = indexed[0][case]
                    assert list(expected['command']) == list(actual['command']), f'cached command identity mismatch: {case}'
                    status = ('reference_unstable' if case in unstable else
                              'verified' if expected['value'] == actual['value'] else 'difference')
                    checks += 1; differences += status == 'difference'; unverified += status == 'reference_unstable'
                    output.write(json.dumps(dict(mode=mode, status=status, expected=expected,
                                                 reference_repeat=indexed[1][case] if case in unstable else None,
                                                 actual=actual)) + '\n')
                    output.flush()
    print(json.dumps(dict(checks=checks, differences=differences, reference_unstable=unverified, output=str(args.output))))
    raise SystemExit(bool(differences or unverified))


if __name__ == '__main__':
    main()
