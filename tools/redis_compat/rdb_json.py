"""Typed JSON cross-DUMP/RESTORE, bidirectional replication and durable recovery."""
from rdb_collections import main


def fixtures():
    for hint in ('default', 'FP64', 'FP32', 'FP16', 'BF16'):
        key = 'rdb:json:' + hint
        options = [] if hint == 'default' else ['FPHA', hint]
        yield key, [('JSON.SET', key, '$', '[0.3,0.1,1.0]', *options)], [
            ('TYPE', key), ('JSON.GET', key), ('JSON.GET', key, '$[0]'),
            ('JSON.GET', key, '$[*]'), ('JSON.RESP', key, '$'),
        ], [('JSON.NUMINCRBY', key, '$[0]', '0.0001')]
    key = 'rdb:json:nested'
    yield key, [('JSON.SET', key, '$', '{"a/b":[[0.3,0.1],[0.7,0.2]],"integer":[1,2],"text":"value"}',
                 'FPHA', 'FP16')], [('JSON.GET', key), ('JSON.GET', key, "$['a/b'][0][0]"),
                                   ('JSON.GET', key, '$.integer')], [
        ('JSON.DEL', key, "$['a/b'][0]"), ('JSON.ARRAPPEND', key, "$['a/b']", '[1.5,2.5]')]
    key = 'rdb:json:wide'
    yield key, [('JSON.SET', key, '$', '{"n":9.576147187782598e-197,"e":1e30,"u":18446744073709551615}')], [
        ('JSON.GET', key), ('JSON.GET', key, '$.n'), ('JSON.GET', key, '$.u'),
    ], [('JSON.SET', key, '$.other', '5')]


if __name__ == '__main__':
    main(case_fixtures=fixtures, description=__doc__)
