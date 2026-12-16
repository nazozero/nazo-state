"""Persisted Search rules, field metadata, and index options across implementations."""
import argparse
from contextlib import closing
import json
from pathlib import Path
import shutil
from tempfile import TemporaryDirectory

from matrix import settle_reference_index
from persistence import redis_server, plain
from replication_offsets import eventually, info
from streams import server
from wire import Connection


def index_names(geo=False, path_flags=False):
    if path_flags:
        return ['order-none', 'order-same', 'order-named']
    return ['rules', 'temporary', 'skip', 'nan', 'explicit-stops', 'phonetic'] + (['geo', 'shape-flat', 'shape-spherical'] if geo else [])


def setup(geo=False, path_flags=False):
    if path_flags:
        for name, alias in [('order-none', []), ('order-same', ['AS', '$.t[*]']), ('order-named', ['AS', 'text'])]:
            yield ('FT.CREATE', name, 'ON', 'JSON', 'PREFIX', 1, name+':', 'LANGUAGE', 'chinese',
                   'STOPWORDS', 0, 'SCHEMA', '$.t[*]', *alias, 'TEXT')
            yield ('JSON.SET', name+':one', '$', '{"t":["研究生命起源"]}')
        return
    yield ('FT.CREATE', 'rules', 'PREFIX', 1, 'doc:', 'FILTER', '@n >= 0',
           'SCORE', '.4', 'SCORE_FIELD', 'quality', 'LANGUAGE_FIELD', 'locale',
           'PAYLOAD_FIELD', 'body', 'NOOFFSETS', 'NOFIELDS', 'NOFREQS',
           'SCHEMA', 't', 'TEXT', 'INDEXEMPTY', 'INDEXMISSING',
           'n', 'NUMERIC', 'SORTABLE', 'tag', 'TAG', 'INDEXEMPTY', 'INDEXMISSING')
    yield ('FT.CREATE', 'temporary', 'PREFIX', 1, 'temp:', 'TEMPORARY', 600,
           'SCHEMA', 't', 'TEXT', 'INDEXMISSING')
    yield ('FT.CREATE', 'skip', 'PREFIX', 1, 'skip:', 'SKIPINITIALSCAN', 'NOHL', 'MAXTEXTFIELDS',
           'SCHEMA', 't', 'TEXT')
    yield ('FT.CREATE', 'nan', 'PREFIX', 1, 'nan:', 'SCORE', 'nan', 'SCHEMA', 't', 'TEXT')
    stops = 'a is the an and are as at be but by for if in into it no not of on or such that their then there these they this to was will with'.split()
    yield ('FT.CREATE', 'explicit-stops', 'PREFIX', 1, 'explicit:', 'STOPWORDS', len(stops), *stops, 'SCHEMA', 't', 'TEXT')
    yield ('FT.CREATE', 'phonetic', 'PREFIX', 1, 'phonetic:', 'SCHEMA', 't', 'TEXT', 'PHONETIC', 'dm:en')
    yield ('HSET', 'doc:normal', 't', 'hello', 'n', 1, 'quality', '.75', 'locale', 'english', 'body', 'payload', 'tag', 'alpha')
    yield ('HSET', 'doc:empty', 't', '', 'n', 2, 'tag', '')
    yield ('HSET', 'doc:missing', 'n', 3)
    yield ('HSET', 'doc:excluded', 't', 'excluded', 'n', -1)
    yield ('HSET', 'temp:one', 't', 'temporary')
    yield ('HSET', 'skip:one', 't', 'late')
    yield ('HSET', 'explicit:one', 't', 'the searchable')
    yield ('HSET', 'phonetic:one', 't', 'Jon')
    if geo:
        yield ('FT.CREATE', 'geo', 'PREFIX', 1, 'geo:', 'SCHEMA', 'point', 'GEO', 'SORTABLE')
        yield ('HSET', 'geo:one', 'point', '13.4,52.5')
        yield ('FT.CREATE', 'shape-flat', 'PREFIX', 1, 'shape-flat:',
               'SCHEMA', 'g', 'GEOSHAPE', 'FLAT')
        yield ('HSET', 'shape-flat:one', 'g', 'POINT(0 0)')
        yield ('FT.CREATE', 'shape-spherical', 'ON', 'JSON', 'PREFIX', 1, 'shape-spherical:',
               'SCHEMA', '$.g', 'AS', 'g', 'GEOSHAPE', 'SPHERICAL')
        yield ('JSON.SET', 'shape-spherical:one', '$', '{"g":"POINT(0 0)"}')


def queries(geo=False, path_flags=False):
    for name in index_names(geo, path_flags):
        yield ('FT.INFO', name)
    if path_flags:
        for name in index_names(geo, path_flags):
            for options in [[], ['SLOP', 0], ['INORDER']]:
                yield ('FT.SEARCH', name, '"研究 生命 起源"', *options, 'NOCONTENT')
        return
    yield ('FT.SEARCH', 'rules', '*', 'NOCONTENT', 'WITHSCORES', 'SCORER', 'DOCSCORE', 'SORTBY', 'n')
    for query in ['ismissing(@t)', '@t:""', 'ismissing(@tag)', '@tag:{""}']:
        yield ('FT.SEARCH', 'rules', query, 'NOCONTENT', 'SORTBY', 'n', 'DIALECT', 2)
    yield ('FT.SEARCH', 'temporary', '*', 'NOCONTENT')
    yield ('FT.SEARCH', 'skip', '*', 'NOCONTENT')
    yield ('FT.SEARCH', 'explicit-stops', '*', 'NOCONTENT')
    yield ('FT.SEARCH', 'phonetic', '@t:John', 'NOCONTENT')
    if geo:
        yield ('FT.SEARCH', 'geo', '@point:[13.4 52.5 1 km]', 'NOCONTENT', 'DIALECT', 2)
        for name in ['shape-flat', 'shape-spherical']:
            for relation in ['WITHIN', 'INTERSECTS']:
                yield ('FT.SEARCH', name, f'@g:[{relation} $shape]',
                       'PARAMS', 2, 'shape', 'POLYGON((-1 -1,-1 1,1 1,1 -1,-1 -1))',
                       'NOCONTENT', 'DIALECT', 3)


