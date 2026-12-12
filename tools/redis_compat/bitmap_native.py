"""Native bitmap semantics on actual RESP2/3 sockets, including transactional edits."""
import argparse
from contextlib import ExitStack, closing
import hashlib
import json
from pathlib import Path
import random
import tempfile

from bitmap_cases import cases as range_cases
from matrix import reference
from streams import server
from wire import Connection


def cases(protocol):
    for enabled in ('no', 'yes'):
        yield 'config', ('CONFIG', 'SET', 'bitmap-default-roaring', enabled)
        yield 'config', ('CONFIG', 'GET', 'bitmap-default-roaring')
        for label, command in range_cases(protocol, 40):
            yield label, command
            if command[0] == 'SET' and isinstance(command[2], bytes) and command[2]:
                yield 'convert no-op', ('SETBIT', command[1], 0, command[2][0] >> 7)
                yield 'type after conversion', ('TYPE', command[1])
        for shape in ('empty', 'scalar', 'runs', 'bitset'):
            raw = {'empty': b'', 'scalar': b'\x81\xaa\0\xff',
                   'runs': b'\xff' * 8193, 'bitset': b'\xaa\x55' * 4096}[shape]
            key = 'bitmap:shape:' + shape
            yield shape, ('SET', key, raw)
            yield shape, ('SETBIT', key, 0, raw[0] >> 7 if raw else 0)
            yield shape, ('SETBIT', key, 200001, 0)
            for operation in ('TYPE', 'GET', 'STRLEN', 'BITCOUNT'):
                yield shape, (operation, key)
            for position in (0, 7, 63, 64, 65535, 65536, 200000, 200001, 200002):
                yield shape, ('GETBIT', key, position)
            yield shape, ('BITFIELD', key, 'SET', 'i7', 65534, -17, 'GET', 'i9', 65533)
            yield shape, ('BITFIELD', key, 'OVERFLOW', 'FAIL', 'INCRBY', 'u4', 200005, 100)
            yield shape, ('BITCOUNT', key)
            yield shape, ('BITRANGEINTARRAY', key, -1, -1, 'ZEROS')
        for operation in ('AND', 'OR', 'XOR', 'NOT', 'DIFF', 'DIFF1', 'ANDOR', 'ONE'):
            for command in (('SET', 'bits:a', b'\x81\xaa\0\xff'),
                            ('SET', 'bits:b', b'\x0f\x33\x55'),
                            ('SET', 'bits:c', b'\xaa\xf0\x01\x55\0')):
                yield operation, command
            source = ['bits:a'] if operation == 'NOT' else ['bits:a', 'bits:b', 'bits:c', 'bits:absent']
            for turn in ('strings', 'mixed', 'config off existing native'):
                if turn == 'mixed':
                    yield turn, ('CONFIG', 'SET', 'bitmap-default-roaring', 'yes')
                    yield turn, ('SETBIT', 'bits:a', 0, 1)
                if turn == 'config off existing native':
                    yield turn, ('CONFIG', 'SET', 'bitmap-default-roaring', 'no')
                yield operation + '/' + turn, ('BITOP', operation, 'bits:a', *source)
                for command in (('TYPE', 'bits:a'), ('BITCOUNT', 'bits:a'),
                                ('BITFIELD_RO', 'bits:a', 'GET', 'i32', 0),
                                ('BITRANGEINTARRAY', 'bits:a', 0, -1)):
                    yield operation + '/' + turn, command
            yield 'restore config', ('CONFIG', 'SET', 'bitmap-default-roaring', enabled)
        for command in (
            ('SET', 'bitmap:tx', b'\x80\0'), ('MULTI',),
            ('SETBIT', 'bitmap:tx', 0, 1), ('TYPE', 'bitmap:tx'),
            ('BITFIELD', 'bitmap:tx', 'OVERFLOW', 'FAIL', 'INCRBY', 'u8', 55, 256),
            ('BITOP', 'XOR', 'bitmap:tx', 'bitmap:tx', 'bits:b'),
            ('BITCOUNT', 'bitmap:tx'), ('EXEC',), ('TYPE', 'bitmap:tx'),
            ('EVAL', "redis.call('SETBIT',KEYS[1],81,1); return {redis.call('TYPE',KEYS[1]),redis.call('BITCOUNT',KEYS[1]),redis.call('BITFIELD_RO',KEYS[1],'GET','u16',75)}", 1, 'bitmap:tx'),
        ):
            yield 'ordered scope', command
    for offset in (-1, '-0', '01', 4294967295, 4294967296, 9223372036854775807):
        yield 'offset admission', ('GETBIT', 'bits:a', offset)
        if str(offset) != '4294967295':
            yield 'offset admission', ('SETBIT', 'bits:a', offset, 'bad')
    yield 'string command type', ('CONFIG', 'SET', 'bitmap-default-roaring', 'yes')
    yield 'string command type', ('SETBIT', 'bitmap:typed', 1, 1)
    for command in (('MGET', 'bitmap:typed', 'bits:absent'), ('GETEX', 'bitmap:typed'),
                    ('APPEND', 'bitmap:typed', 'x'), ('GETSET', 'bitmap:typed', 'x'),
                    ('GETDEL', 'bitmap:typed'), ('INCR', 'bitmap:typed'),
                    ('GETRANGE', 'bitmap:typed', 0, -1), ('SETRANGE', 'bitmap:typed', 1, 'x'),
                    ('BITCONVERT', 'bitmap:typed'), ('BITROAROP', 'OR', 'x', 'bitmap:typed')):
        yield 'string command type', command


def request(command):
    return [({'bytes': len(v), 'sha256': hashlib.sha256(v).hexdigest()} if len(v) > 128 else {'hex': v.hex()})
            if isinstance(v, bytes) else v for v in command]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--redis-server', required=True)
    parser.add_argument('--nazo-server', required=True)
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    total = failed = 0
    with args.output.open('w') as output:
        for mode in (None, 'write-group', 'sync-group'):
            with tempfile.TemporaryDirectory() as folder, ExitStack() as stack:
                oracle = stack.enter_context(reference(args, 'bare'))
                candidate = stack.enter_context(server(args.nazo_server, Path(folder), mode))
                for protocol in (2, 3):
                    left = stack.enter_context(closing(Connection(oracle, protocol)))
                    right = stack.enter_context(closing(Connection(candidate, protocol)))
                    for label, command in cases(protocol):
                        a, b = left.request(*command), right.request(*command)
                        same = a == b
                        total += 1; failed += not same
                        output.write(json.dumps(dict(mode=mode or 'memory', resp=protocol,
                            case=label, request=request(command), reference=a, candidate=b, equal=same)) + '\n')
                    output.flush()
    print(json.dumps(dict(observations=total, differences=failed)), flush=True)
    assert failed == 0


if __name__ == '__main__':
    main()
