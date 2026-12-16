"""Three-primary aggregate and cursor cases for search_cluster_query.py.

Keep the exact requests and typed replies. Only the opaque cursor identifier is
mapped, checking continuity through reads from fresh connections. There are
fixed numbers of reads even if a candidate prematurely exhausts a cursor.
"""
from contextlib import closing
import struct

from search_cursors import normalize
from topology import wait_for
from wire import Connection


def aggregate_queries(clients, tags, protocol, q, total):
    schema = ('FT.CREATE', 'idx', 'PREFIX', 1, 'doc:', 'SCHEMA', 'body', 'TEXT',
              'rank', 'NUMERIC', 'SORTABLE', 'category', 'TAG', 'SORTABLE')
    q('aggregate schema', 0, *schema)
    # Each shard has a different population and a different local mean. Both
    # categories span multiple shards. No rank ties can hide ordering errors.
    documents = [[(0, 'apple'), (1, 'apple apple'), (2, 'pear pear pear'), (3, 'pear')],
                 [(4, 'apple')], [(5, 'apple banana banana'), (6, 'pear')]]
    for node, group in enumerate(documents):
        for rank, body in group:
            q(f'aggregate seed {rank}', node, 'HSET', f'doc:{{{tags[node]}}}:{rank}',
              'body', body, 'rank', rank, 'category', 'even' if rank % 2 == 0 else 'odd')
    wait_for(lambda: total(clients[0].request('FT.SEARCH', 'idx', '*', 'NOCONTENT', 'LIMIT', 0, 0)) == 7)

    def aggregate(case, node, *steps, expression='*', **options):
        return q(case, node, 'FT.AGGREGATE', 'idx', expression, *steps, **options)

    load = ('LOAD', 2, '@rank', '@body')
    ascending = ('SORTBY', 2, '@rank', 'ASC')
    measures = ('REDUCE', 'COUNT', 0, 'AS', 'n', 'REDUCE', 'SUM', 1, '@rank', 'AS', 'sum',
                'REDUCE', 'AVG', 1, '@rank', 'AS', 'avg', 'REDUCE', 'STDDEV', 1, '@rank', 'AS', 'std')
    grouped = ('GROUPBY', 1, '@category', *measures, 'SORTBY', 2, '@category', 'ASC')
    for node in range(3):
        aggregate('global COUNT SUM AVG STDDEV', node, 'GROUPBY', 0, *measures)
        aggregate('global grouped statistics', node, *grouped)
        aggregate('global group page', node, *grouped, 'LIMIT', 1, 1)
        aggregate('distinct values across shards', node, 'GROUPBY', 0, 'REDUCE', 'COUNT_DISTINCT',
                  1, '@body', 'AS', 'distinct', 'REDUCE', 'MIN', 1, '@rank', 'AS', 'min',
                  'REDUCE', 'MAX', 1, '@rank', 'AS', 'max')
        for direction in ('ASC', 'DESC'):
            for offset, count in ((0, 0), (0, 1), (1, 3), (5, 5), (9, 2)):
                aggregate(f'global {direction} page {offset} {count}', node, *load,
                          'SORTBY', 2, '@rank', direction, 'LIMIT', offset, count)
    for expression in ('apple', 'absent', '@rank:[1 5]'):
        aggregate('filtered measures ' + expression, 1, 'GROUPBY', 0, *measures, expression=expression)
        aggregate('filtered sort ' + expression, 2, *load, *ascending, 'LIMIT', 1, 3, expression=expression)
    aggregate('load after global sort', 2, *ascending, *load, 'LIMIT', 1, 3)
    aggregate('computed global sort', 1, 'APPLY', '@rank * 2', 'AS', 'double',
              'FILTER', '@double > 2', 'SORTBY', 2, '@double', 'DESC', 'LIMIT', 1, 3)
    aggregate('sorted MAX and LIMIT', 2, *load, *ascending, 'MAX', 4, 'LIMIT', 1, 2)
    aggregate('single group after global limit', 2, *ascending, 'LIMIT', 1, 3, 'GROUPBY', 0, *measures)
    aggregate('missing field', 1, 'SORTBY', 2, '@absent', 'ASC')
    aggregate('invalid syntax', 2, *load, expression='(')

    def start(case, node, *pipeline, count):
        # Disconnect before reading, also checking the handle is not scoped
        # to the creating connection.
        with closing(Connection(clients[node].port, protocol)) as client:
            result = aggregate(case, node, *pipeline, 'WITHCURSOR', 'COUNT', count,
                               client=client, view=lambda reply: normalize(reply, 'plain', '0')[0])
        return normalize(result, 'plain', '0')[1]

    def read(case, node, cursor, *extra, action='READ'):
        def view(reply):
            result, returned = normalize(reply, 'plain', cursor)
            if cursor == '0' or returned not in (cursor, '0'):
                return ['invalid cursor continuity', result]
            return result
        with closing(Connection(clients[node].port, protocol)) as client:
            q(case, node, 'FT.CURSOR', action, 'idx', '<cursor>', *extra,
              cursor=cursor, client=client, view=view)

    cursor = start('cursor first page', 0, *load, *ascending, count=2)
    read('cursor wrong coordinator', 1, cursor, 'COUNT', 2)
    for page in range(1, 5):
        read(f'cursor fresh connection page {page}', 0, cursor, 'COUNT', 2)
    cursor = start('group cursor first page', 1, *grouped, count=1)
    read('group cursor next', 1, cursor, 'COUNT', 1)
    read('group cursor exact page boundary', 1, cursor, 'COUNT', 1)
    cursor = start('cursor explicit deletion', 2, *load, *ascending, count=1)
    read('cursor delete on another coordinator', 0, cursor, action='DEL')
    read('cursor delete on its coordinator', 2, cursor, action='DEL')
    read('cursor read after deletion', 2, cursor)

    # Compare a remote mutation between pages with the values visible on the
    # reference. Retain the actual live data as a separate observation.
    cursor = start('cursor load after sort', 0, *ascending, *load, count=1)
    remote = f'doc:{{{tags[2]}}}:6'
    q('update unread document', 2, 'HSET', remote, 'body', 'changed')
    q('observe remote update', 2, 'HGET', remote, 'body')
    for page in range(1, 5):
        read(f'cursor after update page {page}', 0, cursor, 'COUNT', 2)
    q('restore remote document', 2, 'HSET', remote, 'body', 'pear')

    cursor = start('cursor before drop', 0, *load, *ascending, count=1)
    q('drop on another coordinator', 2, 'FT.DROPINDEX', 'idx')
    read('cursor after drop', 0, cursor)
    q('recreate on third coordinator', 1, *schema)
    read('cursor after recreation', 0, cursor)
    read('cursor second read after recreation', 0, cursor)

    sparse_and_knn(clients, tags, q, total)


