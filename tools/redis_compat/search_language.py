"""Phonetic indexing, query attributes and indexing-time option capture."""
from search_numeric_multivalue import main

WORDS = "John Jon Johnnie Jean Jan Juan Johann Johan Johnson Joseph Jose José Josef Joe Jo Smith Schmidt Schmitt Smyth Robert Rupert Rubin Ashcraft Ashcroft Catherine Katherine Kathryn Steven Stephen Stefan Sara Sarah Zara Xavier Javier François Francis George Jorge Alex Aleksander Alexander Thomas Tomas thyme time GNOME KNIGHT PSALM Wright write aardvark chocolate chemistry school Chicago Michael Michelle".split()


def cases():
    for context in ['dm:en', 'dm:fr', 'dm:pt', 'dm:es']:
        yield ['FLUSHALL']
        yield ['FT.CREATE', 'i', 'STOPWORDS', 0, 'SCHEMA', 't', 'TEXT', 'PHONETIC', context,
               'id', 'NUMERIC', 'SORTABLE', 'plain', 'TEXT']
        for at, word in enumerate(WORDS):
            yield ['HSET', f'd:{at:02}', 't', word, 'plain', word, 'id', at]
        for word in WORDS if context == 'dm:en' else ['John', 'Smith', 'Jose', 'François', 'chemistry']:
            for query in [word, '@t:' + word, '@t:' + word + '=>{$phonetic:false}',
                          '@t:' + word + '=>{$phonetic:true}', '"' + word + '"']:
                yield ['FT.SEARCH', 'i', query, 'NOCONTENT', 'SORTBY', 'id', 'ASC', 'LIMIT', 0, 100, 'DIALECT', 2]
        for query in ['@plain:John=>{$phonetic:false}', '(@plain:John)=>{$phonetic:true}',
                      'J*', '%John%', 'John=>{$weight:2}', '(John|Smith)=>{$weight:0.5}']:
            yield ['FT.SEARCH', 'i', query, 'NOCONTENT', 'SORTBY', 'id', 'LIMIT', 0, 100, 'DIALECT', 2]
            yield ['FT.EXPLAIN', 'i', query, 'DIALECT', 2]
    yield ['FLUSHALL']
    yield ['FT.CREATE', 'i', 'STOPWORDS', 0, 'SCHEMA', 't', 'TEXT', 'PHONETIC', 'dm:en', 'id', 'NUMERIC', 'SORTABLE']
    for at, word in enumerate(['John Smith', 'Jon Smith', 'Jon one Smith', 'Smith John']):
        yield ['HSET', f'd:{at}', 't', word, 'id', at]
    for query in ['(John Smith)=>{$slop:0}', '(John Smith)=>{$slop:1;$inorder:true}',
                  '(John Smith)=>{$slop:-1;$inorder:true}', '(John Smith)=>{$phonetic:false;$slop:0}']:
        yield ['FT.SEARCH', 'i', query, 'NOCONTENT', 'SORTBY', 'id', 'DIALECT', 2]
    yield ['FLUSHALL']
    yield ['FT.CONFIG', 'SET', 'MIN_PHONETIC_TERM_LEN', 3]
    yield ['FT.CREATE', 'i', 'SCHEMA', 't', 'TEXT', 'PHONETIC', 'dm:en']
    yield ['HSET', 'before', 't', 'john']
    yield ['FT.CONFIG', 'SET', 'MIN_PHONETIC_TERM_LEN', 10]
    yield ['HSET', 'after', 't', 'john']
    yield ['FT.SEARCH', 'i', 'jon', 'NOCONTENT']
    yield ['FT.SEARCH', 'i', 'john', 'NOCONTENT']
    yield ['FT.CONFIG', 'GET', 'MIN_PHONETIC_TERM_LEN']
    yield ['FT.CONFIG', 'SET', 'MIN_PHONETIC_TERM_LEN', 3]
    yield ['HSET', 'reset', 't', 'john']
    yield ['FT.SEARCH', 'i', 'jon', 'NOCONTENT']
    yield ['FT.CONFIG', 'SET', 'MIN_PHONETIC_TERM_LEN', 0]


if __name__ == '__main__':
    main(cases)
