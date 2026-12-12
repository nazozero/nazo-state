"""EXPLAIN plans and measured PROFILE contracts, retaining all raw wire replies.

Plan text is exact for shared logical operators. Vector plans describe the
actual engine. PROFILE result rows are exact; its topology, counters and timing
are checked as actual engine diagnostics, never normalized into an exact pass.
"""
import argparse
from contextlib import ExitStack, closing
import json
import math
from pathlib import Path
import struct
from tempfile import TemporaryDirectory

from hybrid_cases import _map, _text, normalize
from matrix import reference, settle_reference_index
from streams import server
from wire import Connection


def cases():
    yield 'exact', ['FLUSHALL']
    yield 'exact', ['FT.CREATE', 'i', 'PREFIX', 1, 'd:', 'SCHEMA', 't', 'TEXT',
                    'n', 'NUMERIC', 'SORTABLE', 'tag', 'TAG', 'v', 'VECTOR', 'FLAT',
                    6, 'TYPE', 'FLOAT32', 'DIM', 2, 'DISTANCE_METRIC', 'L2']
    for n, text in enumerate(('hello world', 'hello', 'world', 'running runners', 'other')):
        yield 'exact', ['HSET', f'd:{n}', 't', text, 'n', n, 'tag', 'odd' if n % 2 else 'even',
                        'v', struct.pack('<2f', n, 0)]
    for name in ('FT.EXPLAIN', 'FT.EXPLAINCLI'):
        for expression in ('*', '', 'hello', 'hello world', 'hello|world', '-world', '~world',
                           '"hello world"', 'hel*', '*ell*', '*llo', '%hello%',
                           '@t:(hello|world) @n:[0 3]', '@tag:{even|odd}',
                           '(hello world)|(@n:[0 3])', 'the', '@missing:hello', 'hello|'):
            yield 'exact', [name, 'i', expression, 'DIALECT', 2]
        for expression, flags in [('hello', ['VERBATIM']), ('hello', ['INFIELDS', 1, 't']),
                                  ('@t:$q', ['PARAMS', 2, 'q', 'hello']),
                                  ('hello', ['DIALECT', 0]), ('hello', ['NOSTEM'])]:
            yield 'exact', [name, 'i', expression, *flags]
        yield 'exact', [name, 'absent', '*']
        yield 'vector-plan', [name, 'i', '*=>[KNN 2 @v $q AS distance]', 'PARAMS', 2,
                              'q', struct.pack('<2f', 0, 0), 'DIALECT', 2]
    for kind, queries in [
        ('SEARCH', [['*'], ['hello', 'NOCONTENT'], ['absent'], ['hello', 'WITHSCORES'],
                    ['*', 'SORTBY', 'n', 'DESC', 'LIMIT', 1, 2],
                    ['@t:$q', 'PARAMS', 2, 'q', 'hello', 'DIALECT', 2],
                    ['hello|', 'DIALECT', 2], ['*', 'DIALECT', 0]]),
        ('AGGREGATE', [['*', 'LOAD', 1, '@t'], ['absent'],
                      ['*', 'LOAD', 1, '@n', 'GROUPBY', 0, 'REDUCE', 'SUM', 1, '@n', 'AS', 'sum'],
                      ['*', 'SORTBY', 2, '@n', 'DESC', 'LIMIT', 1, 2],
                      ['*', 'WITHCURSOR', 'COUNT', 1]]),
        ('HYBRID', [['SEARCH', 'hello', 'VSIM', '@v', '$vec', 'PARAMS', 2, 'vec', struct.pack('<2f', 0, 0)],
                    ['SEARCH', 'absent', 'VSIM', '@v', '$vec', 'LIMIT', 0, 0,
                     'PARAMS', 2, 'vec', struct.pack('<2f', 0, 0)]])]:
        for limited in ([], ['LIMITED']):
            for query in queries:
                yield 'profile', ['FT.PROFILE', 'i', kind, *limited, 'QUERY', *query]
    for suffix in (['BOGUS', 'QUERY', '*'], ['SEARCH', 'BOGUS', '*'],
                   ['SEARCH', 'LIMITED', 'BOGUS', '*']):
        yield 'exact', ['FT.PROFILE', 'i', *suffix]
    yield 'exact', ['FT.PROFILE', 'absent', 'SEARCH', 'QUERY', '*']


def mapped(reply):
    pairs = _map(reply)[1]
    result = {_text(key): value for key, value in pairs}
    if len(result) != len(pairs):
        raise ValueError('duplicate diagnostic key')
    return result


def duration(reply):
    if reply[0] not in (',', '$'):
        raise ValueError('mistyped duration')
    number = float(reply[1] if reply[0] == ',' else bytes.fromhex(reply[1]))
    if not math.isfinite(number) or number < 0:
        raise ValueError('invalid duration')
    return number