def sparse_and_knn(clients, tags, q, total):
    q('point schema', 0, 'FT.CREATE', 'points', 'PREFIX', 1, 'p:', 'SKIPINITIALSCAN', 'SCHEMA',
      'n', 'NUMERIC', 'SORTABLE', 'sample', 'NUMERIC', 'SORTABLE', 'bucket', 'TAG', 'SORTABLE',
      'v', 'VECTOR', 'FLAT', 6, 'TYPE', 'FLOAT32', 'DIM', 2, 'DISTANCE_METRIC', 'L2')
    # The last shard lacks sample entirely. On the first it is partially
    # populated. Each distinct distance x² has a unique power of two as n.
    for node, positions in enumerate(((0, 3, 4, 5), (1,), (2, 6))):
        for x in positions:
            sample = ('sample', x + 3) if x in (0, 1, 3, 4) else ()
            q(f'point {x}', node, 'HSET', f'p:{{{tags[node]}}}:{x}', 'n', 2 ** x,
              'v', struct.pack('<2f', x, 0), 'bucket', 'near' if x < 3 else 'far', *sample)
    wait_for(lambda: total(clients[1].request('FT.SEARCH', 'points', '*', 'NOCONTENT', 'LIMIT', 0, 0)) == 7)

    count = ('REDUCE', 'COUNT', 0, 'AS', 'nrows')
    stats = (*count, 'REDUCE', 'SUM', 1, '@sample', 'AS', 'sum', 'REDUCE', 'AVG', 1, '@sample',
             'AS', 'avg', 'REDUCE', 'STDDEV', 1, '@sample', 'AS', 'std')
    ordered = ('SORTBY', 2, '@n', 'DESC')
    groups = ('GROUPBY', 1, '@bucket', *stats, 'SORTBY', 2, '@bucket', 'ASC')
    q('sparse shard', 0, 'FT.AGGREGATE', 'points', '*', 'GROUPBY', 0, *stats)
    q('partially sparse shard', 1, 'FT.AGGREGATE', 'points', '@n:[1 2]|@n:[8 32]', 'GROUPBY', 0, *stats)
    q('sparse groups', 2, 'FT.AGGREGATE', 'points', '*', *groups)
    q('sparse groups after sort', 2, 'FT.AGGREGATE', 'points', '*', *ordered, *groups)

    # Each primary supplies up to three hits (six in total). Only the global
    # nearest three enter the pipeline. Their n values sum to 1 + 2 + 4.
    knn = ('FT.AGGREGATE', 'points', '(*)=>[KNN 3 @v $q AS distance]')
    options = ('PARAMS', 2, 'q', bytes(8), 'DIALECT', 2)
    by_n = ('GROUPBY', 0, *count, 'REDUCE', 'SUM', 1, '@n', 'AS', 'sum')
    q('KNN count and sum', 0, *knn, *by_n, *options)
    q('KNN before filter', 1, *knn, 'FILTER', '@n > 2', *by_n, *options)
    q('KNN before sparse group', 2, *knn, 'GROUPBY', 0, *stats, *options)
    q('KNN before sort and page', 0, *knn, 'LOAD', 2, '@n', '@distance', *ordered, 'LIMIT', 1, 2, *options)
    q('range before sparse group', 1, 'FT.AGGREGATE', 'points',
      '@v:[VECTOR_RANGE 4 $q]=>{$YIELD_DISTANCE_AS:distance}', 'GROUPBY', 0, *stats, *options)

    # Unsorted counts can depend on which shard replies first. Check the
    # first row and exhausted pages, then a positive offset with exactly
    # one match per shard. Leave projections empty to avoid ordering ties.
    for offset, count in ((0, 0), (0, 1), (5, 5), (9, 2)):
        q(f'unordered page {offset} {count}', 1, 'FT.AGGREGATE', 'points', '*', 'LIMIT', offset, count)
    q('unordered offset', 1, 'FT.AGGREGATE', 'points', '@n:[1 4]', 'LIMIT', 1, 1)
    # KNN has already materialized the candidate set. Rejected rows reduce
    # the total, even if none of the nearest three survives. A count-only
    # request returns the pre-filter candidate count.
    filtered = (*knn, 'FILTER', '@n > 1')
    q('KNN filtered total', 0, *filtered, *options)
    q('KNN filtered empty total', 1, *knn, 'FILTER', '@n > 128', *options)
    q('KNN filtered count only', 2, *filtered, 'LIMIT', 0, 0, *options)
    q('KNN filtered first page', 0, *filtered, 'LIMIT', 0, 1, *options)
    q('KNN filtered second page', 1, *filtered, 'LIMIT', 1, 1, *options)
    q('KNN count only', 2, *knn, 'LIMIT', 0, 0, *options)
