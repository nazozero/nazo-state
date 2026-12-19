"""JSON.DEBUG admission and paths, retaining implementation-specific byte counts.

MEMORY reports each engine's own storage representation. Compare the complete
shape and nonnegative integer contract, and retain both original values rather
than counting a layout difference as exact Redis compatibility.
"""
from server_cases import help_shape
import argparse
from contextlib import ExitStack, closing
import json
from pathlib import Path
from tempfile import TemporaryDirectory

from matrix import reference
from streams import server
from wire import Connection


def cases():
    yield False, ['FLUSHALL']
    yield False, ['JSON.DEBUG']
    yield False, ['JSON.DEBUG', 'HELP']
    yield False, ['JSON.DEBUG', 'HELP', 'ignored']
    yield False, ['JSON.DEBUG', 'MEMORY']
    yield False, ['JSON.DEBUG', 'BOGUS', 'key']
    yield False, ['SET', 'wrong', 'string']
    for path in ('.', '$', '$.missing', '$.bad['):
        yield False, ['JSON.DEBUG', 'MEMORY', 'absent', path]
        yield False, ['JSON.DEBUG', 'MEMORY', 'wrong', path]
    for value in (None, True, 0, 1.25, 'hello', [], [1, 2, 300],
                  {'a': [1, 2, {'b': 'hello'}], 'x': {}, 'nil': None},
                  {'nested/key': [0.1, 0.2], '~': [1, 2]}):
        yield False, ['JSON.SET', 'j', '$', json.dumps(value), 'FPHA', 'FP16']
        for path in (None, '.', '$', '$.*', '.a', '$.a', '$.a[*]',
                     '.missing', '$.missing', '$.bad['):
            command = ['JSON.DEBUG', 'MEMORY', 'j']
            if path is not None:
                command.append(path)
            yield True, command
        yield True, ['JSON.DEBUG', 'memory', 'j', '$', 'ignored']
    yield False, ['DEL', 'j']
    yield False, ['JSON.DEBUG', 'MEMORY', 'j']


def memory_shape(reply):
    if reply[0] == ':':
        assert int(reply[1]) >= 0, reply
        return [':', 'engine storage bytes']
    if reply[0] == '*':
        return ['*', [memory_shape(value) for value in reply[1]]]
    return reply


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--redis-server', required=True)
    parser.add_argument('--modules', required=True, type=Path)
    parser.add_argument('--candidate')
    parser.add_argument('--output', required=True, type=Path)
    args = parser.parse_args()
    total = failed = diagnostics = 0
    with args.output.open('w') as output:
        for protocol in (2, 3):
            for mode in ((None, 'sync') if args.candidate else (None,)):
                with TemporaryDirectory() as directory, ExitStack() as stack:
                    oracle = stack.enter_context(closing(Connection(stack.enter_context(
                        reference(args, 'distribution')), protocol)))
                    candidate = None if not args.candidate else stack.enter_context(closing(Connection(
                        stack.enter_context(server(args.candidate, Path(directory), mode)), protocol)))
                    for diagnostic, command in cases():
                        expected = oracle.request(*command)
                        actual = candidate.request(*command) if candidate else expected
                        exact = expected == actual
                        valid = memory_shape(expected) == memory_shape(actual) if diagnostic else (
                            help_shape(command, expected) == help_shape(command, actual))
                        total += 1
                        failed += not valid
                        diagnostics += diagnostic and not exact and valid
                        output.write(json.dumps(dict(protocol=protocol, mode=mode or 'memory',
                            request=command, reference=expected, candidate=actual,
                            contract='own storage bytes' if diagnostic else 'Redis observable semantics',
                            matches_reference=exact, contract_satisfied=valid)) + '\n')
    print(json.dumps(dict(observations=total, contract_failures=failed,
                          storage_representation_differences=diagnostics)), flush=True)
    raise SystemExit(bool(failed))


if __name__ == '__main__':
    main()
