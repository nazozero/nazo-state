"""JSON.DEBUG admission and paths, retaining implementation-specific byte counts.

MEMORY reports each engine's own storage representation. Compare the complete
shape and nonnegative integer contract, and retain both original values rather
than counting a layout difference as exact Redis compatibility.
"""
from server_cases import help_shape
from contextlib import ExitStack
import json
from tempfile import TemporaryDirectory

from compat_support import comparison, module_parser
from search_diff import candidate_connection, reference_connection, request_pair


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
    args = module_parser(__doc__, server_type=str).parse_args()
    total = failed = diagnostics = 0
    with args.output.open('w') as output:
        for protocol in (2, 3):
            for mode in ((None, 'sync') if args.nazo_server else (None,)):
                with TemporaryDirectory() as directory, ExitStack() as stack:
                    oracle = reference_connection(stack, args, protocol)
                    candidate = candidate_connection(stack, args, directory, mode, protocol)
                    for diagnostic, command in cases():
                        expected, actual, exact = request_pair(oracle, candidate, command, settle=False)
                        valid = None
                        if candidate is not None:
                            valid = memory_shape(expected) == memory_shape(actual) if diagnostic else (
                                help_shape(command, expected) == help_shape(command, actual))
                            failed += not valid
                            diagnostics += diagnostic and not exact and valid
                        total += 1
                        output.write(json.dumps(dict(protocol=protocol, mode=mode or 'memory',
                            request=command, reference=expected, candidate=actual,
                            contract='own storage bytes' if diagnostic else 'Redis observable semantics',
                            matches_reference=exact, contract_satisfied=valid, **comparison(valid))) + '\n')
    print(json.dumps(dict(observations=total, checks=total if args.nazo_server else 0, contract_failures=failed,
                          storage_representation_differences=diagnostics)), flush=True)
    raise SystemExit(bool(failed))


if __name__ == '__main__':
    main()
