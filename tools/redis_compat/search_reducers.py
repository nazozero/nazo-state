"""Aggregation reducers, composite replies, chained groups and argument errors.

TOLIST is a set of distinct values: its unspecified iteration order is the only
normalization. RANDOM_SAMPLE cases here retain the entire population, so their
order is deterministic. Smaller samples require separate population checks.
"""
import argparse
from contextlib import ExitStack, closing
import json
from pathlib import Path
from tempfile import TemporaryDirectory

from matrix import reference, settle_reference_index
from streams import server
from wire import Connection


def cases(protocol):
    yield 'setup', ['FLUSHALL']
    yield 'setup', ['FT.CREATE', 'i', 'SCHEMA', 'n', 'NUMERIC', 'SORTABLE',
                    't', 'TEXT', 'g', 'TAG', 'unused', 'TEXT']
    for name, n, text, group in [('a', 1, 'one', 'x'), ('b', 3, 'three', 'x'),
                                 ('c', 3, 'three', 'y'), ('d', -4, 'minus', 'y'),
                                 ('e', 2.5, 'decimal', 'y')]:
        yield 'setup', ['HSET', name, 'n', n, 't', text, 'g', group]
    yield 'setup', ['HSET', 'missing', 'g', 'x']
    arguments = [
        ('COUNT', []), ('SUM', ['@n']), ('MIN', ['@n']), ('MAX', ['@n']),
        ('AVG', ['@n']), ('STDDEV', ['@n']), ('COUNT_DISTINCT', ['@n']),
        ('COUNT_DISTINCTISH', ['@n']), ('COUNT_DISTINCTISH', ['@t']),
        ('HLL', ['@n']), ('HLL', ['@t']), ('HLL_SUM', ['@t']),
        ('TOLIST', ['@n']), ('TOLIST', ['@t']), ('TOLIST', ['@unused']),
        ('FIRST_VALUE', ['@t']), ('FIRST_VALUE', ['@t', 'BY', '@n']),
        ('FIRST_VALUE', ['@t', 'BY', '@n', 'DESC']),
        ('FIRST_VALUE', ['@unused', 'BY', '@n', 'ASC']),
        *[('QUANTILE', ['@n', fraction]) for fraction in (0, 0.1, 0.25, 0.5, 0.75, 1)],
        ('QUANTILE', ['@unused', 0.5]), ('QUANTILE', ['@n', 0.5, 1]),
        ('RANDOM_SAMPLE', ['@t', 20]), ('RANDOM_SAMPLE', ['@t', 0]),
        ('COLLECT', ['FIELDS', 2, '@n', '@t']),
        ('COLLECT', ['FIELDS', 1, '@t', 'DISTINCT']),
        ('COLLECT', ['FIELDS', 1, '@t', 'SORTBY', 2, '@n', 'DESC', 'LIMIT', 1, 3]),
        ('COLLECT', ['FIELDS', '*']),
    ]
    for op, args in arguments:
        for group in ([], ['@g']):
            yield op, ['FT.AGGREGATE', 'i', '*', 'LOAD', 3, '@g', '@n', '@t',
                       'GROUPBY', len(group), *group, 'REDUCE', op, len(args), *args,
                       'AS', 'r', *(['SORTBY', 2, '@g', 'ASC'] if group else [])]
    for op, args in arguments:
        yield op + ' empty', ['FT.AGGREGATE', 'i', '@t:notpresent', 'GROUPBY', 0,
                             'REDUCE', op, len(args), *args, 'AS', 'r']
    yield 'HLL merge', ['FT.AGGREGATE', 'i', '*', 'GROUPBY', 1, '@g',
                       'REDUCE', 'HLL', 1, '@n', 'AS', 'h', 'GROUPBY', 0,
                       'REDUCE', 'HLL_SUM', 1, '@h', 'AS', 'r']
    for op, args in arguments:
        if op in ('RANDOM_SAMPLE', 'TOLIST', 'HLL', 'COLLECT'):
            continue
        yield 'generated alias', ['FT.AGGREGATE', 'i', '*', 'GROUPBY', 0,
                                   'REDUCE', op, len(args), *args]
    for op, args in [
        ('COUNT', ['@n']), ('SUM', []), ('SUM', ['n']), ('SUM', ['@n', 'extra']),
        ('BOGUS', ['@n']), ('FIRST_VALUE', ['@t', 'BY']),
        ('FIRST_VALUE', ['@t', 'BY', '@n', 'wrong']),
        ('QUANTILE', ['@n']), ('QUANTILE', ['@n', -0.1]),
        ('QUANTILE', ['@n', 1.1]), ('QUANTILE', ['@n', 'nan']),
        ('QUANTILE', ['@n', 0.5, 0]), ('QUANTILE', ['@n', 0.5, 1001]),
        ('RANDOM_SAMPLE', ['@t']), ('RANDOM_SAMPLE', ['@t', -1]),
        ('RANDOM_SAMPLE', ['@t', 1001]), ('COLLECT', []),
        ('COLLECT', ['FIELDS']), ('COLLECT', ['FIELDS', 0]),
        ('COLLECT', ['FIELDS', 1, '@missing']),
    ]:
        yield 'argument admission', ['FT.AGGREGATE', 'i', '*', 'GROUPBY', 0,
                                     'REDUCE', op, len(args), *args, 'AS', 'r']

    for key in ('@t', '@unused'):
        for op in ('SUM', 'MIN', 'MAX', 'AVG', 'STDDEV', 'COUNT_DISTINCT', 'COUNT_DISTINCTISH'):
            yield 'non-numeric reduction', ['FT.AGGREGATE', 'i', '*', 'GROUPBY', 0,
                'REDUCE', op, 1, key, 'AS', 'r']
    for expression in ('NULL', '0/0', '1/0', '-1/0', '0'):
        for op in ('SUM', 'MIN', 'MAX', 'AVG', 'STDDEV', 'COUNT_DISTINCT',
                   'COUNT_DISTINCTISH', 'TOLIST', 'FIRST_VALUE', 'HLL'):
            yield op, ['FT.AGGREGATE', 'i', '*', 'APPLY', expression, 'AS', 'v',
                'GROUPBY', 0, 'REDUCE', op, 1, '@v', 'AS', 'r']
    for function in ('to_str(@r)', "format('<%s>',@r)", 'to_number(@r)',
                     'strlen(@r)', 'lower(@r)', 'case(@r,1,0)'):
        yield 'composite expression', ['FT.AGGREGATE', 'i', '*', 'GROUPBY', 0,
            'REDUCE', 'RANDOM_SAMPLE', 2, '@t', 20, 'AS', 'r', 'APPLY', function, 'AS', 's']
    for op, args in [('SUM', ['@r']), ('MIN', ['@r']), ('MAX', ['@r']), ('AVG', ['@r']),
                     ('STDDEV', ['@r']), ('TOLIST', ['@r']), ('COUNT_DISTINCT', ['@r']),
                     ('COUNT_DISTINCTISH', ['@r']), ('HLL', ['@r']),
                     ('QUANTILE', ['@r', 0.5]), ('FIRST_VALUE', ['@r']),
                     ('RANDOM_SAMPLE', ['@r', 20]), ('COLLECT', ['FIELDS', 1, '@r'])]:
        yield op, ['FT.AGGREGATE', 'i', '*', 'GROUPBY', 1, '@g',
            'REDUCE', 'RANDOM_SAMPLE', 2, '@n', 20, 'AS', 'r', 'SORTBY', 2, '@g', 'ASC',
            'GROUPBY', 0, 'REDUCE', op, len(args), *args, 'AS', 'r']
    for before in (['GROUPBY', 1, '@unused'],
                   ['GROUPBY', 0, 'REDUCE', 'FIRST_VALUE', 1, '@unused', 'AS', 'unused']):
        for op in ('COUNT_DISTINCT', 'COUNT_DISTINCTISH', 'TOLIST', 'HLL'):
            yield op, ['FT.AGGREGATE', 'i', '*', *before, 'GROUPBY', 0,
                'REDUCE', op, 1, '@unused', 'AS', 'r']
    for args in [
        ['FIELDS', -1], ['FIELDS', 1026], ['FIELDS', 'bad'], ['FIELDS', 2, '@n'],
        ['FIELDS', 1, 'n'], ['FIELDS', 1, '@n', 'FIELDS', 1, '@t'],
        ['FIELDS', 1, '@n', 'BOGUS'], ['FIELDS', 1, '@n', 'DISTINCT', 'DISTINCT'],
        ['FIELDS', 1, '@n', 'SORTBY'], ['FIELDS', 1, '@n', 'SORTBY', 0],
        ['FIELDS', 1, '@n', 'SORTBY', 65], ['FIELDS', 1, '@n', 'SORTBY', 2, '@n'],
        ['FIELDS', 1, '@n', 'SORTBY', 1, 'n'], ['FIELDS', 1, '@n', 'LIMIT'],
        ['FIELDS', 1, '@n', 'LIMIT', 1], ['FIELDS', 1, '@n', 'LIMIT', -1, 2],
        ['FIELDS', 1, '@n', 'LIMIT', 0, 0], ['FIELDS', 1, '@n', 'LIMIT', 'bad', 1],
    ]:
        yield 'COLLECT admission', ['FT.AGGREGATE', 'i', '*', 'GROUPBY', 0,
            'REDUCE', 'COLLECT', len(args), *args, 'AS', 'r']
    yield 'setup', ['FLUSHALL']
    yield 'setup', ['FT.CREATE', 'i', 'SCHEMA', 'n', 'NUMERIC', 'SORTABLE', 't', 'TAG']
    for index in range(1107):
        number = ((index * 613) % 1107) - 500
        yield 'setup', ['HSET', 'q:' + str(index), 'n', number, 't', str(number)]
    for resolution in (1, 32, 500, 1000):
        for fraction in (0, 0.01, 0.1, 0.5, 0.9, 0.99, 1):
            yield 'quantile summary', ['FT.AGGREGATE', 'i', '*', 'GROUPBY', 0,
                'REDUCE', 'QUANTILE', 3, '@n', fraction, resolution, 'AS', 'r']
    for op in ('HLL', 'COUNT_DISTINCTISH', 'COUNT_DISTINCT'):
        for key in ('@n', '@t'):
            yield 'cardinality', ['FT.AGGREGATE', 'i', '*', 'GROUPBY', 0,
                'REDUCE', op, 1, key, 'AS', 'r']


