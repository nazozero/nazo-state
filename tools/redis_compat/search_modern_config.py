"""Modern Search configuration shares live legacy state and atomic CONFIG batches."""
import argparse
from contextlib import closing
import json
from pathlib import Path
from tempfile import TemporaryDirectory

from matrix import settle_reference_index
from search_indexed_expiry import reference
from streams import server
from wire import Connection

OPTIONS = [
    ('default-dialect', 'DEFAULT_DIALECT', 2, 3),
    ('default-scorer', 'DEFAULT_SCORER', 'TFIDF', 'BM25STD'),
    ('max-search-results', 'MAXSEARCHRESULTS', -1, 100),
    ('max-aggregate-results', 'MAXAGGREGATERESULTS', -1, 101),
    ('max-aggregate-groups', 'MAX_AGGREGATE_GROUPS', 12, 13),
    ('cursor-max-idle', 'CURSOR_MAX_IDLE', 432, 543),
    ('index-cursor-limit', 'INDEX_CURSOR_LIMIT', 4, 5),
    ('bm25std-tanh-factor', 'BM25STD_TANH_FACTOR', 3, 4),
    ('min-prefix', 'MINPREFIX', 1, 2),
    ('max-prefix-expansions', 'MAXPREFIXEXPANSIONS', 71, 72),
    ('min-stem-len', 'MINSTEMLEN', 2, 4),
    ('min-phonetic-term-len', 'MIN_PHONETIC_TERM_LEN', 5, 3),
    ('timeout', 'TIMEOUT', 0, 500),
    ('on-timeout', 'ON_TIMEOUT', 'return-strict', 'return'),
]


def normalized(command, reply):
    if command[:2] == ('CONFIG', 'GET') and reply[0] in ('*', '%'):
        pairs = reply[1] if reply[0] == '%' else list(zip(reply[1][::2], reply[1][1::2]))
        return [reply[0], sorted(pairs, key=lambda pair: repr(pair[0]))]
    return reply


def exercise(port, protocol):
    rows = []
    with closing(Connection(port, protocol)) as c:
        def q(*command):
            reply = c.request(*command)
            rows.append([list(command), reply])
            settle_reference_index(c, command, reply)
            return reply

        q('CONFIG', 'GET', *['search-' + name for name, _, _, _ in OPTIONS])
        for name, legacy, modern_value, legacy_value in OPTIONS:
            name = 'search-' + name
            q('CONFIG', 'SET', name, modern_value)
            q('CONFIG', 'GET', name)
            q('FT.CONFIG', 'GET', legacy)
            q('FT.CONFIG', 'SET', legacy, legacy_value)
            q('CONFIG', 'GET', name)
            q('FT.CONFIG', 'GET', legacy)
        for scorer in ('TFIDF', 'TFIDF.DOCNORM', 'BM25', 'BM25STD', 'BM25STD.NORM',
                       'BM25STD.TANH', 'DISMAX', 'DOCSCORE', 'HAMMING', 'bm25', 'bad'):
            q('CONFIG', 'SET', 'search-default-scorer', scorer)
            q('FT.CONFIG', 'GET', 'DEFAULT_SCORER')
        for name in ('search-default-dialect', 'search-min-stem-len', 'search-timeout'):
            for value in ('+1', '01', '-0', ' 1', '1 ', '1.0', '1k', '', '9223372036854775808'):
                q('CONFIG', 'SET', name, value)
                q('CONFIG', 'GET', name)
        for name, value in (('default-dialect', 0), ('default-dialect', 5), ('min-stem-len', 1),
                            ('min-stem-len', 4294967296), ('max-aggregate-groups', 67108865),
                            ('bm25std-tanh-factor', 10001), ('on-timeout', 'bad'),
                            ('min-phonetic-term-len', 4294967296),
                            ('min-phonetic-term-len', 9223372036854775807),
                            ('min-prefix', 9223372036854775807),
                            ('max-prefix-expansions', 9223372036854775807),
                            ('cursor-max-idle', 9223372036854775807)):
            q('CONFIG', 'SET', 'search-' + name, value)
            q('CONFIG', 'GET', 'search-' + name)
        q('CONFIG', 'SET', 'search-default-dialect', 2, 'search-min-stem-len', 4, 'timeout', 0)
        q('CONFIG', 'SET', 'search-default-dialect', 3, 'search-min-stem-len', 1)
        q('CONFIG', 'GET', 'search-default-dialect', 'search-min-stem-len')
        q('CONFIG', 'SET', 'timeout', 17, 'search-default-dialect', 0)
        q('CONFIG', 'GET', 'timeout', 'search-default-dialect')
        q('CONFIG', 'SET', 'search-default-dialect', 3, 'SEARCH-DEFAULT-DIALECT', 4)
        q('CONFIG', 'GET', 'search-default-dialect')
        q('MULTI')
        q('CONFIG', 'SET', 'appendonly', 'yes', 'search-min-stem-len', 3)
        q('FT.CONFIG', 'GET', 'MINSTEMLEN')
        q('EXEC')
        q('CONFIG', 'GET', 'appendonly', 'search-min-stem-len')
        q('CONFIG', 'SET', 'appendonly', 'no', 'search-timeout', 0,
          'search-max-prefix-expansions', 200, 'search-default-scorer', 'BM25STD')
        q('FT.CREATE', 'config-index', 'ON', 'HASH', 'PREFIX', 1, 'config:',
          'SCHEMA', 'title', 'TEXT')
        q('HSET', 'config:1', 'title', 'alpha')
        q('CONFIG', 'SET', 'search-min-prefix', 1)
        q('FT.SEARCH', 'config-index', 'a*', 'NOCONTENT')
        q('CONFIG', 'SET', 'search-min-prefix', 3)
        q('FT.SEARCH', 'config-index', 'a*', 'NOCONTENT')
        q('CONFIG', 'SET', 'search-max-search-results', 0)
        q('FT.SEARCH', 'config-index', '*', 'LIMIT', 0, 1)
        q('FT.CONFIG', 'SET', 'MAXSEARCHRESULTS', 10)
        q('FT.SEARCH', 'config-index', '*', 'LIMIT', 0, 1, 'NOCONTENT')
    return rows


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--redis-server', required=True)
    parser.add_argument('--modules', type=Path, required=True)
    parser.add_argument('--nazo-server')
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    checks = differences = 0
    with args.output.open('w') as output:
        for protocol in (2, 3):
            with reference(args) as port:
                expected = exercise(port, protocol)
            output.write(json.dumps(dict(implementation='redis', protocol=protocol, observations=expected)) + '\n')
            output.flush()
            if not args.nazo_server:
                continue
            for mode in (None, 'sync-group'):
                with TemporaryDirectory() as directory, server(args.nazo_server, Path(directory), mode) as port:
                    actual = exercise(port, protocol)
                assert len(expected) == len(actual)
                diff = [dict(index=index, reference=left, candidate=right)
                        for index, (left, right) in enumerate(zip(expected, actual))
                        if normalized(tuple(left[0]), left[1]) != normalized(tuple(right[0]), right[1])]
                checks += len(actual)
                differences += len(diff)
                output.write(json.dumps(dict(implementation=mode or 'memory', protocol=protocol,
                                             observations=actual, differences=diff)) + '\n')
                output.flush()
    print(json.dumps(dict(checks=checks, differences=differences)), flush=True)
    raise SystemExit(bool(differences))


if __name__ == '__main__':
    main()
