"""Dialect-specific text field masks and Boolean scope over real RESP.

Two independently populated Redis 8.12 processes establish the reference.
Unique numeric sorting makes hit membership/order deterministic. Raw replies,
including types and errors, are retained without normalization. With no candidate,
this records reference evidence and reports zero candidate comparisons.
"""
import argparse
from contextlib import ExitStack, closing
import json
from pathlib import Path
from tempfile import TemporaryDirectory

from matrix import reference, settle_reference_index
from streams import server
from wire import Connection


QUERIES = [
    '@none:hello', '@none:-hello', '@none:~hello', '@none:(-hello)', '@none:(~hello)',
    '@none:*', '@none:(*)', '-@none:hello', '~@none:hello', '@none:"hello world"',
    '@none:(hello|world)', '@t:(@none:hello|world)', '@none:(@t:hello)', '@t|none:hello',
    '@t:hello world', '@t:hello|world', '@t:hello world|other', '@t:hello|world other',
    '@t:hello @u:world', '@t:hello|@u:world', '(@t:hello)|world', '@t:(hello)|world', '@t:(hello) world',
    '@none:hello|world', '@none:~hello world', '@none:-hello world', '@none:hello -world',
    '@t:hello -world', '-hello world', '~hello world', '-hello|world', 'hello -world other',
    '@t:(@u:hello)', '@t:@u:hello', '@t:(hello @u:world)', '@t:(hello|@u:world)',
    '@t:(@n:[1 3])', '@t:(hello @n:[1 3])',
    '@n:hello', '@n|t:hello', '@t|n:hello', '@n|none:hello', '@t|none|n:hello', '@none|n:hello',
    '@u|t:hello', '@t|t:hello', '@none|t:hello',
    '@t:(-hello world)', '@t:(~hello world)', '@t:-(hello world)', '@t:~(hello world)', '-@t:hello world',
    '@t:*', '@t:(*)', '@t:(hello *)', '@n:(@t:hello)', '@n|t:(@u:hello)',
    '@t|missing:hello', r'@long\-name|missing\:name:hello',
]

def cases():
    yield ['FT.CREATE', 'scope', 'STOPWORDS', 0, 'SCHEMA',
           't', 'TEXT', 'NOSTEM', 'u', 'TEXT', 'NOSTEM',
           'long-name', 'TEXT', 'NOSTEM', 'n', 'NUMERIC', 'SORTABLE', 'tag', 'TAG']
    for key, text, other, number in [
            ('a', 'hello', 'world', 1), ('b', 'world', 'hello', 2),
            ('c', 'hello world', 'other', 3), ('d', 'other', 'world', 4)]:
        yield ['HSET', key, 't', text, 'u', other, 'n', number,
               'tag', text, 'long-name', text]
    for dialect in (1, 2, 3, 4):
        for query in QUERIES:
            yield ['FT.SEARCH', 'scope', query, 'NOCONTENT', 'SORTBY', 'n', 'ASC',
                   'DIALECT', dialect]
            yield ['FT.EXPLAIN', 'scope', query, 'DIALECT', dialect]


def observation(first, second, candidate):
    stable = first == second
    equal = first == candidate if stable and candidate is not None else None
    return dict(reference=first, repeat=second, candidate=candidate,
                reference_stable=stable, equal=equal,
                comparison=('reference-only' if candidate is None else
                            'reference-unstable' if not stable else
                            'matched' if equal else 'stable-difference'))


def binary_argument(value):
    if isinstance(value, bytes):
        return {'hex': value.hex()}
    raise TypeError(f'unsupported observation value: {type(value).__name__}')


def request_identity(command):
    return json.dumps(command, default=binary_argument, sort_keys=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--redis-server', required=True)
    parser.add_argument('--modules', required=True, type=Path)
    parser.add_argument('--candidate')
    parser.add_argument('--reference-cache', type=Path,
                        help='reuse an exact reference-only JSONL receipt, preserving both raw reference replies')
    parser.add_argument('--output', required=True, type=Path)
    args = parser.parse_args()
    args.redis_server = str(Path(args.redis_server).resolve())
    args.modules = args.modules.resolve()
    if args.candidate:
        args.candidate = str(Path(args.candidate).resolve())
    cached = None
    if args.reference_cache:
        rows = [json.loads(line) for line in args.reference_cache.read_text().splitlines()]
        cached = {(row['protocol'], request_identity(row['request'])): row for row in rows}
        assert len(cached) == len(rows), 'duplicate cached reference request'
    observations = checks = matches = differences = unstable = 0
    with args.output.open('w') as output:
        for protocol in (2, 3):
            for mode in ((None, 'sync-group') if args.candidate else (None,)):
                with TemporaryDirectory() as directory, ExitStack() as stack:
                    references = [] if cached is not None else [stack.enter_context(closing(Connection(stack.enter_context(
                        reference(args, 'distribution')), protocol))) for _ in range(2)]
                    candidate = None if not args.candidate else stack.enter_context(closing(Connection(
                        stack.enter_context(server(args.candidate, Path(directory), mode)), protocol)))
                    for command in cases():
                        if cached is not None:
                            previous = cached[(protocol, request_identity(command))]
                            first, second = previous['reference'], previous['repeat']
                        else:
                            first, second = [connection.request(*command) for connection in references]
                        for connection, reply in zip(references, (first, second)):
                            settle_reference_index(connection, command, reply)
                        actual = candidate.request(*command) if candidate else None
                        row = observation(first, second, actual)
                        observations += 1
                        unstable += not row['reference_stable']
                        checks += row['equal'] is not None
                        matches += row['equal'] is True
                        differences += row['equal'] is False
                        output.write(json.dumps(dict(protocol=protocol, mode=mode or 'memory',
                                                     request=command, **row), default=binary_argument) + '\n')
                    output.flush()
    print(json.dumps(dict(mode='comparison' if args.candidate else 'reference-only',
                         observations=observations, candidate_checks=checks, matches=matches,
                         differences=differences, reference_unstable=unstable)), flush=True)
    raise SystemExit(1 if differences else 2 if unstable else 0)


if __name__ == '__main__':
    main()
