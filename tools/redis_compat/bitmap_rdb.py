"""Native bitmap RDB, actual bidirectional replication, conversion and recovery."""
from rdb_collections import main
from rdb_wire import dump, length


def fixtures():
    for index, raw in enumerate((b'\x81\xaa\0\xff', b'\xff' * 10000,
                                 b'\xaa\x55' * 5000, b'\0' * 4)):
        key = f'rdb:bitmap:{index}'
        yield key, [
            ('CONFIG', 'SET', 'bitmap-default-roaring', 'yes'),
            ('SET', key, raw), ('SETBIT', key, 0, raw[0] >> 7),
            ('SETBIT', key, 200001, 0),
        ], [
            ('TYPE', key), ('GET', key), ('BITCOUNT', key),
            ('GETBIT', key, 0), ('GETBIT', key, 200001),
            ('BITPOS', key, 0), ('BITPOS', key, 1, 20000, 25001),
            ('BITCOUNT', key, 60000, 70001, 'BIT'),
            ('BITRANGEINTARRAY', key, 0, 79, 'BIT', 'LIMIT', 15),
            ('BITRANGEINTARRAY', key, -1, -1, 'ZEROS', 'LIMIT', 1),
            ('BITFIELD_RO', key, 'GET', 'i9', 5, 'GET', 'u13', 65530),
        ], [('SETBIT', key, 200000, 1), ('BITFIELD', key, 'INCRBY', 'u9', 61, 17)]
    for operation in ('SETBIT', 'BITFIELD', 'BITOP'):
        key = 'rdb:bitmap:transition:' + operation
        mutate = (operation, key, 0, 1) if operation == 'SETBIT' else (
            ('BITFIELD', key, 'SET', 'u8', 0, 128) if operation == 'BITFIELD'
            else ('BITOP', 'OR', key, key))
        yield key, [('CONFIG', 'SET', 'bitmap-default-roaring', 'no'),
                    ('SET', key, b'\x80\0')], [
                        ('TYPE', key), ('GET', key), ('BITCOUNT', key),
                        ('BITFIELD_RO', key, 'GET', 'u16', 0),
                    ], [('CONFIG', 'SET', 'bitmap-default-roaring', 'yes'), mutate]
    key = 'rdb:bitmap:empty'
    empty = dump(b'\x21' + length(0) + length(8) + bytes(8))
    yield key, [('RESTORE', key, 0, empty)], [
        ('TYPE', key), ('BITCOUNT', key), ('BITPOS', key, 0), ('GETBIT', key, 7),
        ('BITRANGEINTARRAY', key, 0, -1, 'ZEROS'),
    ], [('SETBIT', key, 15, 0)]


if __name__ == '__main__':
    main(fixtures, __doc__, profile='bare')
