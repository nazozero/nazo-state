"""Shared RESP transcript checks for the Search differential suites."""
from contextlib import ExitStack, closing
import json
from pathlib import Path
from tempfile import TemporaryDirectory

from compat_support import comparison, module_parser
from servers import reference, settle_reference_index, server
from wire import Connection


def reference_connection(stack, args, protocol):
    port = stack.enter_context(reference(args, 'distribution'))
    return stack.enter_context(closing(Connection(port, protocol)))


def candidate_connection(stack, args, directory, mode, protocol):
    if not args.nazo_server:
        return None
    port = stack.enter_context(server(args.nazo_server, Path(directory), mode))
    return stack.enter_context(closing(Connection(port, protocol)))


def identity(value):
    return value


def request_pair(oracle, candidate, command, *, settle=True, normalize=identity):
    expected = oracle.request(*command)
    if settle:
        settle_reference_index(oracle, command, expected)
    if candidate is None:
        return expected, None, None
    actual = candidate.request(*command)
    return expected, actual, normalize(expected) == normalize(actual)


def cached(description, exercise, keys, *, verify=False):
    parser = module_parser(description, require_nazo=True)
    parser.add_argument('--reference-cache', type=Path, required=True)
    parser.add_argument('--modes', nargs='+', default=['memory', 'write', 'sync'])
    args = parser.parse_args()
    for name in ('redis_server', 'modules', 'nazo_server', 'reference_cache', 'output'):
        setattr(args, name, getattr(args, name).resolve())
    if args.reference_cache.exists():
        reference = json.loads(args.reference_cache.read_text())
    else:
        reference = [row for protocol in (2, 3) for row in exercise(args, 'redis', None, protocol)]
        if verify:
            repeated = (row for protocol in (2, 3) for row in exercise(args, 'redis', None, protocol))
            for first, second in zip(reference, repeated, strict=True):
                assert first == second, first['command']
        args.reference_cache.write_text(json.dumps(reference, indent=2) + '\n')
    checks = differences = 0
    with args.output.open('w') as output:
        for mode in args.modes:
            actual = (row for protocol in (2, 3) for row in exercise(args, 'nazo', None if mode == 'memory' else mode, protocol))
            for expected, observed in zip(reference, actual, strict=True):
                assert all(expected[key] == observed[key] for key in keys), (expected, observed)
                equal = expected['response'] == observed['response']
                checks += 1
                differences += not equal
                output.write(json.dumps(dict(mode=mode, equal=equal, expected=expected, actual=observed)) + '\n')
                output.flush()
    print(json.dumps(dict(checks=checks, differences=differences, output=str(args.output))))
    raise SystemExit(bool(differences))


def compare_cases(description, exercise):
    args = module_parser(description, server_type=str).parse_args()
    observations = differences = 0
    with args.output.open('w') as output:
        for protocol in (2, 3):
            for mode in ((None, 'sync') if args.nazo_server else (None,)):
                def record(expected, actual, equal, **context):
                    nonlocal observations, differences
                    observations += 1
                    differences += equal is False
                    print(json.dumps(dict(protocol=protocol, mode=mode or 'memory', **context,
                                          reference=expected, candidate=actual, **comparison(equal))),
                          file=output, flush=True)

                with TemporaryDirectory() as directory, ExitStack() as stack:
                    oracle = reference_connection(stack, args, protocol)
                    live = stack.enter_context(ExitStack())

                    def reopen():
                        live.close()
                        return candidate_connection(live, args, directory, mode, protocol)

                    exercise(oracle, reopen(), protocol, mode, reopen, record)
    print(json.dumps(dict(observations=observations, checks=observations if args.nazo_server else 0,
                         differences=differences)), flush=True)
    raise SystemExit(bool(differences))


def repeat(description, cases, normalizers=None):
    args = module_parser(description, server_type=str).parse_args()
    normalizers = normalizers or {}
    observations = differences = unstable = 0
    with args.output.open('w') as output:
        for protocol in (2, 3):
            for mode in ((None, 'sync') if args.nazo_server else (None,)):
                with TemporaryDirectory() as directory, ExitStack() as stack:
                    refs = [reference_connection(stack, args, protocol) for _ in range(2)]
                    candidate = candidate_connection(stack, args, directory, mode, protocol)
                    for command in cases():
                        expected, repeated = [connection.request(*command) for connection in refs]
                        for connection, reply in zip(refs, (expected, repeated)):
                            settle_reference_index(connection, command, reply)
                        actual = candidate.request(*command) if candidate else None
                        normalize = normalizers.get(command[0], identity)
                        stable = normalize(expected) == normalize(repeated)
                        equal = normalize(expected) == normalize(actual) if candidate else None
                        observations += 1
                        differences += equal is False
                        unstable += not stable
                        output.write(json.dumps(dict(protocol=protocol, mode=mode or 'memory',
                            request=[{'hex': value.hex()} if isinstance(value, bytes) else value for value in command],
                            reference=expected, repeat=repeated, candidate=actual,
                            stable=stable, **comparison(equal))) + '\n')
                    output.flush()
    print(json.dumps(dict(observations=observations, checks=observations if args.nazo_server else 0,
                         differences=differences,
                         reference_unstable=unstable)), flush=True)
    raise SystemExit(bool(differences or unstable))
