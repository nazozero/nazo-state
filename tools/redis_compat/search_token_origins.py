"""Original punctuation markers and generated search terms share posting bytes.

Verify their actual scores, frequencies and document lengths, with and without
stemming and integer field weights. EXPLAINSCORE exposes average document length;
FT.INFO's allocation/posting gauges retain each implementation's actual values.
"""
import argparse
from contextlib import ExitStack, closing
import json
from pathlib import Path
from tempfile import TemporaryDirectory

from matrix import reference, settle_reference_index
from search_info import normalize
from streams import server
from wire import Connection


def commands():
 for nostem in (False,True):
  for weight in (1,5):
   yield ['FLUSHALL']
   yield ['FT.CREATE','i','STOPWORDS',0,'SCHEMA','t','TEXT','WEIGHT',weight,*(['NOSTEM'] if nostem else []),'n','NUMERIC','SORTABLE']
   yield ['FT.SYNUPDATE','i','grp','running','jogging']
   for n,t in enumerate(['hello',r'\+hello',r'\<hello',r'\~grp',r'\+\@grp','running','jogging','hello hello']):
    yield ['HSET',f'd:{n}','t',t,'n',n]
   yield ['FT.INFO','i']
   for q in [r'@t:"hello"',r'@t:"\+hello"',r'@t:"\<hello"',r'@t:"\~grp"',r'@t:"\+\@grp"','@t:*grp','@t:*ello']:
    for extra in ([],['EXPLAINSCORE']):
     yield ['FT.SEARCH','i',q,'WITHSCORES','NOCONTENT','SORTBY','n','ASC',*extra,'DIALECT',2]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--redis-server', required=True)
    parser.add_argument('--modules', type=Path, required=True)
    parser.add_argument('--candidate')
    parser.add_argument('--output', type=Path, required=True)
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
                    for command in commands():
                        expected, repeated = [connection.request(*command) for connection in refs]
                        for connection, reply in zip(refs, (expected, repeated)):
                            settle_reference_index(connection, command, reply)
                        actual = candidate.request(*command) if candidate else expected
                        comparison = normalize if command[0] == 'FT.INFO' else lambda value: value
                        stable = comparison(expected) == comparison(repeated)
                        equal = comparison(expected) == comparison(actual)
                        observations += 1
                        differences += not equal
                        unstable += not stable
                        output.write(json.dumps(dict(protocol=protocol, mode=mode or 'memory',
                            request=command, reference=expected, repeat=repeated,
                            candidate=actual, stable=stable, equal=equal)) + '\n')
                    output.flush()
    print(json.dumps(dict(observations=observations, differences=differences,
                         reference_unstable=unstable)), flush=True)
    raise SystemExit(bool(differences or unstable))


if __name__ == '__main__':
    main()