def profile_parts(reply, hybrid=False):
    if hybrid:
        if reply[0] == "%":
            values = mapped(reply)
            return ["%", [pair for pair in reply[1] if _text(pair[0]) != "Profile"]], values["Profile"]
        if reply[0] == "*" and len(reply[1]) == 9:
            return ["*", reply[1][:-1]], reply[1][-1]
        raise ValueError("hybrid profile envelope")
    if reply[0] == '%':
        values = mapped(reply)
        if set(values) != {'Results', 'Profile'}:
            raise ValueError('profile top-level fields')
        return values['Results'], values['Profile']
    if reply[0] != '*' or len(reply[1]) != 2:
        raise ValueError('profile response envelope')
    return reply[1]


def search_rows(reply, command):
    # A returned hash is a field/value mapping. Keep row order, field values,
    # duplicates, score bytes and all aggregate types; only map order varies.
    if reply[0] == '%' or 'NOCONTENT' in command:
        return reply
    scored = 'WITHSCORES' in command
    result = list(reply[1])
    stride = 2 + scored
    for at in range(stride, len(result), stride):
        tag, fields = result[at]
        if tag != '*' or len(fields) % 2:
            raise ValueError('search field mapping')
        pairs = sorted(zip(fields[::2], fields[1::2]), key=repr)
        result[at] = [tag, [item for pair in pairs for item in pair]]
    return [reply[0], result]


def contract(label, command, expected, actual):
    if expected[0] in ('-', '!') or actual[0] in ('-', '!'):
        return expected == actual
    if label == 'exact':
        return expected == actual
    try:
        if label == 'vector-plan':
            if actual[0] != expected[0]:
                return False
            text = _text(actual) if actual[0] == '$' else '\n'.join(_text(line) for line in actual[1])
            return 'VECTOR' in text and '@v' in text and 'distance' in text
        hybrid = command[2] == 'HYBRID'
        wanted, reference_profile = profile_parts(expected, hybrid)
        obtained, candidate_profile = profile_parts(actual, hybrid)
        if command[2] == 'HYBRID':
            if normalize(wanted) != normalize(obtained):
                return False
        elif command[2] == 'SEARCH':
            if search_rows(wanted, command) != search_rows(obtained, command):
                return False
        elif wanted != obtained:
            return False
        profile = mapped(candidate_profile)
        if set(profile) != {'Shards', 'Coordinator'} or profile['Shards'][0] != '*':
            return False
        if not profile['Shards'][1]:
            return False
        sections = list(profile['Shards'][1])
        if hybrid:
            children = []
            for raw in sections:
                shard = mapped(raw)
                if set(shard) != {'SEARCH', 'VSIM'}:
                    return False
                children.extend(shard.values())
            sections = children + [profile['Coordinator']]
        elif mapped(profile['Coordinator']):
            return False
        for raw in sections:
            shard = mapped(raw)
            total, parsing = duration(shard['Total profile time']), duration(shard['Parsing time'])
            if parsing > total + 1e-9 or shard['Warning'][0] != '*':
                return False
            iterator = mapped(shard['Iterators profile'])
            duration(iterator['Time'])
            reads = iterator['Number of reading operations']
            if reads[0] != ':' or int(reads[1]) < 0 or not _text(iterator['Type']):
                return False
            stages = shard['Result processors profile']
            if stages[0] != '*' or not stages[1]:
                return False
            elapsed = 0
            for raw_stage in stages[1]:
                stage = mapped(raw_stage)
                if not _text(stage['Type']):
                    return False
                elapsed += duration(stage['Time'])
                count = stage['Results processed']
                if count[0] != ':' or int(count[1]) < 0:
                    return False
            if elapsed > total + 1e-9:
                return False
        return True
    except (KeyError, ValueError, TypeError, IndexError, UnicodeError):
        return False


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--redis-server', required=True)
    parser.add_argument('--modules', required=True, type=Path)
    parser.add_argument('--candidate')
    parser.add_argument('--output', required=True, type=Path)
    args = parser.parse_args()
    total = failures = raw_differences = 0
    with args.output.open('w') as output:
        for protocol in (2, 3):
            for mode in ((None, 'sync-group') if args.candidate else (None,)):
                with TemporaryDirectory() as directory, ExitStack() as stack:
                    oracle = stack.enter_context(closing(Connection(stack.enter_context(reference(args, 'distribution')), protocol)))
                    candidate = None if not args.candidate else stack.enter_context(closing(Connection(
                        stack.enter_context(server(args.candidate, Path(directory), mode)), protocol)))
                    for label, command in cases():
                        expected = oracle.request(*command)
                        settle_reference_index(oracle, command, expected)
                        actual = candidate.request(*command) if candidate else expected
                        valid = contract(label, command, expected, actual)
                        total += 1
                        failures += not valid
                        raw_differences += expected != actual
                        output.write(json.dumps(dict(protocol=protocol, mode=mode or 'memory', contract=label,
                            request_hex=[(value if isinstance(value, bytes) else str(value).encode()).hex() for value in command],
                            reference=expected, candidate=actual, valid=valid, exact=expected == actual)) + '\n')
                    output.flush()
    print(json.dumps(dict(observations=total, contract_failures=failures,
                          raw_differences=raw_differences)), flush=True)
    raise SystemExit(bool(failures))


if __name__ == '__main__':
    main()
