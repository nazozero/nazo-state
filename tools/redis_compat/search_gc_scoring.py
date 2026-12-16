"""Record live BM25 and Redis's GC-dependent historical document frequencies.

The candidate must equal a fresh reference index and the same reference index
once its background collector has run. Scores observed before GC are retained
as differences, not passed off as exact wire compatibility.
"""
import argparse
from contextlib import ExitStack, closing
import json
from pathlib import Path
from tempfile import TemporaryDirectory
import time

from matrix import reference, settle_reference_index
from streams import server
from wire import Connection


SCHEMA = ['PREFIX', 1, 'w:', 'SCHEMA', 't', 'TEXT', 'WEIGHT', 2,
          'u', 'TEXT', 'WEIGHT', 7, 'plain', 'TEXT', 'NOSTEM']
QUERIES = ['hello', '@t:hello', '@u:hello', 'hello hello', 'hello|world']


def scenario(oracle, candidate, record):
    def reference_call(*command):
        response = oracle.request(*command)
        settle_reference_index(oracle, command, response)
        record(dict(kind='reference-command', request=command, response=response))
        return response

    def both(*command):
        expected = reference_call(*command)
        actual = candidate.request(*command)
        record(dict(kind='command', request=command, reference=expected,
                    candidate=actual, equal=expected == actual))
        if expected != actual:
            raise AssertionError(('setup', command, expected, actual))

    reference_call('FT.CONFIG', 'SET', 'FORK_GC_RUN_INTERVAL', 1)
    reference_call('FT.CONFIG', 'SET', 'FORK_GC_CLEAN_THRESHOLD', 0)
    both('FLUSHALL')
    both('FT.CREATE', 'weighted', *SCHEMA)
    for key, text, other in [('a', 'hello world', 'hello hello'), ('b', 'hello', 'running worlds'),
                              ('c', 'world', 'hello'), ('d', 'running', 'world world'), ('e', 'other', 'other')]:
        both('HSET', 'w:' + key, 't', text, 'u', other, 'plain', text)
    both('DEL', 'w:c')
    both('HSET', 'w:a', 't', 'absent', 'u', 'running')

    def queries(connection, name):
        return [connection.request('FT.SEARCH', name, query, 'WITHSCORES', 'NOCONTENT', 'DIALECT', 2)
                for query in QUERIES]

    before = queries(oracle, 'weighted')
    actual = queries(candidate, 'weighted')
    both('FT.CREATE', 'fresh', *SCHEMA)
    baseline = queries(oracle, 'fresh')
    candidate_fresh = queries(candidate, 'fresh')
    for query, observed, result, fresh, rebuilt in zip(QUERIES, before, actual, baseline, candidate_fresh):
        record(dict(kind='before-gc', query=query, reference=observed, candidate=result,
                    fresh_reference=fresh, fresh_candidate=rebuilt, exact=observed == result))
    if actual != baseline or candidate_fresh != baseline:
        raise AssertionError('live index disagrees with fresh BM25')
    deadline = time.monotonic() + 10
    after = before
    while after != baseline and time.monotonic() < deadline:
        time.sleep(.1)
        after = queries(oracle, 'weighted')
        record(dict(kind='gc-poll', reference=after))
    record(dict(kind='after-gc', reference=after, candidate=actual, fresh_reference=baseline,
                history_changed=before != after, equal=after == actual,
                reference_info=reference_call('FT.INFO', 'weighted')))
    if after != baseline:
        raise AssertionError('reference garbage collection did not converge')
    return sum(before_score != actual_score for before_score, actual_score in zip(before, actual))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--redis-server', required=True)
    parser.add_argument('--modules', required=True, type=Path)
    parser.add_argument('--candidate', required=True)
    parser.add_argument('--output', required=True, type=Path)
    args = parser.parse_args()
    total = historical_differences = 0
    with args.output.open('w') as output:
        for protocol in (2, 3):
            for mode in (None, 'sync-group'):
                with TemporaryDirectory() as directory, ExitStack() as stack:
                    oracle = stack.enter_context(closing(Connection(stack.enter_context(reference(args, 'distribution')), protocol)))
                    candidate = stack.enter_context(closing(Connection(stack.enter_context(server(args.candidate, Path(directory), mode)), protocol)))
                    def record(row):
                        output.write(json.dumps(dict(protocol=protocol, mode=mode or 'memory', **row)) + '\n')
                        output.flush()
                    historical_differences += scenario(oracle, candidate, record)
                    total += 1
    print(json.dumps(dict(scenarios=total, live_and_collected_reference_agree=True,
                          gc_dependent_raw_differences=historical_differences)), flush=True)


if __name__ == '__main__':
    main()
