"""Document admission, schema metadata and explicit missing/empty search values."""
import argparse
from contextlib import ExitStack, closing
import json
from pathlib import Path
from tempfile import TemporaryDirectory

from matrix import reference, settle_reference_index
from streams import server
from wire import Connection


def cases():
    options = [[], ['SCORE', '0.4'], ['SCORE', '-1'], ['SCORE', '2'], ['SCORE', 'nan'],
               ['SCORE', 'bad'], ['LANGUAGE', 'german'], ['LANGUAGE', 'bad'],
               ['SCORE_FIELD', 'score'], ['LANGUAGE_FIELD', 'lang'], ['PAYLOAD_FIELD', 'data'],
               ['FILTER', '@n > 2'], ['FILTER', 'exists(@n) && @n > 2'],
               ['FILTER', 'startswith(@__key, "d:")'], ['FILTER', 'invalid('],
               ['NOOFFSETS'], ['NOFIELDS'], ['NOFREQS'], ['NOHL'], ['NOSCOREIDX'],
               ['MAXTEXTFIELDS'], ['MAXTEXTFIELDS', 'NOFIELDS'], ['SKIPINITIALSCAN'],
               ['TEMPORARY', '-2'], ['TEMPORARY', 'bad'], ['ASYNC'], ['UNKNOWN']]
    for option in options:
        yield ['FLUSHALL']
        yield ['HSET', 'd:old', 't', 'hello world', 'n', 5, 'score', '.7', 'data', 'old']
        yield ['FT.CREATE', 'idx', *option, 'SCHEMA', 't', 'TEXT', 'n', 'NUMERIC']
        yield ['FT.SEARCH', 'idx', '*', 'NOCONTENT', 'WITHSCORES', 'SCORER', 'DOCSCORE']
        yield ['HSET', 'd:new', 't', 'hello world', 'n', 1, 'score', '.2', 'data', 'new']
        yield ['FT.SEARCH', 'idx', 'hello', 'NOCONTENT', 'WITHSCORES', 'SCORER', 'DOCSCORE']
        yield ['HSET', 'd:new', 'n', 4]
        yield ['FT.SEARCH', 'idx', '*', 'NOCONTENT', 'WITHSCORES', 'SCORER', 'DOCSCORE']
    for source in ['HASH', 'JSON']:
        yield ['FLUSHALL']
        prefix = '$.' if source == 'JSON' else ''
        yield ['FT.CREATE', 'idx', 'ON', source, 'SCORE', '.4', 'SCORE_FIELD', prefix + 'score',
               'LANGUAGE_FIELD', prefix + 'lang', 'PAYLOAD_FIELD', 'data',
               'SCHEMA', prefix + 't', 'AS', 't', 'TEXT', prefix + 'n', 'AS', 'n', 'NUMERIC', 'SORTABLE']
        for i, score in enumerate([None, '.8', '-1', '1.1', 'nan', 'bad', 0, .25]):
            data = dict(t='hello running', n=i, data='abc')
            if score is not None:
                data['score'] = score
            if source == 'JSON':
                yield ['JSON.SET', f'd:{i}', '$', json.dumps(data)]
            else:
                yield ['HSET', f'd:{i}', *[item for pair in data.items() for item in pair]]
        for scorer in ['DOCSCORE', 'BM25STD', 'BM25', 'TFIDF', 'TFIDF.DOCNORM', 'DISMAX', 'HAMMING']:
            yield ['FT.SEARCH', 'idx', 'hello', 'NOCONTENT', 'WITHSCORES', 'SCORER', scorer]
        for suffix in [['WITHPAYLOADS'], ['WITHPAYLOADS', 'WITHSCORES'],
                       ['SORTBY', 'n', 'ASC', 'WITHSORTKEYS'], ['EXPLAINSCORE', 'WITHSCORES']]:
            yield ['FT.SEARCH', 'idx', '*', 'NOCONTENT', *suffix]
        for language in ['english', 'german', 'bad', '']:
            if source == 'JSON':
                yield ['JSON.SET', 'd:0', '$.lang', json.dumps(language)]
            else:
                yield ['HSET', 'd:0', 'lang', language]
            yield ['FT.SEARCH', 'idx', '*', 'NOCONTENT', 'SCORER', 'DOCSCORE', 'WITHSCORES']
    for source in ['HASH', 'JSON']:
        for kind in ['TEXT', 'TAG', 'NUMERIC']:
            yield ['FLUSHALL']
            path = '$.v' if source == 'JSON' else 'v'
            opts = ['INDEXMISSING'] + (['INDEXEMPTY'] if kind != 'NUMERIC' else [])
            yield ['FT.CREATE', 'idx', 'ON', source, 'SCHEMA', path, 'AS', 'v', kind, *opts]
            values = ['', ' ', ',', 'hello', None, [], [''], ['', 'hello'], [None], 0, False, {}]
            for i, value in enumerate(values):
                if source == 'JSON':
                    yield ['JSON.SET', f'd:{i:02}', '$', json.dumps(dict(v=value))]
                elif isinstance(value, str):
                    yield ['HSET', f'd:{i:02}', 'v', value]
            yield ['JSON.SET', 'd:missing', '$', '{}'] if source == 'JSON' else ['HSET', 'd:missing', 'other', 1]
            for query in ['*', 'ismissing(@v)', '@v:""', '@v:{""}', '-ismissing(@v)']:
                for dialect in [1, 2, 3, 4]:
                    yield ['FT.SEARCH', 'idx', query, 'NOCONTENT', 'LIMIT', 0, 100, 'DIALECT', dialect]
            if source == 'JSON':
                yield ['JSON.DEL', 'd:00', '$.v']
            else:
                yield ['HSET', 'd:00', 'keep', 1]
                yield ['HDEL', 'd:00', 'v']
            yield ['FT.SEARCH', 'idx', 'ismissing(@v)', 'NOCONTENT', 'DIALECT', 2]
    for flags in [[], ['NOOFFSETS'], ['NOFREQS'], ['NOFIELDS']]:
        yield ['FLUSHALL']
        yield ['FT.CREATE', 'idx', *flags, 'SCORE_FIELD', 'score', 'SCHEMA', 't', 'TEXT', 'other', 'TEXT', 'WEIGHT', 2]
        for name, text, other, score in [
                ('a', 'alpha beta', '', 1), ('b', 'alpha filler beta', '', 1),
                ('c', 'alpha filler filler filler beta', '', '.7'),
                ('d', 'alpha alpha filler filler beta beta gamma', '', '.5'),
                ('e', 'alpha', 'beta gamma', 1), ('f', 'alpha gamma', '', 0)]:
            yield ['HSET', name, 't', text, 'other', other, 'score', score]
        for scorer in ['BM25STD', 'BM25STD.NORM', 'BM25STD.TANH', 'BM25', 'TFIDF', 'TFIDF.DOCNORM', 'DISMAX', 'DOCSCORE']:
            for query in ['*', 'alpha', 'alpha beta', '(alpha|beta)', 'alpha beta gamma', '(alpha beta)|gamma',
                          '(alpha beta)=>{$weight:2}']:
                yield ['FT.SEARCH', 'idx', query, 'NOCONTENT', 'WITHSCORES', 'SCORER', scorer, 'DIALECT', 2]
            for query in ['alpha', 'alpha beta']:
                yield ['FT.SEARCH', 'idx', query, 'NOCONTENT', 'WITHSCORES', 'EXPLAINSCORE', 'SCORER', scorer, 'DIALECT', 2]


def compare(command, actual, expected):
    return actual == expected


def main():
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
                    for command in cases():
                        expected = oracle.request(*command)
                        if 'TEMPORARY' not in command:
                            settle_reference_index(oracle, command, expected)
                        actual = candidate.request(*command) if candidate else expected
                        total += 1
                        equal = compare(command, actual, expected)
                        differences += not equal
                        output.write(json.dumps(dict(protocol=protocol, mode=mode or 'memory', request=command,
                                                     reference=expected, candidate=actual, equal=equal)) + '\n')
                        output.flush()
    print(json.dumps(dict(observations=total, differences=differences)), flush=True)
    if differences:
        raise SystemExit(1)


if __name__ == '__main__':
    main()