def canonical(label, reply):
    if label != 'TOLIST':
        return reply
    result = json.loads(json.dumps(reply))
    def visit(value):
        if not isinstance(value, list):
            return
        if len(value) == 2 and value[0] == '*':
            entries = value[1]
            if isinstance(entries, list):
                for index in range(len(entries) - 1):
                    if entries[index] == ['$', '72'] and entries[index + 1][0] == '*':
                        entries[index + 1][1].sort(key=repr)
        if len(value) == 2 and value[0] == '%':
            for key, child in value[1]:
                if key == ['$', '72'] and child[0] == '*':
                    child[1].sort(key=repr)
        for child in value:
            visit(child)
    visit(result)
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--redis-server', required=True)
    parser.add_argument('--modules', required=True, type=Path)
    parser.add_argument('--candidate')
    parser.add_argument('--output', required=True, type=Path)
    args = parser.parse_args()
    total = differences = 0
    with args.output.open('w') as output:
        for protocol in (2, 3):
            for mode in ((None, 'sync-group') if args.candidate else (None,)):
                with TemporaryDirectory() as directory, ExitStack() as stack:
                    oracle = stack.enter_context(closing(Connection(stack.enter_context(reference(args, 'distribution')), protocol)))
                    candidate = None if not args.candidate else stack.enter_context(closing(Connection(
                        stack.enter_context(server(args.candidate, Path(directory), mode)), protocol)))
                    for label, command in cases(protocol):
                        expected = oracle.request(*command)
                        settle_reference_index(oracle, command, expected)
                        actual = candidate.request(*command) if candidate else expected
                        equal = canonical(label, expected) == canonical(label, actual)
                        total += 1
                        differences += not equal
                        output.write(json.dumps(dict(protocol=protocol, mode=mode or 'memory',
                            case=label, request=command, reference=expected, candidate=actual,
                            equal=equal)) + '\n')
                    output.flush()
    print(json.dumps(dict(observations=total, differences=differences)), flush=True)
    raise SystemExit(bool(differences))


if __name__ == '__main__':
    main()
