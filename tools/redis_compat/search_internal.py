"""Internal Search aliases: real disabled gate and configuration effects."""
from server_cases import help_shape
import argparse
from contextlib import ExitStack, closing
import json
from pathlib import Path
from tempfile import TemporaryDirectory

from matrix import reference
from streams import server
from wire import Connection


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--redis-server', required=True)
    parser.add_argument('--modules', required=True, type=Path)
    parser.add_argument('--candidate', required=True)
    parser.add_argument('--output', required=True, type=Path)
    args = parser.parse_args()
    total = differences = 0
    with args.output.open('w') as output:
        for protocol in [2, 3]:
            for mode in [None, 'sync']:
                with TemporaryDirectory() as directory, ExitStack() as stack:
                    oracle = stack.enter_context(closing(Connection(stack.enter_context(reference(args, 'distribution')), protocol)))
                    candidate = stack.enter_context(closing(Connection(stack.enter_context(server(args.candidate, Path(directory), mode)), protocol)))
                    help_reply = oracle.request('_FT.DEBUG', 'HELP')
                    names = [bytes.fromhex(name[1]).decode() for name in help_reply[1]]
                    cases = [['_ft.debug'], ['_FT.DEBUG', 'HELP'], ['_FT.DEBUG', 'HELP', 'extra'],
                             ['_FT.DEBUG', 'unknown']]
                    cases.extend([['_FT.DEBUG', name] for name in names])
                    for command in ['FT.CONFIG', '_FT.CONFIG']:
                        for suffix in [[], ['SET'], ['GET'], ['HELP'], ['SET', 'MINPREFIX'], ['SET', 'unknown'],
                                       ['SET', 'unknown', 1], ['SET', 'MINPREFIX', 3, 'extra'],
                                       ['GET', 'MINPREFIX'], ['GET', 'MINPREFIX', 'extra'],
                                       ['HELP', 'MINPREFIX', 'extra'], ['unknown'], ['SET', 'MINPREFIX', 2]]:
                            cases.append([command, *suffix])
                    for command in cases:
                        expected = oracle.request(*command)
                        actual = candidate.request(*command)
                        total += 1
                        equal = help_shape(command, expected) == help_shape(command, actual)
                        differences += not equal
                        output.write(json.dumps(dict(protocol=protocol, mode=mode or 'memory', request=command,
                                                     reference=expected, candidate=actual, equal=equal)) + '\n')
                        output.flush()
    print(json.dumps(dict(observations=total, differences=differences)), flush=True)
    if differences:
        raise SystemExit(1)


if __name__ == '__main__':
    main()
