"""Bind query parameters as typed values, without reparsing their contents.

Two fresh Redis 8.12 references distinguish stable behavior from reference
ordering or timing. The surrounding KNN, GEO, NUMERIC, GEOSHAPE and HYBRID
commands use their existing structured entry points and real binary vectors.
"""
import argparse
from contextlib import ExitStack, closing
import json
from pathlib import Path
import struct
from tempfile import TemporaryDirectory

from hybrid_cases import normalize as hybrid_normalize
from matrix import reference, settle_reference_index
from streams import server
from wire import Connection


def bind(query, *pairs):
    return query, [part for pair in pairs for part in pair]


def expressions():
    yield bind('hello$p', ('p', 'world'))
    yield bind('$a$b', ('a', 'hello'), ('b', 'world'))
    yield bind('hello $p', ('p', 'the'))
    yield bind('hello $p', ('p', 'world'))
    for query in ('"$p"', "'$p'", '"hello$p"', '@t:"$p"', '@t:*"$p"*',
                  r'\$p', r'@t:\$p', 'w"pre$p"', 'w"\\$p"'):
        yield bind(query, ('p', 'world'))
    for value in ('hello world', 'hello|world', 'hello\\world', '*', '?', '(hello)',
                  'hello,world', 'hello=>{$weight:2}', '$other', 'HELLO', '', 'the',
                  'hello\0ignored', 'INF', '1E2', 'NaN', ' 2', '2 '):
        yield bind('@t:$p', ('p', value))
    for query in ('@t:$p*', '@t:*$p', '@t:*$p*', '%$p%', '%%$p%%'):
        for value in ('hello', 'hello|world', 'he*o', 'hello\\world', ''):
            yield bind(query, ('p', value))
    for query in ('w"$p"', "w'$p'", 'w"$p-tail"', 'w"$p$other"'):
        for value in ('he*o', 'hello|world', 'hello\\world', ''):
            yield bind(query, ('p', value))
    yield bind('w"$p-tail"', ('p-tail', 'he*o'))
    yield bind('w"$p$other"', ('p$other', 'he*o'))
    yield bind(r'$na\-me', (r'na\-me', 'world'), ('na-me', 'hello'))
    for query in ('@tag:{hello$p}', '@tag:{$a$b}', '@tag:{$p}', '@tag:{$p*}',
                  '@tag:{"$p"}', '@tag:{"hello$p"}', '@tag:{$p"world"}',
                  '@tag:{$p,$p}', '@tag:{$p|$p}', '@tag:{$p* hello}',
                  '@tag:{$p hello*}', '@tag:{$p-$p}', '@tag:{"$p|a"|$p}'):
        yield bind(query, ('p', 'world|x'), ('a', 'hello'), ('b', 'world'))
    for value in ('hello', 'HELLO', 'hello world', 'hello|world', 'hello\\world', ''):
        yield bind('@tag:{$p}', ('p', value))
        yield bind('@cs:{$p}', ('p', value))
    for query in ('@n:[$p 5]', '@n:[($p +inf]', '@n:[-$p 5]', '@n:[-inf $p]',
                  '@n>=$p', '@g:[$p 0 10 km]'):
        for value in ('2', 'bad', '1 2', '+inf', '-inf', 'NaN', '', '(2', ' 2', '2 '):
            yield bind(query, ('p', value))
    for query in ('@n:[$a$b]', '@n:[1$b]', '@n:[-$a$b]', '@n:[- $a 5]',
                  '@n:[($a($b]', '@n:[+$a 5]', '@g:[$a$b $a km]',
                  '@g:[$a $b $a$unit]', '@shape:[WITHIN $a$b]',
                  'hello=>{$weight:$a$b}', 'hello=>{$weight:$a-tail}',
                  'hello=>{$weight:"$a"}', 'hello=>{$weight:2$a}',
                  r'hello=>{$weight:$a\-tail}'):
        yield bind(query, ('a', '2'), ('b', '5'), ('unit', 'km'),
                   ('a-tail', '2'), (r'a\-tail', '2'))
    yield bind('@n:[$lo $hi]', ('lo', '2'), ('hi', '5'))
    yield bind('@n>=-$p', ('p', '2'))
    yield bind('@g:[$lon $lat $radius $unit]', ('lon', '0'), ('lat', '0'),
               ('radius', '150'), ('unit', 'km'))
    yield bind('@g:[0 0 10 $unit]', ('unit', 'invalid'))
    yield bind('@shape:[WITHIN $shape]', ('shape', 'POLYGON((-1 -1,-1 1,3 1,3 -1,-1 -1))'))
    yield bind('$a @shape:[WITHIN $shape]', ('a', 'hello'), ('shape', 'POINT(0 0)'))
    for query in ('$missing', 'hello$missing', '$missing @absent:word', '$missing )',
                  '$missing hello:world', '@absent:$missing', '@n:[$missing 5]',
                  '@n:[$missing 5] @absent:word', '$missing @n:[bad 5]',
                  '$missing @n:[bad 125]', '@shape:[WITHIN -1.5 ]',
                  '@shape:[WITHIN NaN]', '@shape:[WITHIN "5"]',
                  '$missing @n:[$x bad]', '$missing @g:[$x bad 10 km]',
                  '@g:[$missing 0 10 km]', '@shape:[WITHIN $missing]',
                  '@shape:[WITHIN $missing] @absent:word', '$a $b',
                  '@n:[$a $b] $c', '$c @n:[$a $b]', '$a=>{$weight:$b}',
                  '@absent:$a=>{$weight:$b}', 'hello=>{$weight:$b} @absent:word'):
        yield bind(query)
    for query in ('$p', '@t:$p', '@plain:$p', '@t|plain:$p', '@plain:$p $missing',
                  '@plain:$p @absent:word'):
        yield bind(query, ('p', ''))


