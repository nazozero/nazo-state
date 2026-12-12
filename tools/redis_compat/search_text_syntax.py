"""Actual text-query matching, field scope, expansion and phrase semantics."""
import argparse
from contextlib import ExitStack, closing
import json
from pathlib import Path
from tempfile import TemporaryDirectory

from matrix import reference, settle_reference_index
from streams import server
from wire import Connection


def cases():
    yield ['FLUSHALL']
    yield ['FT.CREATE', 'i', 'PREFIX', 1, 'd:', 'SCHEMA', 't', 'TEXT', 'u', 'TEXT',
           'literal', 'TEXT', 'NOSTEM', 'n', 'NUMERIC', 'SORTABLE', 'tag', 'TAG']
    rows = [
        ('hello world', 'cat', 'hello,world'),
        ('hello brave world', 'cats', 'hello world'),
        ('world hello', 'running', 'x'),
        ('hello the world', 'runner', 'x'),
        ('helloworld', 'cat', 'x'),
        ('hallo worlds', 'hello world', 'foo-bar'),
        ('running runners', 'hello', 'foo bar'),
        ('foo-bar foo_bar', 'world', 'foo\\,bar'),
        ('hello\\-world', 'hello', 'HELLO'),
        ('hello world hello world', 'the cat', 'x'),
        ('yellow word', '', 'x'),
        ('café mañana', '中文字符', 'x'),
    ]
    for n, (text, other, tag) in enumerate(rows):
        yield ['HSET', f'd:{n}', 't', text, 'u', other, 'literal', text, 'n', n, 'tag', tag]
    queries = [
        '', 'the', '*', 'hello', 'hello world', 'hello|world', '(hello|world) cat',
        'hello -world', '-world', '~world', 'hello ~world', '-(hello|world)',
        '"hello world"', '"world hello"', '"hello the world"', '"the hello"',
        '"running runners"', '"hello"', '"the"',
        '@t:"hello world"', '@u:"hello world"', '@t:(hello world)',
        '@t:hello world', '@t|u:hello', '@t|u:(hello world)', '@missing:hello',
        'hel*', '*llo', '*ell*', 'h*', 'w\'he?lo*\'', '@t:w\'he*ld\'',
        '%hello%', '%%hello%%', '%%%hello%%%', '@t:%hello%',
        'foo_bar', r'hello\-world', '@tag:{hello world}', r'@tag:{foo\-bar}',
        r'@tag:{foo\,bar}', '@tag:{hello|x}', '@tag:{hel*}',
        'café', '中文字符', 'hello|', '|hello', '"hello world', '%%%%hello%%%%',
    ]
    for dialect in (1, 2, 3, 4):
        for query in queries:
            yield ['FT.SEARCH', 'i', query, 'NOCONTENT', 'SORTBY', 'n', 'ASC', 'LIMIT', 0, 100,
                   'DIALECT', dialect]
    for query, flags in [
        ('running', ['VERBATIM']), ('running', []), ('hello world', ['SLOP', 0]),
        ('hello world', ['SLOP', 1]), ('hello world', ['SLOP', 1, 'INORDER']),
        ('"hello world"', ['SLOP', 1]), ('hello', ['INFIELDS', 1, 'u']),
        ('hello', ['INFIELDS', 2, 't', 'u']), ('the', ['NOSTOPWORDS']),
        ('hello', ['INKEYS', 2, 'd:0', 'd:2']),
        ('@t:$term', ['PARAMS', 2, 'term', 'hello']),
        ('@t:$term', ['PARAMS', 2, 'term', 'hello world']),
        ('@tag:{$tag}', ['PARAMS', 2, 'tag', 'hello world']),
        ('@n:[$lo $hi]', ['PARAMS', 4, 'lo', 2, 'hi', 4]),
    ]:
        yield ['FT.SEARCH', 'i', query, *flags, 'NOCONTENT', 'SORTBY', 'n', 'ASC', 'DIALECT', 2]
    for query in ('hello ~world', '~world', 'hello -world', '"hello world"', '%hello%', 'hel*'):
        yield ['FT.SEARCH', 'i', query, 'WITHSCORES', 'NOCONTENT', 'DIALECT', 2]
    yield ['JSON.SET', 'j:1', '$', '{"t":["hello", "world", "hello world"]}']
    yield ['JSON.SET', 'j:2', '$', '{"t":["hello", "world"]}']
    yield ['FT.CREATE', 'j', 'ON', 'JSON', 'PREFIX', 1, 'j:', 'SCHEMA', '$.t[*]', 'AS', 't', 'TEXT']
    for query in ('hello', 'hello world', '"hello world"', '@t:"hello world"'):
        yield ['FT.SEARCH', 'j', query, 'NOCONTENT', 'DIALECT', 2]

    # Global term frequencies, integer field weights, branch admission and
    # refreshes must agree even when more than one TEXT field holds a word.
    yield ['FT.CREATE', 'weighted', 'PREFIX', 1, 'w:', 'SCHEMA',
           't', 'TEXT', 'WEIGHT', 2, 'u', 'TEXT', 'WEIGHT', 7, 'plain', 'TEXT', 'NOSTEM']
    for key, text, other in [('a', 'hello world', 'hello hello'),
                              ('b', 'hello', 'running worlds'),
                              ('c', 'world', 'hello'), ('d', 'running', 'world world'),
                              ('e', 'other', 'other')]:
        yield ['HSET', 'w:' + key, 't', text, 'u', other, 'plain', text]
    weighted_queries = ['hello', '@t:hello', '@u:hello', 'hello hello', 'hello|world',
                        '~(hello world)', '(hello world)|running', '"hello world"|running',
                        'hello ~(world running)', '-(hello world)|running', 'hel*', '%hello%']
    for query in weighted_queries:
        yield ['FT.SEARCH', 'weighted', query, 'WITHSCORES', 'NOCONTENT', 'DIALECT', 2]
    yield ['DEL', 'w:c']
    yield ['HSET', 'w:a', 't', 'absent', 'u', 'running']
    for query in weighted_queries[:5]:
        # BM25's reference DF changes when its background collector removes
        # old versions. search_gc_scoring.py separately records that transition.
        yield ['FT.SEARCH', 'weighted', query, 'SCORER', 'DOCSCORE',
               'WITHSCORES', 'NOCONTENT', 'DIALECT', 2]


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
                    oracle = stack.enter_context(closing(Connection(stack.enter_context(
                        reference(args, 'distribution')), protocol)))
                    candidate = None if not args.candidate else stack.enter_context(closing(Connection(
                        stack.enter_context(server(args.candidate, Path(directory), mode)), protocol)))
                    for command in cases():
                        expected = oracle.request(*command)
                        settle_reference_index(oracle, command, expected)
                        actual = candidate.request(*command) if candidate else expected
                        equal = expected == actual
                        total += 1
                        differences += not equal
                        output.write(json.dumps(dict(protocol=protocol, mode=mode or 'memory',
                            request=command, reference=expected, candidate=actual, equal=equal)) + '\n')
                    output.flush()
    print(json.dumps(dict(observations=total, differences=differences)), flush=True)
    raise SystemExit(bool(differences))


if __name__ == '__main__':
    main()
