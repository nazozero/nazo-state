"""Numeric arrays, JSON type validation, indexed sorting and current document LOAD."""
import argparse
from contextlib import ExitStack, closing
import json
from pathlib import Path
from tempfile import TemporaryDirectory

from matrix import reference, settle_reference_index
from streams import server
from wire import Connection


def cases():
    for path in ['$.n', '$.n[*]']:
        yield ['FLUSHALL']
        yield ['FT.CREATE', 'i', 'ON', 'JSON', 'PREFIX', 1, 'd:', 'SCHEMA', path, 'AS', 'n', 'NUMERIC',
               'SORTABLE', '$.label', 'AS', 'label', 'TAG', 'SORTABLE']
        values = [[9, 1, 3], [-1, 10], [3, 3, 3], [], [None, 4], 4, None, ['2', 5],
                  [[2], 5], True, '4', [0, -0.0, 2.5], [None], {'x': 5}]
        for i, value in enumerate(values):
            yield ['JSON.SET', f'd:{i:02}', '$', json.dumps({'n': value, 'label': f'{i:02}'})]
        for query in ['*', '@n:[0 2]', '@n:[4 4]', '@n:[3 3]', '@n:[-inf +inf]',
                      '@n:[(1 (9]', '@n:[0 5] @n:[9 10]', '-@n:[0 5]', '@n==3']:
            for suffix in [[], ['SORTBY', 'n', 'ASC', 'WITHSORTKEYS'], ['SORTBY', 'n', 'DESC', 'WITHSORTKEYS']]:
                yield ['FT.SEARCH', 'i', query, 'NOCONTENT', *suffix, 'LIMIT', 0, 100, 'DIALECT', 2]
        for dialect in [1, 2, 3, 4]:
            for query in ['@n:[0 2]', '@n:[4 4]']:
                for suffix in [['RETURN', 1, 'n'], ['SORTBY', 'n', 'ASC', 'RETURN', 1, 'n'],
                               ['RETURN', 3, path, 'AS', 'selected']]:
                    yield ['FT.SEARCH', 'i', query, *suffix, 'DIALECT', dialect]
                yield ['FT.AGGREGATE', 'i', query, 'LOAD', 2, '@n', '@__key',
                       'SORTBY', 2, '@n', 'ASC', 'DIALECT', dialect]
                yield ['FT.AGGREGATE', 'i', query, 'LOAD', 2, '@n', '@__key',
                       'GROUPBY', 1, '@n', 'REDUCE', 'COUNT', 0, 'DIALECT', dialect]
        yield ['JSON.SET', 'd:00', '$.n', '[8,6]']
        yield ['FT.SEARCH', 'i', '@n:[1 1]', 'NOCONTENT', 'DIALECT', 2]
        yield ['FT.SEARCH', 'i', '@n:[6 6]', 'NOCONTENT', 'DIALECT', 2]
        yield ['COPY', 'd:00', 'd:copy']
        yield ['FT.SEARCH', 'i', '@n:[6 6]', 'NOCONTENT', 'DIALECT', 2]
        yield ['DEL', 'd:00']
        yield ['FT.SEARCH', 'i', '@n:[6 6]', 'NOCONTENT', 'DIALECT', 2]
        yield ['JSON.SET', 'd:copy', '$.n', '[null,"bad"]']
        yield ['FT.SEARCH', 'i', '@n:[6 6]', 'NOCONTENT', 'DIALECT', 2]
    yield ['FLUSHALL']
    yield ['FT.CREATE', 'i', 'SCHEMA', 'n', 'NUMERIC', 'SORTABLE']
    for key, value in [('a', '9'), ('b', '1'), ('c', '-inf'), ('d', '+inf'), ('e', 'nan'),
                       ('f', ' 4'), ('g', '4 '), ('h', '0x1p+2'), ('i', '')]:
        yield ['HSET', key, 'n', value]
    for query in ['*', '@n:[-inf +inf]', '@n:[4 4]']:
        yield ['FT.SEARCH', 'i', query, 'SORTBY', 'n', 'ASC', 'WITHSORTKEYS', 'NOCONTENT']


def main(cases_factory=cases):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--redis-server', required=True)
    parser.add_argument('--modules', required=True, type=Path)
    parser.add_argument('--candidate')
    parser.add_argument('--output', required=True, type=Path)
    args = parser.parse_args()
    total = differences = 0
    with args.output.open('w') as output:
        for protocol in [2, 3]:
            for mode in ([None, 'sync-group'] if args.candidate else [None]):
                with TemporaryDirectory() as directory, ExitStack() as stack:
                    oracle = stack.enter_context(closing(Connection(stack.enter_context(reference(args, 'distribution')), protocol)))
                    candidate = stack.enter_context(closing(Connection(stack.enter_context(server(args.candidate, Path(directory), mode)), protocol))) if args.candidate else None
                    for command in cases_factory():
                        expected = oracle.request(*command)
                        settle_reference_index(oracle, command, expected)
                        actual = candidate.request(*command) if candidate else expected
                        total += 1
                        differences += actual != expected
                        output.write(json.dumps(dict(protocol=protocol, mode=mode or 'memory', request=command,
                                                     reference=expected, candidate=actual, equal=actual == expected)) + '\n')
                        output.flush()
    print(json.dumps(dict(observations=total, differences=differences)), flush=True)
    if differences:
        raise SystemExit(1)


if __name__ == '__main__':
    main()
