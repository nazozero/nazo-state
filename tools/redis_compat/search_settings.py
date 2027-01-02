"""Runtime settings must change queries and cursors, not merely CONFIG GET."""
import copy
import time

from servers import settle_reference_index
from search_diff import compare_cases


def cases():
    yield 'exact', ['FLUSHALL']
    for name in ('MINPREFIX', 'MINSTEMLEN', 'MAXSEARCHRESULTS', 'MAXAGGREGATERESULTS',
                 'MAX_AGGREGATE_GROUPS', 'MAXEXPANSIONS', 'MAXPREFIXEXPANSIONS',
                 'DEFAULT_SCORER', 'CURSOR_MAX_IDLE', 'INDEX_CURSOR_LIMIT',
                 'DEFAULT_DIALECT', 'BM25STD_TANH_FACTOR'):
        yield 'exact', ['FT.CONFIG', 'GET', name]
    yield 'exact', ['_FT.CONFIG', 'GET', 'DEFAULT_DIALECT']
    yield 'exact', ['FT.CONFIG', 'GET', 'max*']
    yield 'exact', ['FT.CONFIG', 'BOGUS', '*']
    for name, values in [('DEFAULT_DIALECT', [0, 5, 'x']),
                         ('MAXSEARCHRESULTS', ['unlimited']),
                         ('MAX_AGGREGATE_GROUPS', [-1, 0]),
                         ('CURSOR_MAX_IDLE', [0, -1]), ('INDEX_CURSOR_LIMIT', [-1]),
                         ('DEFAULT_SCORER', ['bogus', 'bm25std']),
                         ('BM25STD_TANH_FACTOR', [0, -1, 'nan', 1.5, 10001]),
                         ('MINPREFIX', [0, -1]), ('MINSTEMLEN', [1]),
                         ('MAXPREFIXEXPANSIONS', [0]), ('BOGUS', [1])]:
        for value in values:
            yield 'exact', ['FT.CONFIG', 'SET', name, value]
    yield 'exact', ['FT.CREATE', 'i', 'SCHEMA', 't', 'TEXT', 'n', 'NUMERIC', 'SORTABLE', 'g', 'TAG']
    for i, text in enumerate(('cat hello', 'cats help', 'helix hello', 'held', 'hero', 'yellow')):
        yield 'exact', ['HSET', 'd:' + str(i), 't', text, 'n', i, 'g', 'odd' if i % 2 else 'even']
    search = ['FT.SEARCH', 'i']
    order = ['NOCONTENT', 'SORTBY', 'n', 'ASC']
    for setting, value, query in [('MINPREFIX', 2, 'h*'), ('MINPREFIX', 1, 'h*'),
                                  ('MAXPREFIXEXPANSIONS', 1, 'he*'),
                                  ('MAXEXPANSIONS', 200, 'he*'),
                                  ('MINSTEMLEN', 4, 'cat'), ('MINSTEMLEN', 2, 'cat')]:
        yield 'exact', ['FT.CONFIG', 'SET', setting, value]
        yield 'exact', ['FT.CONFIG', 'GET', setting]
        yield 'exact', [*search, query, *order]
    for dialect in (1, 2, 3, 4):
        yield 'exact', ['FT.CONFIG', 'SET', 'DEFAULT_DIALECT', dialect]
        yield 'exact', [*search, '@n>=2', *order]
        yield 'exact', ['FT.AGGREGATE', 'i', '@n>=2', 'LOAD', 1, '@n']
    yield 'exact', ['FT.CONFIG', 'SET', 'DEFAULT_DIALECT', 1]
    yield 'exact', [*search, '@n>=2', *order, 'DIALECT', 2]
    for scorer in ('DOCSCORE', 'BM25STD.NORM', 'BM25STD.TANH', 'BM25STD'):
        yield 'exact', ['FT.CONFIG', 'SET', 'DEFAULT_SCORER', scorer]
        yield 'exact', [*search, 'hello', 'WITHSCORES', *order]
    for factor in (1, 8):
        yield 'exact', ['FT.CONFIG', 'SET', 'BM25STD_TANH_FACTOR', factor]
        yield 'exact', [*search, 'hello', 'WITHSCORES', 'SCORER', 'BM25STD.TANH', *order]
    for option in ('MAXSEARCHRESULTS', 'MAXAGGREGATERESULTS'):
        yield 'exact', ['FT.CONFIG', 'SET', option, 2]
        for suffix in ([], ['LIMIT', 0, 10], ['LIMIT', 0, 2], ['LIMIT', 1, 2],
                       ['LIMIT', 2, 1], ['LIMIT', 3, 1], ['LIMIT', 0, 0]):
            yield 'exact', [*search, '*', *order, *suffix]
            yield 'exact', ['FT.AGGREGATE', 'i', '*', 'LOAD', 1, '@n', *suffix]
            yield 'exact', ['FT.AGGREGATE', 'i', '*', 'GROUPBY', 1, '@g',
                            'REDUCE', 'COUNT', 0, 'AS', 'c', 'SORTBY', 1, '@g', *suffix]
        yield 'exact', ['FT.CONFIG', 'SET', option, -1]
        yield 'exact', ['FT.CONFIG', 'GET', option]
    yield 'exact', ['FT.CONFIG', 'SET', 'MAX_AGGREGATE_GROUPS', 2]
    yield 'exact', ['FT.AGGREGATE', 'i', '*', 'GROUPBY', 1, '@n', 'REDUCE', 'COUNT', 0]
    yield 'exact', ['FT.AGGREGATE', 'i', '*', 'GROUPBY', 1, '@g', 'REDUCE', 'COUNT', 0, 'SORTBY', 1, '@g']
    yield 'exact', ['FT.CONFIG', 'SET', 'INDEX_CURSOR_LIMIT', 0]
    yield 'exact', ['FT.AGGREGATE', 'i', '*', 'WITHCURSOR', 'COUNT', 1]
    yield 'exact', ['FT.CONFIG', 'SET', 'INDEX_CURSOR_LIMIT', 1]
    yield 'exact', ['FT.CONFIG', 'SET', 'CURSOR_MAX_IDLE', 5]
    yield 'cursor', ['FT.AGGREGATE', 'i', '*', 'WITHCURSOR', 'COUNT', 1]
    yield 'wait', []
    yield 'cursor', ['FT.CURSOR', 'READ', 'i', '<cursor>']
    # Tokenization settings affect documents when they are indexed, while query
    # stemming remains enabled. Alias writes force a catalog reload as well.
    yield 'exact', ['FT.CONFIG', 'SET', 'MINSTEMLEN', 10]
    yield 'exact', ['HSET', 'stem:long', 't', 'cats', 'n', 20, 'g', 'stem']
    yield 'exact', [*search, 'cat', *order]
    yield 'exact', ['FT.CONFIG', 'SET', 'MINSTEMLEN', 2]
    yield 'exact', ['HSET', 'stem:short', 't', 'cats', 'n', 21, 'g', 'stem']
    yield 'exact', ['FT.ALIASADD', 'alias', 'i']
    yield 'exact', [*search, 'cat', *order]
    yield 'exact', ['MULTI']
    yield 'exact', ['FT.CONFIG', 'SET', 'MINSTEMLEN', 10]
    yield 'exact', ['HSET', 'stem:exec-long', 't', 'cats', 'n', 22, 'g', 'stem']
    yield 'exact', ['FT.CONFIG', 'SET', 'MINSTEMLEN', 2]
    yield 'exact', ['HSET', 'stem:exec-short', 't', 'cats', 'n', 23, 'g', 'stem']
    yield 'exact', ['EXEC']
    yield 'exact', [*search, 'cat', *order]
    yield 'exact', ['FT.CONFIG', 'SET', 'MINSTEMLEN', 4]
    yield 'reopen', []
    yield 'exact', [*search, 'cat', *order]
    yield 'exact', [*search, 'cats', *order]
    yield 'exact', ['MULTI']
    yield 'exact', ['FT.CONFIG', 'SET', 'DEFAULT_DIALECT', 3]
    yield 'exact', ['FT.CONFIG', 'GET', 'DEFAULT_DIALECT']
    yield 'exact', ['EXEC']
    yield 'exact', ['FLUSHALL']
    yield 'exact', ['FT.CONFIG', 'GET', 'DEFAULT_DIALECT']


def exercise(oracle, candidate, protocol, mode, reopen, record):
    ids = [0, 0]
    for label, command in cases():
        if label == 'reopen':
            if candidate and mode:
                candidate = reopen()
            continue
        if label == 'wait':
            time.sleep(0.03)
            continue
        replies, requests, normalized = [], [], []
        for side, connection in enumerate((oracle, candidate) if candidate else (oracle,)):
            request = [ids[side] if arg == '<cursor>' else arg for arg in command]
            reply = connection.request(*request)
            if side == 0:
                settle_reference_index(connection, request, reply)
            replies.append(reply)
            requests.append(request)
            canonical = copy.deepcopy(reply)
            if label == 'cursor' and command[0] == 'FT.AGGREGATE' and reply[0] == '*':
                ids[side] = int(reply[1][1][1])
                canonical[1][1][1] = 'live cursor' if ids[side] else '0'
            if label == 'cursor' and reply[0] == '-':
                canonical[1] = canonical[1].replace(str(ids[side]), '<cursor>')
            normalized.append(canonical)
        equal = normalized[0] == normalized[1] if candidate else None
        record(replies[0], replies[1] if candidate else None, equal, requests=requests)


def main():
    compare_cases(__doc__, exercise)


if __name__ == '__main__':
    main()
