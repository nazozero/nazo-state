"""Query separators, escapes and dialect-specific EXACT tokens over real RESP.

Each run uses two independently populated Redis 8.12 processes. Search results
have a unique numeric sort key, and reference disagreement is a separate failure.
NOSTEM fields distinguish query tokenization from English stemming. The existing
search_text_syntax.py suite covers the surrounding language and scoring behavior.
Parameter substitution is a separate command-layer path and is not exercised here.
"""
from search_diff import repeat



def cases():
    yield ['FT.CREATE', 'lex', 'PREFIX', 1, 'lex:', 'STOPWORDS', 0, 'SCHEMA',
           't', 'TEXT', 'NOSTEM', 'INDEXEMPTY', 'u', 'TEXT', 'NOSTEM',
           'text,field', 'TEXT', 'NOSTEM', 'n', 'NUMERIC', 'SORTABLE', 'tag', 'TAG']
    texts = [
        'hello world', 'hello gap world', 'world hello', 'helloworld',
        'hello qworld', 'helloqworld', r'hello\world', r'hello\ world',
        r'hello\,world', r'hello\"world', r'hello\\world', r'hello\\,world',
        r'hello\\\,world', 'hello\nworld', 'hello\rworld', 'hello_world',
        'w hello', 'w helper', 'yellow word', '', 'hello', 'world',
        r'1\.2', r'\-1\.2', r'\+1\.2', r'\.12', r'1e\-2', r'1e\+2',
        '123abc', r'foo \.12', r'12\.34 abc', 'hello 12', r'hello \-12',
        r'\+hello', 'running', 'run', r'\+run', 'run world', r'\+run world', 'inf', '1e2',
    ]
    for n, text in enumerate(texts):
        yield ['HSET', f'lex:{n}', 't', text, 'u', 'world' if n % 2 else 'hello',
               'text,field', text, 'n', n, 'tag', ('hello world', 'foo-bar', 'x')[n % 3]]

    queries = ['', '*', 'hello', 'hello world', 'hello|world', '(hello|world) hello',
               'hello -world', '~world', 'hello ~world', '-(hello|world)',
               'hello:world', 'hello;world', 'hello@world']
    queries += ['hello' + separator + 'world' for separator in ',./+!&`?=#\n\r\t\v\f']
    queries += [r'hello\world', r'hello\qworld', r'hello\ world', r'hello\,world',
                r'hello\\world', r'hello\"world', r'hello\\\,world', 'hello\\',
                'hello\0world', 'hello\0:world', "'hello", '"hello', '"', "'",
                r'@t:hello\,world', '@t:(hello,world)', '@t:"hello,world"',
                "@t:'hello,world'", r'@text\,field:hello', '@t|u:hello', '@t :hello',
                '@t,world', '@t,foo:hello', 'hel*', '*llo', '*ell*', '%hello%',
                '%%hello%%', '%%%hello%%%', "w'he?lo*'", 'w"he?lo*"', "w'hello",
                '-1.2', '+1.2', '1.2', '@t:1.2', '@t:+1.2', '.12', '12.34abc', 'foo.12',
                'hello-12', '1e-2', '1e+2', 'inf', 'INF', '1e2', '1E2', '@t:INF',
                '@t:hello', 'running', '@t:running', '(running world)=>{$slop:0;}',
                '123abc', '@n:[1 8]', '@tag:{hello world}', r'@tag:{foo\-bar}',
                '@tag:{hello world|x}', 'hello=>{$weight:2;}',
                '(hello,world)=>{$slop:0;}', 'hello|', '|hello', '%%%%hello%%%%']
    for quote in ('"', "'"):
        for text in ('hello world', 'hello,world', r'hello\world', r'hello\qworld',
                     r'hello\,world', r'hello\\,world', r'hello\\\,world',
                     'hello\nworld', 'hello\rworld', 'hello\tworld', '', ' ', ' , '):
            queries.append(quote + text + quote)
    for dialect in (1, 2, 3, 4):
        for query in queries:
            yield ['FT.SEARCH', 'lex', query, 'NOCONTENT', 'SORTBY', 'n', 'ASC',
                   'LIMIT', 0, 100, 'DIALECT', dialect]
        if dialect >= 2:
            for query in ('"hel"*', '*"llo"', '*"ell"*', "'hel'*", "*'llo'",
                          '*"hello world"*', 'hello " "', 'hello|" "', '-" "'):
                yield ['FT.SEARCH', 'lex', query, 'NOCONTENT', 'SORTBY', 'n', 'ASC',
                       'LIMIT', 0, 100, 'DIALECT', dialect]
        for query in ('@t:(hello,world)', '@t:"hello,world"', '@t:"hello"',
                      '@t:"hello\nworld"', '@t:"hello\rworld"', r'@t:"hello\qworld"',
                      r'@t:"hello\,world"', r'@t:"hello\\,world"',
                      '@t:" "', "@t:'hello,world'", r'@text\,field:hello'):
            for command in ('FT.EXPLAIN', 'FT.EXPLAINCLI'):
                yield [command, 'lex', query, 'DIALECT', dialect]

    # Default stopwords still take the ordinary query path. A dialect 1 quoted
    # stopword is a syntax error; dialect 2 exact strings retain it literally.
    yield ['FT.CREATE', 'stops', 'PREFIX', 1, 'stops:', 'SCHEMA', 't', 'TEXT', 'NOSTEM']
    yield ['HSET', 'stops:1', 't', 'hello the world']
    for dialect in (1, 2, 3, 4):
        for query in ('the', 'hello,the', '"the"', '"hello the world"', "'the'"):
            yield ['FT.SEARCH', 'stops', query, 'NOCONTENT', 'DIALECT', dialect]


    # Literal marker bytes coexist with the dictionary's expansion tokens.
    # NOSTEM and explicit-prefix controls distinguish lexical enumeration from
    # running the query expander; VERBATIM does not remove stored stem postings.
    yield ['FT.CREATE', 'dictionary', 'PREFIX', 1, 'dict:', 'STOPWORDS', 0, 'SCHEMA',
           't', 'TEXT', 'PHONETIC', 'dm:en', 'lit', 'TEXT', 'NOSTEM',
           'n', 'NUMERIC', 'SORTABLE', 'tag', 'TAG']
    yield ['FT.SYNUPDATE', 'dictionary', 'grp', 'running', 'jogging']
    for n, (text, tag) in enumerate([
            ('running', '+run'), ('run', '<hello'), (r'\+run', 'run'),
            (r'\<hello', 'other'), ('John', 'john'), ('Jon', 'jon'),
            ('jogging', 'jogging'), (r'\+\@grp', '+@grp'), (r'\~grp', '~grp')]):
        yield ['HSET', f'dict:{n}', 't', text, 'lit', text, 'tag', tag, 'n', n]
    for dialect in (1, 2, 3, 4):
        queries = ['@t:*run', '@lit:*run', '@t:run*', '@t:runn*', r'@t:\+r*',
                   r'@lit:\+r*', '@t:%run%', '@lit:%run%', '@t:*hel*',
                   '@lit:*hel*', r'@t:\<he*', '@tag:{*run}', r'@tag:{\+r*}',
                   '@t:*grp', r'@t:\+\@g*', r'@lit:\+\@g*', r'@t:\~g*',
                   r'@lit:\~g*', r'@t:\<j*', '@t:%jn%', '@t:%JN%',
                   '@t:%%jn%%', '@t:*jn', '@t:*JN*']
        if dialect >= 2:
            queries += ["@t:w'*run'", "@t:w'<*'", "@t:w'<j*'"]
        for query in queries:
            for flags in ([], ['VERBATIM']):
                yield ['FT.SEARCH', 'dictionary', query, 'NOCONTENT', 'SORTBY', 'n',
                       'ASC', 'LIMIT', 0, 100, *flags, 'DIALECT', dialect]
        yield ['FT.EXPLAINCLI', 'dictionary', '@t:running', 'DIALECT', dialect]


if __name__ == '__main__':
    repeat(__doc__, cases)
