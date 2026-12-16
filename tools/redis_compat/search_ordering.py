"""Scorer ordering across intersection plans and dialect-4 ranking elision."""
from itertools import permutations
import search_schema


def cases():
    yield ['FLUSHALL']
    yield ['FT.CREATE', 'idx', 'SCORE_FIELD', 'score', 'SCHEMA', 't', 'TEXT', 'n', 'NUMERIC', 'tag', 'TAG']
    for i, (text, score) in enumerate([
        ('alpha filler filler beta filler gamma', '.2'),
        ('alpha beta gamma', '.9'), ('alpha beta', '.8'),
        ('alpha', '.7'), ('alpha gamma', '.6'),
        ('beta gamma', '.5'), ('gamma', '.4'),
    ]):
        yield ['HSET', f'd:{i}', 't', text, 'score', score, 'n', i, 'tag', 'x']
    for words in permutations(['alpha', 'beta', 'gamma']):
        for scorer in ['TFIDF', 'TFIDF.DOCNORM', 'BM25', 'BM25STD', 'DISMAX']:
            for extra in [[], ['EXPLAINSCORE']]:
                yield ['FT.SEARCH', 'idx', ' '.join(words), 'NOCONTENT', 'WITHSCORES', *extra,
                       'SCORER', scorer, 'DIALECT', 2]
    for query in ['*', '@n:[0 6]', '@tag:{x}', '-@n:[7 9]', 'alpha', 'alpha beta',
                  'alpha | gamma', '~gamma', '(alpha beta)=>{$weight:2}']:
        for scorer in ['DOCSCORE', 'TFIDF', 'BM25STD']:
            for dialect in [1, 2, 3, 4]:
                for extra in [[], ['WITHSCORES']]:
                    yield ['FT.SEARCH', 'idx', query, 'NOCONTENT', *extra, 'SCORER', scorer,
                           'LIMIT', 0, 100, 'DIALECT', dialect]


if __name__ == '__main__':
    search_schema.cases = cases
    search_schema.main()