def normalized(command, reply):
    if command[0] != 'FT.INFO' or reply[0] not in ('*', '%'):
        return reply
    fields = plain(reply)
    if isinstance(fields, list):
        fields = dict(zip(fields[::2], fields[1::2]))
    # These are persisted schema facts, not runtime counters or TTL countdowns.
    keys = ['index_options', 'index_definition', 'attributes']
    if 'stopwords_list' in fields:
        keys.append('stopwords_list')
    return {key: fields[key] for key in keys}


def run(args, output):
    observations = differences = 0
    def check(label, command, expected, actual):
        nonlocal observations, differences
        observations += 1
        equal = normalized(command, expected) == normalized(command, actual)
        differences += not equal
        output.write(json.dumps(dict(case=label, request=command, equal=equal, expected=expected, actual=actual))+'\n')
        output.flush()
    def instance(kind, directory):
        directory.mkdir(exist_ok=True)
        return redis_server(args, directory) if kind == 'redis' else server(args.nazo_server, directory)
    def save(kind, directory, version):
        with instance(kind, directory) as port, closing(Connection(port, version)) as c:
            rows = []
            for command in setup(args.geo, args.path_flags):
                reply = c.request(*command)
                assert reply[0] != '-', (kind, command, reply)
                settle_reference_index(c, command, reply)
                rows.append((command, reply))
            assert c.request('SAVE') == ['+', 'OK']
        return rows
    def loaded(kind, directory, version, mutate=False):
        with instance(kind, directory) as port, closing(Connection(port, version)) as c:
            for name in index_names(args.geo, args.path_flags):
                settle_reference_index(c, ('FT.CREATE', name), ['+', 'OK'])
            rows = [(command, c.request(*command)) for command in queries(args.geo, args.path_flags)]
            if mutate and not args.path_flags:
                for command in [('HSET', 'doc:excluded', 'n', 4), ('HSET', 'doc:normal', 'quality', '.2'), ('HDEL', 'doc:empty', 't')]:
                    rows.append((command, c.request(*command)))
                if args.geo:
                    for command in [('HSET', 'shape-flat:one', 'g', 'POINT(2 2)'),
                                    ('JSON.SET', 'shape-spherical:one', '$.g', '"POINT(2 2)"')]:
                        rows.append((command, c.request(*command)))
                rows += [(command, c.request(*command)) for command in queries(args.geo)]
            return rows
    for version in [2, 3]:
        with TemporaryDirectory() as temp:
            root = Path(temp)
            expected_setup = save('redis', root/'source-redis', version)
            if args.nazo_server:
                actual_setup = save('nazo', root/'source-nazo', version)
                for (command, expected), (_, actual) in zip(expected_setup, actual_setup, strict=True):
                    check(f'RESP{version}/create', command, expected, actual)
            modes = [('redis', 'redis')] if not args.nazo_server else [('redis', 'nazo'), ('nazo', 'redis'), ('nazo', 'nazo')]
            oracle = root/'oracle'; oracle.mkdir()
            shutil.copyfile(root/'source-redis'/'dump.rdb', oracle/'dump.rdb')
            expected = loaded('redis', oracle, version, True)
            for source, target in modes:
                directory = root/f'load-{source}-{target}'; directory.mkdir()
                shutil.copyfile(root/f'source-{source}'/'dump.rdb', directory/'dump.rdb')
                actual = loaded(target, directory, version, True)
                for (command, e), (a_command, a) in zip(expected, actual, strict=True):
                    assert command == a_command
                    check(f'RESP{version}/{source}-{target}/RDB-recovery', command, e, a)
            if args.nazo_server:
                for source, target in [('redis', 'nazo'), ('nazo', 'redis')]:
                    with instance(source, root/f'full-source-{source}') as sp, instance(target, root/f'full-target-{target}') as tp:
                        with closing(Connection(sp, version)) as s, closing(Connection(tp, version)) as t:
                            for command in setup(args.geo, args.path_flags):
                                reply = s.request(*command); assert reply[0] != '-', reply
                                settle_reference_index(s, command, reply)
                            assert t.request('REPLICAOF', '127.0.0.1', sp) == ['+', 'OK']
                            assert eventually(lambda: info(t).get('master_link_status') == 'up', 10), info(t)
                            for name in index_names(args.geo, args.path_flags):
                                settle_reference_index(t, ('FT.CREATE', name), ['+', 'OK'])
                            for command in queries(args.geo, args.path_flags):
                                check(f'RESP{version}/{source}-{target}/fullsync', command, s.request(*command), t.request(*command))
    return dict(observations=observations, differences=differences)


if __name__ == '__main__':
    parser = argparse.ArgumentParser()
    parser.add_argument('--redis-server', required=True, type=Path)
    parser.add_argument('--modules', required=True, type=Path)
    parser.add_argument('--nazo-server', type=Path)
    parser.add_argument('--output', required=True, type=Path)
    parser.add_argument('--geo', action='store_true')
    parser.add_argument('--path-flags', action='store_true')
    args = parser.parse_args()
    with args.output.open('w') as output:
        result = run(args, output)
    print(json.dumps(result, sort_keys=True))
    if result['differences']:
        raise SystemExit(1)
