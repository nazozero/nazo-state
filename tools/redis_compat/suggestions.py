#!/usr/bin/env python3
"""Compare suggestion wire behavior, cross-load Redis dumps and reopen durable state."""
import argparse
from contextlib import ExitStack
import json
from pathlib import Path
from tempfile import TemporaryDirectory

from matrix import reference
from streams import server
from suggestion_cases import cases, randomized_cases
from wire import Connection


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--redis-server', required=True)
    parser.add_argument('--modules', required=True, type=Path)
    parser.add_argument('--candidate', required=True)
    parser.add_argument('--watch', action='store_true', help='Include module write-open WATCH semantics')
    parser.add_argument('--random-seed', type=int, default=7613)
    parser.add_argument('--random-steps', type=int, default=350)
    args = parser.parse_args()
    failed = 0
    observed = 0

    def record(mode, protocol, phase, request, expected, actual):
        nonlocal failed, observed
        equal = actual == expected
        failed += not equal
        observed += 1
        print(json.dumps(dict(mode=mode or 'memory', protocol=protocol, phase=phase,
                              request=[{'hex': x.hex()} if isinstance(x, bytes) else x for x in request],
                              reference=expected, candidate=actual, equal=equal)), flush=True)

    for mode in (None, 'sync-group'):
        for protocol in (2, 3):
            with ExitStack() as stack:
                directory = Path(stack.enter_context(TemporaryDirectory()))
                reference_port = stack.enter_context(reference(args, 'distribution'))
                oracle = Connection(reference_port, protocol)
                stack.callback(oracle.close)
                with server(args.candidate, directory, mode) as port:
                    actual = Connection(port, protocol)
                    try:
                        for phase, request in [*cases(protocol), *randomized_cases(protocol, args.random_steps, args.random_seed)]:
                            record(mode, protocol, phase, request, oracle.request(*request), actual.request(*request))
                        key = f'p{protocol}/suggest/random'
                        for codepoint in (0x1d800, 0x1f600, 0x10000, 0x10041):
                            request = ['FT.SUGADD', key + ':unicode', chr(codepoint), 3, 'PAYLOAD', 'data']
                            record(mode, protocol, 'supplementary Unicode before snapshots', request,
                                   oracle.request(*request), actual.request(*request))
                        for saved in (key, key + ':unicode'):
                            for source, target, name in ((oracle, actual, 'reference'), (actual, oracle, 'candidate')):
                                payload = source.request('DUMP', saved)
                                if payload[0] != '$' or payload[1] is None:
                                    record(mode, protocol, 'snapshot encoding', ['DUMP', saved], ['$', 'non-null'], payload)
                                    continue
                                payload = bytes.fromhex(payload[1])
                                copied = saved + ':' + name
                                expected = source.request('RESTORE', copied, 0, payload, 'REPLACE')
                                restored = target.request('RESTORE', copied, 0, payload, 'REPLACE')
                                record(mode, protocol, 'cross-load '+name, ['RESTORE', copied], expected, restored)
                                for prefix in ('', 'a', 'h', 'é', 'stras', 'σ', '中'):
                                    for fuzzy in ([], ['FUZZY']):
                                        request = ['FT.SUGGET', copied, prefix, 'WITHSCORES', 'WITHPAYLOADS', 'MAX', 100, *fuzzy]
                                        record(mode, protocol, 'cross-load '+name, request, oracle.request(*request), actual.request(*request))
                        if args.watch:
                            watch = key + ':watch'
                            reference_actor = Connection(reference_port, protocol)
                            candidate_actor = Connection(port, protocol)
                            try:
                                for wrapper in ('command', 'exec', 'lua'):
                                    phase = 'module write-open WATCH ' + wrapper
                                    for setup in (None, ['FT.SUGADD', watch, 'word', 1], ['SET', watch, 'string']):
                                        for mutation in [
                                            ['FT.SUGADD', watch, 'word', 1], ['FT.SUGADD', watch, '', 1],
                                            ['FT.SUGADD', watch, 'word', 'bad'], ['FT.SUGDEL', watch, 'missing'],
                                            ['FT.SUGADD', watch, 'word', 1, 'invalid'],
                                            ['FT.SUGADD', watch, 'word', 1, 'PAYLOAD'],
                                        ]:
                                            for request in [['DEL', watch], *([setup] if setup else []), ['WATCH', watch]]:
                                                record(mode, protocol, phase + ' observer', request,
                                                       oracle.request(*request), actual.request(*request))
                                            mutations = [mutation]
                                            if wrapper == 'exec':
                                                mutations = [['MULTI'], mutation, ['EXEC']]
                                            elif wrapper == 'lua':
                                                mutations = [['EVAL', 'return redis.pcall(unpack(ARGV))', 1, watch, *mutation]]
                                            for request in mutations:
                                                record(mode, protocol, phase + ' actor', request,
                                                       reference_actor.request(*request), candidate_actor.request(*request))
                                            for request in [['MULTI'], ['PING'], ['EXEC']]:
                                                record(mode, protocol, phase + ' observer', request,
                                                       oracle.request(*request), actual.request(*request))
                            finally:
                                reference_actor.close()
                                candidate_actor.close()
                    finally:
                        actual.close()
                if mode:
                    with server(args.candidate, directory, mode) as port:
                        actual = Connection(port, protocol)
                        try:
                            for suffix in ('', ':reference', ':candidate', ':unicode', ':unicode:reference', ':unicode:candidate'):
                                key = f'p{protocol}/suggest/random' + suffix
                                for request in [['TYPE', key], ['FT.SUGLEN', key],
                                                ['FT.SUGGET', key, '', 'WITHSCORES', 'WITHPAYLOADS', 'MAX', 100],
                                                ['FT.SUGGET', key, 'he', 'FUZZY', 'WITHSCORES', 'WITHPAYLOADS']]:
                                    record(mode, protocol, 'durable reopen', request,
                                           oracle.request(*request), actual.request(*request))
                        finally:
                            actual.close()
    print(json.dumps(dict(summary=True, observations=observed, differences=failed)))
    raise SystemExit(bool(failed))


if __name__ == '__main__':
    main()
