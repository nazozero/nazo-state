"""Probabilistic snapshots, actual replication, mutation and durable recovery."""
from rdb_collections import main


def fixtures():
    members = [b'a\x00', b'b\xff', b'', b'c', b'd', b'e', b'f', b'g', b'h']
    for capacity, error, expansion in ((2, 0.01, 1), (3, 0.000001, 2), (4, 0.1, 3), (5, 0.01, 0)):
        key = f'rdb:bloom:{capacity}:{expansion}'
        setup = [('BF.RESERVE', key, error, capacity, 'EXPANSION', expansion)]
        # Retain binary members and duplicates in the same insertion order.
        setup += [('BF.ADD', key, member) for member in members[:capacity] + members[:2]]
        queries = [
            ('TYPE', key), ('BF.INFO', key), ('BF.DEBUG', key), ('BF.CARD', key),
            ('BF.MEXISTS', key, *members, b'absent', b'\x00'),
            ('BF.SCANDUMP', key, 0), ('BF.SCANDUMP', key, 1),
        ]
        mutations = [('BF.ADD', key, member) for member in members[capacity:] + [b'added', b'a\x00']]
        yield key, setup, queries, mutations
    # The reference's TopK saver truncates binary members at NUL. Binary-state
    # preservation has a separate codec probe; ordinary replication uses ASCII
    # here so the oracle does not silently erase that reference defect.
    key = 'rdb:topk'
    yield key, [
        ('TOPK.RESERVE', key, 3, 8, 7, 1),
        ('TOPK.INCRBY', key, 'alpha', 9, 'beta', 7, 'gamma', 5, 'delta', 2),
    ], [
        ('TYPE', key), ('TOPK.INFO', key), ('TOPK.LIST', key, 'WITHCOUNT'),
        ('TOPK.QUERY', key, 'alpha', 'beta', 'gamma', 'delta', 'omega'),
        ('TOPK.COUNT', key, 'alpha', 'beta', 'gamma', 'delta', 'omega'),
    ], [
        ('TOPK.INCRBY', key, 'delta', 17, 'alpha', 4, 'omega', 11),
        ('TOPK.ADD', key, 'alpha', 'gamma', 'gamma'),
    ]
    for compression in (1, 7, 100):
        key = f'rdb:tdigest:{compression}'
        setup = [
            ('TDIGEST.CREATE', key, 'COMPRESSION', compression),
            ('TDIGEST.ADD', key, *range(-20, 80), -0.0, 0.0, -0.0),
        ]
        queries = [
            ('TYPE', key), ('TDIGEST.INFO', key),
            ('TDIGEST.MIN', key), ('TDIGEST.MAX', key),
            ('TDIGEST.QUANTILE', key, 0, 0.1, 0.5, 0.9, 1),
            ('TDIGEST.CDF', key, -20, -1, 0, 25, 100),
            ('TDIGEST.TRIMMED_MEAN', key, 0.1, 0.9),
        ]
        mutations = [
            ('TDIGEST.ADD', key, 5, 1, 16, 7, -30, 99),
            ('TDIGEST.MERGE', key, 1, key),
        ]
        yield key, setup, queries, mutations
    key = 'rdb:tdigest-reset'
    yield key, [
        ('TDIGEST.CREATE', key, 'COMPRESSION', 7),
        ('TDIGEST.ADD', key, 1, 2, 3),
    ], [
        ('TDIGEST.INFO', key), ('TDIGEST.QUANTILE', key, 0, 0.5, 1),
    ], [('TDIGEST.RESET', key), ('TDIGEST.ADD', key, 9, 9, 7, -5)]
    for capacity, bucket, expansion in ((4, 2, 1), (8, 2, 2), (12, 3, 3), (4, 2, 0)):
        key = f'rdb:cuckoo:{capacity}:{expansion}'
        setup = [('CF.RESERVE', key, capacity, 'BUCKETSIZE', bucket, 'EXPANSION', expansion)]
        setup += [('CF.ADD', key, member) for member in members + members[:2]]
        queries = [
            ('TYPE', key), ('CF.INFO', key), ('CF.DEBUG', key),
            ('CF.MEXISTS', key, *members, b'absent'), ('CF.COUNT', key, b'a\x00'),
            ('CF.SCANDUMP', key, 0), ('CF.SCANDUMP', key, 1),
        ]
        mutations = [
            ('CF.ADDNX', key, b'a\x00'), ('CF.ADD', key, b'new'),
            ('CF.ADD', key, b'duplicate'), ('CF.ADD', key, b'duplicate'),
            ('CF.DEL', key, b'a\x00'), ('CF.DEL', key, b'b\xff'),
        ]
        yield key, setup, queries, mutations


if __name__ == '__main__':
    main(fixtures, __doc__)
