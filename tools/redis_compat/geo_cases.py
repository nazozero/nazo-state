"""Geo radius/search/store semantics, atomic replacement and durable reopen."""
import argparse
from contextlib import ExitStack
import json
from pathlib import Path
import random
import tempfile
from matrix import reference
from streams import server
from wire import Connection


def cases(version, samples=80):
    key, target, wrong, missing = (f'p{version}:geo:{s}' for s in ('source', 'target', 'wrong', 'missing'))
    label = 'geographic query and atomic destination'
    for request in (['DEL', key, target, wrong, missing], ['SET', wrong, 'string'],
                    ['GEOADD', key, 13.361389, 38.115556, 'Palermo', 15.087269, 37.502669, 'Catania',
                     13.583333, 37.316667, 'Agrigento', 12.5, 38, b'binary\0member']):
        yield label, request
    prefixes = [
        ['GEOSEARCH', key, 'FROMLONLAT', 15, 37, 'BYRADIUS', 300, 'km'],
        ['GEOSEARCH', key, 'FROMMEMBER', 'Palermo', 'BYBOX', 600, 600, 'KM'],
        ['GEORADIUS', key, 15, 37, 300, 'km'],
        ['GEORADIUS_RO', key, 15, 37, 300, 'KM'],
        ['GEORADIUSBYMEMBER', key, 'Palermo', 300, 'km'],
        ['GEORADIUSBYMEMBER_RO', key, 'Palermo', 300, 'Km'],
    ]
    for prefix in prefixes:
        for options in (['ASC'], ['DESC'], ['COUNT', 2], ['ANY', 'COUNT', 100, 'ASC'],
                        ['WITHDIST', 'WITHHASH', 'WITHCOORD', 'ASC'], ['ASC', 'DESC', 'COUNT', 2],
                        ['COUNT', 3, 'COUNT', 1], ['COUNT', 0], ['ANY'], ['bad']):
            yield label, [*prefix, *options]
    for origin in (key, missing, wrong):
        for query in (
            ['GEOSEARCH', origin, 'FROMMEMBER', 'Palermo', 'BYRADIUS', 200, 'km'],
            ['GEOSEARCH', origin, 'FROMLONLAT', 0, 0, 'BYBOX', -1, 2, 'm'],
            ['GEOSEARCH', origin, 'FROMMEMBER', 'Palermo', 'FROMMEMBER', 'Catania', 'BYRADIUS', 300, 'km', 'ASC'],
            ['GEOSEARCH', origin, 'FROMLONLAT', 0, 0, 'FROMMEMBER', 'Palermo', 'BYRADIUS', 1, 'km'],
            ['GEOSEARCH', origin, 'FROMLONLAT', 0, 0, 'BYRADIUS', 1, 'm', 'BYRADIUS', 300, 'km'],
            ['GEOSEARCH', origin, 'FROMLONLAT', 0, 0, 'BYRADIUS', 1, 'm', 'BYBOX', 3, 3, 'km'],
            ['GEOSEARCH', origin, 'COUNT', 1, 'WITHDIST', 'WITHCOORD', 'ASC'],
            ['GEORADIUS', origin, 'bad', 0, 1, 'm'],
            ['GEORADIUS', origin, 190, -90, 1, 'm'],
            ['GEORADIUS', origin, 0, 0, 'bad', 'bad'],
            ['GEORADIUS', origin, 0, 0, -1, 'bad'],
            ['GEORADIUSBYMEMBER', origin, 'no-such-member', 'bad', 'bad'],
            ['GEORADIUSBYMEMBER', origin, 'no-such-member', 'bad', 'bad', 'STORE', target],
            ['GEORADIUS_RO', origin, 0, 0, 1, 'm', 'STORE', target],
        ):
            yield label, query
    for command in (
        ['SET', target, 'old'], ['PEXPIREAT', target, 4102444800000],
        ['GEOSEARCHSTORE', target, key, 'FROMMEMBER', 'Palermo', 'BYRADIUS', 300, 'km', 'COUNT', 2],
        ['ZRANGE', target, 0, -1, 'WITHSCORES'], ['PEXPIRETIME', target],
        ['GEOSEARCHSTORE', target, key, 'FROMMEMBER', 'Palermo', 'BYRADIUS', 300, 'km', 'STOREDIST'],
        ['ZRANGE', target, 0, -1, 'WITHSCORES'],
        ['GEORADIUS', key, 15, 37, 300, 'km', 'STOREDIST', target],
        ['ZRANGE', target, 0, -1, 'WITHSCORES'],
        ['GEORADIUSBYMEMBER', key, 'Palermo', 300, 'km', 'STORE', target, 'STOREDIST', target],
        ['ZRANGE', target, 0, -1, 'WITHSCORES'],
        ['GEOSEARCHSTORE', target, key, 'FROMLONLAT', 0, 0, 'BYRADIUS', 1, 'm', 'WITHDIST'],
        ['GEOSEARCHSTORE', target, missing, 'FROMMEMBER', 'missing', 'BYRADIUS', 1, 'm'],
        ['EXISTS', target], ['WATCH', target],
        ['GEOSEARCHSTORE', target, missing, 'FROMMEMBER', 'missing', 'BYRADIUS', 1, 'm'],
        ['MULTI'], ['PING'], ['EXEC'],
        ['WATCH', target], ['GEORADIUS', key, 15, 37, 300, 'km', 'STORE', target],
        ['MULTI'], ['PING'], ['EXEC'],
        ['MULTI'], ['GEOSEARCHSTORE', target, key, 'FROMMEMBER', 'Palermo', 'BYRADIUS', 500, 'km'],
        ['GEORADIUSBYMEMBER', target, 'Palermo', 500, 'km', 'ASC'], ['EXEC'],
        ['EVAL', "return redis.call('GEOSEARCHSTORE',KEYS[1],KEYS[2],'FROMMEMBER','Palermo','BYRADIUS',500,'km')", 2, target, key],
        ['GEOSEARCHSTORE', key, key, 'FROMMEMBER', 'Palermo', 'BYRADIUS', 500, 'km'],
        ['GEORADIUS', key, 15, 37, 1000, 'km', 'ASC', 'WITHCOORD'],
    ):
        yield label, command
    rng = random.Random(158812)
    batch = []
    for i in range(120):
        batch += [rng.uniform(-170, 170), rng.uniform(-80, 80), f'm{i}']
    yield label, ['DEL', key]
    yield label, ['GEOADD', key, *batch]
    for _ in range(samples):
        center = [rng.uniform(-170, 170), rng.uniform(-80, 80)]
        radius = rng.uniform(100, 12000)
        shape = rng.choice([['BYRADIUS', radius, 'km'], ['BYBOX', radius, radius / 2, 'km']])
        yield label, ['GEOSEARCH', key, 'FROMLONLAT', *center, *shape, 'ASC', 'WITHDIST', 'WITHHASH', 'WITHCOORD', 'COUNT', 10]
        yield label, ['GEOSEARCHSTORE', target, key, 'FROMLONLAT', *center, *shape, 'DESC', 'COUNT', 5, 'STOREDIST']
        yield label, ['ZRANGE', target, 0, -1, 'WITHSCORES']
    for command in (['DEL', key], ['ZADD', key, -1, 'neg', 4503599627370495, 'max',
                                     4503599627370496, 'over', 'inf', 'infinite'],
                    ['GEORADIUS', key, 0, 0, 40000, 'km', 'ASC', 'WITHHASH'],
                    ['GEORADIUSBYMEMBER', key, 'over', 1, 'm'],
                    ['GEOADD', key, 0, 0, 'origin'],
                    ['GEOSEARCHSTORE', target, key, 'FROMMEMBER', 'origin', 'BYRADIUS', 1, 'm'],
                    ['DEL', wrong]):
        yield label, command


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('--redis-server', required=True)
    p.add_argument('--candidate', required=True)
    p.add_argument('--samples', type=int, default=80)
    args = p.parse_args()
    total = failed = 0

    def record(command, expected, actual, mode, protocol):
        nonlocal total, failed
        total += 1
        if expected != actual:
            failed += 1
            print(json.dumps(dict(mode=mode or 'memory', protocol=protocol,
                request=[x.hex() if isinstance(x, bytes) else x for x in command],
                reference=expected, candidate=actual)), flush=True)

    for mode in (None, 'sync-group'):
        for protocol in (2, 3):
            with ExitStack() as stack:
                directory = Path(stack.enter_context(tempfile.TemporaryDirectory()))
                ref = stack.enter_context(reference(args, 'bare'))
                left = Connection(ref, protocol)
                stack.callback(left.close)
                with server(args.candidate, directory, mode) as port:
                    right = Connection(port, protocol)
                    try:
                        for _, command in cases(protocol, args.samples):
                            record(command, left.request(*command), right.request(*command), mode, protocol)
                        command = ['ZRANGE', f'p{protocol}:geo:target', 0, -1, 'WITHSCORES']
                        saved = left.request(*command)
                    finally:
                        right.close()
                if mode:
                    with server(args.candidate, directory, mode) as port:
                        reopened = Connection(port, protocol)
                        try:
                            record(command, saved, reopened.request(*command), mode + ' reopen', protocol)
                        finally:
                            reopened.close()
    print(json.dumps(dict(observations=total, differences=failed)))
    raise SystemExit(bool(failed))


if __name__ == '__main__':
    main()
