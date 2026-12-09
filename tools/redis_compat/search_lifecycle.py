"""Legacy document mutations and temporary-index lifecycle against the distribution."""
import argparse
from contextlib import ExitStack, closing
import json
from pathlib import Path
from tempfile import TemporaryDirectory
import time

from matrix import reference, settle_reference_index
from streams import server
from wire import Connection


def cases():
    for verb in ['FT.ADD', 'FT.SAFEADD']:
        for options in [[], ['REPLACE'], ['PARTIAL'], ['REPLACE', 'PARTIAL'], ['NOCREATE'],
                        ['REPLACE', 'NOCREATE'], ['REPLACE', 'IF', '@n > 3'],
                        ['REPLACE', 'IF', 'exists(@n)'], ['REPLACE', 'IF', '@missing > 0'],
                        ['REPLACE', 'IF', 'invalid('], ['PAYLOAD', 'abc'],
                        ['LANGUAGE', 'german'], ['LANGUAGE', 'bad'], ['NOSAVE']]:
            yield ['FLUSHALL']
            yield ['FT.CREATE', 'idx', 'PREFIX', 1, 'd:', 'SCHEMA', 't', 'TEXT', 'n', 'NUMERIC']
            for score in ['1', '.5', 'bad', '-1', 'nan']:
                yield [verb, 'idx', 'd:new', score, *options, 'FIELDS', 't', 'hello running', 'n', '4']
                yield ['HGETALL', 'd:new']
                yield ['FT.SEARCH', 'idx', '*', 'NOCONTENT', 'WITHSCORES', 'SCORER', 'DOCSCORE', 'WITHPAYLOADS']
            yield ['HSET', 'd:old', 't', 'old', 'n', '2', 'keep', 'yes']
            yield ['PEXPIREAT', 'd:old', '4102444800000']
            yield [verb, 'idx', 'd:old', '.7', *options, 'FIELDS', 't', 'replacement']
            yield ['HGETALL', 'd:old']
            yield ['PEXPIRETIME', 'd:old']
            yield ['FT.SEARCH', 'idx', '*', 'NOCONTENT', 'WITHSCORES', 'SCORER', 'DOCSCORE', 'WITHPAYLOADS']
        for extra in [[], ['REPLACE'], ['PARTIAL'], ['PAYLOAD'], ['LANGUAGE'], ['IF'],
                      ['FIELDS'], ['FIELDS', 't'], ['FIELDS', 't', 'a', 't', 'b']]:
            yield [verb, 'idx', 'd:args', '1', *extra]
    yield ['FLUSHALL']
    yield ['FT.CREATE', 'idx', 'SCHEMA', 't', 'TEXT', 'n', 'NUMERIC']
    yield ['MULTI']
    yield ['FT.ADD', 'idx', 'd:tx', '.2', 'PAYLOAD', 'tx', 'FIELDS', 't', 'hello', 'n', 2]
    yield ['FT.ADD', 'idx', 'd:tx', '.3', 'REPLACE', 'PARTIAL', 'IF', '@n == 2', 'FIELDS', 'n', 3]
    yield ['FT.SEARCH', 'idx', '*', 'NOCONTENT', 'WITHSCORES', 'SCORER', 'DOCSCORE', 'WITHPAYLOADS']
    yield ['EXEC']
    yield ['EVAL', "return redis.call('FT.ADD','idx','d:lua','.8','FIELDS','t','hello')", 0]
    yield ['FT.SEARCH', 'idx', '*', 'NOCONTENT', 'WITHSCORES', 'SCORER', 'DOCSCORE', 'WITHPAYLOADS']
    yield ['FT.INFO', 'idx']


def contract(command, reply):
    # Hash field order and implementation-specific INFO resource measurements
    # are not part of the document mutation contract; retain the complete raw reply.
    if command[0] == 'HGETALL' and reply[0] in ('*', '%'):
        return sorted(zip(reply[1][::2], reply[1][1::2])) if reply[0] == '*' else sorted(reply[1])
    if command[0] == 'FT.INFO' and reply[0] in ('*', '%'):
        values = reply[1] if reply[0] == '*' else [item for pair in reply[1] for item in pair]
        mapping = {key[1]: value for key, value in zip(values[::2], values[1::2])}
        return {key: mapping.get(key) for key in ['index_name', 'index_definition', 'attributes', 'num_docs']}
    return reply


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--redis-server', required=True)
    parser.add_argument('--modules', required=True, type=Path)
    parser.add_argument('--candidate')
    parser.add_argument('--output', required=True, type=Path)
    args = parser.parse_args()
    total = differences = 0
    with args.output.open('w') as output:
        def record(protocol, mode, command, expected, actual):
            nonlocal total, differences
            same = contract(command, expected) == contract(command, actual)
            total += 1
            differences += not same
            output.write(json.dumps(dict(protocol=protocol, mode=mode, request=command,
                reference=expected, candidate=actual, same=same)) + '\n')
            output.flush()
        for protocol in [2, 3]:
            for mode in ([None, 'sync-group'] if args.candidate else [None]):
                with TemporaryDirectory() as directory, ExitStack() as stack:
                    oracle = stack.enter_context(closing(Connection(stack.enter_context(reference(args, 'distribution')), protocol)))
                    candidate = stack.enter_context(closing(Connection(stack.enter_context(server(args.candidate, Path(directory), mode)), protocol))) if args.candidate else None
                    for command in cases():
                        expected = oracle.request(*command)
                        settle_reference_index(oracle, command, expected)
                        actual = candidate.request(*command) if candidate else expected
                        record(protocol, mode, command, expected, actual)
                    for action in [['PING'], ['HSET', 'd:new', 't', 'hello'], ['HSET', 'd:old', 't', 'world'],
                                   ['FT.INFO', 'idx'], ['FT.SEARCH', 'idx', '*', 'NOCONTENT'], ['FT._LIST']]:
                        for command in [['FLUSHALL'], ['HSET', 'd:old', 't', 'hello'],
                                        ['FT.CREATE', 'idx', 'TEMPORARY', 1, 'PREFIX', 1, 'd:', 'SCHEMA', 't', 'TEXT']]:
                            expected = oracle.request(*command)
                            actual = candidate.request(*command) if candidate else expected
                            record(protocol, mode, command, expected, actual)
                        time.sleep(.7)
                        expected = oracle.request(*action)
                        actual = candidate.request(*action) if candidate else expected
                        record(protocol, mode, action, expected, actual)
                        time.sleep(.6)
                        for command in [['FT._LIST'], ['EXISTS', 'd:old'], ['EXISTS', 'd:new']]:
                            expected = oracle.request(*command)
                            actual = candidate.request(*command) if candidate else expected
                            record(protocol, mode, command, expected, actual)
    print(json.dumps(dict(comparisons=total, differences=differences)))


if __name__ == '__main__':
    main()
