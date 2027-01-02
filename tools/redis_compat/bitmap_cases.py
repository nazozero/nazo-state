"""Bitmap range boundaries, paging, option order and transaction reads."""
import argparse
import json
from pathlib import Path
import random
import tempfile

from servers import reference, running
from wire import Connection


def cases(version, samples=100):
    key, wrong, missing = (f'p{version}:bitmap:{s}' for s in ('value', 'wrong', 'missing'))
    label = 'bitmap range offsets and boundaries'
    for command in (['DEL', key, wrong, missing], ['LPUSH', wrong, 'x']):
        yield label, command
    rng = random.Random(812158)
    for data in (b'', b'\xff', b'\x00', b'\x81\xaa\x00\xff', rng.randbytes(128)):
        yield label, ['SET', key, data]
        for start, end in ((0, -1), (-999, -998), (-998, -999), (0, -999),
                           (-1, -1), (0, 0), (999, -1), (5, 3),
                           (-9223372036854775808, 9223372036854775807)):
            for unit in ('BYTE', 'BIT'):
                yield label, ['BITCOUNT', key, start, end, unit]
                for target in (0, 1):
                    yield label, ['BITPOS', key, target, start, end, unit]
                for options in ([], ['ZEROS'], ['LIMIT', 1], ['LIMIT', 3, 'ZEROS'],
                                ['LIMIT', 0], ['LIMIT', 3, 'LIMIT', 2],
                                ['BYTE', 'ZEROS', 'BIT', 'LIMIT', 2]):
                    yield label, ['BITRANGEINTARRAY', key, start, end, unit, *options]
        for target in (0, 1):
            for start in (-999, 0, 1, 999):
                yield label, ['BITPOS', key, target, start]
    for _ in range(samples):
        data = rng.randbytes(rng.randrange(1, 256))
        yield label, ['SET', key, data]
        start, end = rng.randrange(-2600, 2600), rng.randrange(-2600, 2600)
        unit = rng.choice(('BIT', 'BYTE'))
        yield label, ['BITRANGEINTARRAY', key, start, end, unit,
                      'LIMIT', rng.randrange(1, 20), *rng.choice(([], ['ZEROS']))]
    for source in (key, wrong, missing):
        for tail in ([], ['LIMIT'], ['LIMIT', -1], ['LIMIT', '01'], ['LIMIT', 'x'],
                     ['ZEROS', 'ZEROS'], ['bad'], ['BIT', 'BYTE']):
            yield label, ['BITRANGEINTARRAY', source, 0, -1, *tail]
        yield label, ['BITPOS', source, 0, 99, 100]
    for command in (['SET', key, b'\xff\xff'], ['MULTI'], ['SETBIT', key, 0, 0],
                    ['BITRANGEINTARRAY', key, 0, -1, 'BIT', 'ZEROS'],
                    ['BITRANGEINTARRAY', key, 0, -1, 'LIMIT', 1], ['EXEC'],
                    ['GET', key], ['DEL', key, wrong]):
        yield label, command


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--redis-server', required=True)
    parser.add_argument('--candidate', required=True)
    parser.add_argument('--samples', type=int, default=100)
    args = parser.parse_args()
    total = failed = 0
    with tempfile.TemporaryDirectory() as tmp, reference(args, 'bare') as redis:
        with running([args.candidate, '127.0.0.1:0'], Path(tmp)) as candidate:
            for version in (2, 3):
                left, right = Connection(redis, version), Connection(candidate, version)
                try:
                    for case, command in cases(version, args.samples):
                        a, b = left.request(*command), right.request(*command)
                        total += 1
                        if a != b:
                            failed += 1
                            print(json.dumps(dict(resp=version, case=case,
                                                  request=[x.hex() if isinstance(x, bytes) else x for x in command],
                                                  reference=a, candidate=b, equal=False)))
                finally:
                    left.close()
                    right.close()
    print(json.dumps(dict(observations=total, differences=failed)))
    raise SystemExit(bool(failed))


if __name__ == '__main__':
    main()