def cases():
    yield ['FT.CREATE', 'params', 'PREFIX', 1, 'p:', 'SCHEMA',
           't', 'TEXT', 'NOSTEM', 'INDEXEMPTY', 'plain', 'TEXT', 'NOSTEM',
           'n', 'NUMERIC', 'SORTABLE', 'g', 'GEO', 'tag', 'TAG', 'INDEXEMPTY',
           'cs', 'TAG', 'CASESENSITIVE', 'INDEXEMPTY', 'shape', 'GEOSHAPE', 'FLAT',
           'v', 'VECTOR', 'FLAT', 6, 'TYPE', 'FLOAT32', 'DIM', 2, 'DISTANCE_METRIC', 'L2']
    rows = [('hello world', 'hello world'), ('hello', 'hello'), ('world', 'world'),
            ('helloworld', 'helloworld'), (r'hello\ world', 'hello world'),
            (r'hello\|world', 'hello|world'), (r'hello\\world', 'hello\\world'),
            (r'\(hello\)', '(hello)'), (r'hello\,world', 'hello,world'), ('', ''),
            (r'\$p', '$p'), (r'\*', '*'), (r'\?', '?'),
            (r'hello\=\>\{\$weight\:2\}', 'hello=>{$weight:2}'),
            ('hello the world', 'the'), ('inf', 'inf'), ('1e2', '1e2'),
            ('HELLO', 'HELLO'), ('world\\|x', 'world|x')]
    for n, (text, tag) in enumerate(rows):
        yield ['HSET', f'p:{n}', 't', text, 'plain', text, 'n', n, 'g', f'{n % 3},0',
               'tag', tag, 'cs', tag, 'shape', f'POINT({n % 3} 0)',
               'v', struct.pack('<2f', n, 0)]
    for dialect in (2, 3, 4):
        for query, params in expressions():
            flags = ['PARAMS', len(params), *params] if params else []
            yield ['FT.SEARCH', 'params', query, *flags, 'NOCONTENT', 'SORTBY', 'n',
                   'ASC', 'LIMIT', 0, 100, 'DIALECT', dialect]
            yield ['FT.EXPLAINCLI', 'params', query, *flags, 'DIALECT', dialect]
        for value in ('2', 'bad', '1 2', '+inf', 'NaN'):
            yield ['FT.EXPLAINCLI', 'params', 'hello=>{$weight:$p}',
                   'PARAMS', 2, 'p', value, 'DIALECT', dialect]
        yield ['FT.AGGREGATE', 'params', '$a$b', 'PARAMS', 4, 'a', 'hello', 'b', 'world',
               'LOAD', 2, '@n', '@__key', 'SORTBY', 2, '@n', 'ASC', 'DIALECT', dialect]
        yield ['FT.SEARCH', 'params', '(@t:$p)=>[KNN $k @v $vec]',
               'PARAMS', 6, 'p', 'hello|world', 'k', 3, 'vec', struct.pack('<2f', 0, 0),
               'NOCONTENT', 'SORTBY', 'n', 'ASC', 'DIALECT', dialect]
        yield ['FT.SEARCH', 'params', '@v:[VECTOR_RANGE $radius $vec]',
               'PARAMS', 4, 'radius', 5, 'vec', struct.pack('<2f', 0, 0),
               'NOCONTENT', 'SORTBY', 'n', 'ASC', 'DIALECT', dialect]
    # Both text and vector prefilters in HYBRID use the same bindings. Its only
    # normalized field is the independently measured execution duration.
    for query in ('$a$b', 'hello$b', '@t:$p', '"$p"'):
        yield ['FT.HYBRID', 'params', 'SEARCH', query, 'VSIM', '@v', '$vec',
               'FILTER', 1, '@t:$p', 'PARAMS', 8, 'a', 'hello', 'b', 'world',
               'p', 'hello|world', 'vec', struct.pack('<2f', 0, 0),
               'LOAD', 1, '@n', 'SORTBY', 2, '@n', 'ASC']
    for query in ('$p', '"$p"', '@n:[$p 5]', 'hello=>{$weight:$p}', r'\$p', 'hello\0$p'):
        yield ['FT.SEARCH', 'params', query, 'PARAMS', 2, 'p', '2', 'NOCONTENT',
               'SORTBY', 'n', 'ASC', 'DIALECT', 1]
    # In the legacy dialect the first invalid token wins over a later
    # placeholder, including in mixed text/vector expressions.
    for query in ('$', '$!', '$€', '@t:*$p', '%$p%', 'hello %$p%', '@tag:{foo|$p}',
                  '@n > -$p', '@n > +$p', '@n > $', '@n > 0 $p', '@n >= apple $p',
                  '@n > $p:$other', '@n:[-$p 5]', '@n:[1.0e2 $p]', '@n:[INF $p]',
                  '@n:[42x $p]', '@n:[1(3]', '@g:[$p 0 10 km]', '@shape:[WITHIN $p]',
                  '*=>[KNN 1 @v $p]', '(*)=>[KNN 1 @v $p]', '@v:[VECTOR_RANGE 1 $p]'):
        for command in ('FT.SEARCH', 'FT.EXPLAIN', 'FT.AGGREGATE'):
            extra = ['NOCONTENT', 'SORTBY', 'n'] if command == 'FT.SEARCH' else []
            if command == 'FT.AGGREGATE':
                extra = ['SORTBY', 2, '@n', 'ASC']
            yield [command, 'params', query, *extra, 'PARAMS', 2, 'p', '2', 'DIALECT', 1]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--redis-server', required=True)
    parser.add_argument('--modules', required=True, type=Path)
    parser.add_argument('--candidate')
    parser.add_argument('--output', required=True, type=Path)
    args = parser.parse_args()
    observations = differences = unstable = 0
    with args.output.open('w') as output:
        for protocol in (2, 3):
            for mode in ((None, 'sync-group') if args.candidate else (None,)):
                with TemporaryDirectory() as directory, ExitStack() as stack:
                    refs = [stack.enter_context(closing(Connection(stack.enter_context(
                        reference(args, 'distribution')), protocol))) for _ in range(2)]
                    candidate = None if not args.candidate else stack.enter_context(closing(Connection(
                        stack.enter_context(server(args.candidate, Path(directory), mode)), protocol)))
                    for command in cases():
                        expected, repeated = [connection.request(*command) for connection in refs]
                        for connection, reply in zip(refs, (expected, repeated)):
                            settle_reference_index(connection, command, reply)
                        actual = candidate.request(*command) if candidate else expected
                        comparison = hybrid_normalize if command[0] == 'FT.HYBRID' else lambda value: value
                        stable = comparison(expected) == comparison(repeated)
                        equal = comparison(expected) == comparison(actual)
                        observations += 1
                        differences += not equal
                        unstable += not stable
                        output.write(json.dumps(dict(protocol=protocol, mode=mode or 'memory',
                            request=[{'hex': value.hex()} if isinstance(value, bytes) else value for value in command],
                            reference=expected, repeat=repeated, candidate=actual,
                            stable=stable, equal=equal)) + '\n')
                    output.flush()
    print(json.dumps(dict(observations=observations, differences=differences,
                         reference_unstable=unstable)), flush=True)
    raise SystemExit(bool(differences or unstable))


if __name__ == '__main__':
    main()
