"""Exact computed JSON reads over TCP, transactions, scripts and durable reopen."""
import argparse
from contextlib import closing
import json
from pathlib import Path
import tempfile

from json_projection_cases import cases
from matrix import reference
from streams import server
from wire import Connection


def run(port, protocol, case_factory=cases, extra_behavior=None):
    with closing(Connection(port, protocol)) as connection:
        rows = [(label, command, connection.request(*command)) for label, command in case_factory(protocol)]
    if extra_behavior is not None:
        rows.extend(extra_behavior(port, protocol))
    return rows


def main(case_factory=cases, extra_behavior=None, recovery_queries=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--redis-server', required=True)
    parser.add_argument('--modules', required=True, type=Path)
    parser.add_argument('--nazo-server')
    parser.add_argument('--output', required=True, type=Path)
    args = parser.parse_args()
    observations = differences = 0
    with args.output.open('w') as output:
        def compare(protocol, mode, expected, actual):
            nonlocal observations, differences
            for (label, command, left), (other, request, right) in zip(expected, actual, strict=True):
                assert (label, command) == (other, request)
                equal = left == right
                observations += 1
                differences += not equal
                output.write(json.dumps(dict(resp=protocol, mode=mode, case=label,
                    request=command, expected=left, actual=right, equal=equal)) + '\n')
            output.flush()
        for protocol in (2, 3):
            with reference(args, 'distribution') as port:
                expected = run(port, protocol, case_factory, extra_behavior)
                with closing(Connection(port, protocol)) as connection:
                    recovery = [(label, command, connection.request(*command)) for label, command in recovery_queries or (
                        ('JSON projection recovery', ('JSON.GET', 'json:projection', '$.arr.sum()')),
                        ('JSON projection recovery', ('JSON.GET', 'json:projection', '$.obj.keys()')),
                        ('JSON projection recovery', ('JSON.RESP', 'json:projection', '$.arr.append(9)')))]
            if not args.nazo_server:
                compare(protocol, 'reference', expected, expected)
                continue
            for mode in (None, 'sync'):
                with tempfile.TemporaryDirectory() as directory:
                    with server(args.nazo_server, Path(directory), mode) as port:
                        actual = run(port, protocol, case_factory, extra_behavior)
                    compare(protocol, mode or 'memory', expected, actual)
                    if mode:
                        with server(args.nazo_server, Path(directory), mode) as port, closing(Connection(port, protocol)) as connection:
                            actual = [(label, command, connection.request(*command)) for label, command, _ in recovery]
                        compare(protocol, 'durable reopen', recovery, actual)
    print(json.dumps(dict(observations=observations, differences=differences)), flush=True)
    assert differences == 0


if __name__ == '__main__':
    main()
