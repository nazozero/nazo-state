#!/usr/bin/env python3
"""Exact Redis double parsing and output across deterministic binary64 samples."""
import argparse
import json
from pathlib import Path
import struct
import tempfile

from servers import reference, running
from wire import Connection


def values(count):
    yield from (0, 1 << 63, 1, (1 << 63) | 1, 0x7fefffffffffffff,
                0x0010000000000000, 0x000fffffffffffff,
                0xb04c2eb8a9aadcc7, 0xdc846be4d221d80e, 0x544bbc8120f587e7)
    bits = 0x7d8322c917a55f01
    for _ in range(count):
        bits ^= (bits << 13) & ((1 << 64) - 1)
        bits ^= bits >> 7
        bits ^= (bits << 17) & ((1 << 64) - 1)
        if (bits >> 52) & 2047 != 2047:
            yield bits


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--redis-server', required=True)
    parser.add_argument('--candidate', required=True)
    parser.add_argument('--samples', type=int, default=20000)
    args = parser.parse_args()
    failed = False
    with tempfile.TemporaryDirectory() as directory:
        with reference(args, 'bare') as oracle, running(
                [args.candidate, '127.0.0.1:0'], Path(directory)) as candidate:
            for protocol in (2, 3):
                left, right = Connection(oracle, protocol), Connection(candidate, protocol)
                try:
                    for bits in values(args.samples):
                        value = struct.unpack('>d', bits.to_bytes(8, 'big'))[0].hex()
                        replies = []
                        for connection in (left, right):
                            replies.append([
                                connection.request('ZADD', 'numeric-format', value, 'member'),
                                connection.request('ZSCORE', 'numeric-format', 'member'),
                            ])
                        equal = replies[0] == replies[1]
                        failed |= not equal
                        print(json.dumps(dict(protocol=protocol, bits=f'{bits:016x}',
                                              input=value, reference=replies[0], candidate=replies[1],
                                              equal=equal)), flush=True)
                finally:
                    left.close()
                    right.close()
    raise SystemExit(int(failed))


if __name__ == '__main__':
    main()
