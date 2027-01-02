#!/usr/bin/env python3
"""Compare actual command/error counters across family-cache transitions.

Keep the complete wire replies, while comparing command identity and integer
counts independently of timing samples and nondeterministic client IDs. An
existing reference cache is extended only for missing cases/protocols.
"""
import argparse
from contextlib import closing
import json
from pathlib import Path
from tempfile import TemporaryDirectory

from compat_support import match_observations
from persistence import plain, redis_server
from servers import server
from wire import Connection


CASES = [
    ('client-known-first', ['client'], [('CLIENT', 'ID'), ('CLIENT', 'GETNAME')], False),
    ('client-unknown-first', ['client'], [('CLIENT', 'NO-SUCH-SUBCOMMAND'), ('CLIENT', 'ID'), ('CLIENT', 'GETNAME')], False),
    ('client-missing-first', ['client'], [('CLIENT',), ('CLIENT', 'ID'), ('CLIENT', 'GETNAME')], False),
    ('config-unknown-first', ['config'], [('CONFIG', 'NO-SUCH-SUBCOMMAND'), ('CONFIG', 'GET', 'timeout'), ('CONFIG', 'SET', 'timeout', 0)], False),
    ('acl-unknown-first', ['acl'], [('ACL', 'NO-SUCH-SUBCOMMAND'), ('ACL', 'WHOAMI'), ('ACL', 'USERS')], False),
    ('command-unknown-first', ['command'], [('COMMAND', 'NO-SUCH-SUBCOMMAND'), ('COMMAND', 'COUNT')], False),
    ('top-level-core', ['get', 'set'], [('SET', 'core', 'value'), ('GET', 'core'), ('gEt', 'absent')], True),
    ('top-level-module', ['bf.add', 'bf.exists'], [('BF.ADD', 'bloom', 'a'), ('bf.add', 'bloom', 'b'), ('BF.EXISTS', 'bloom', 'a')], True),
    ('top-level-search', ['ft._list', 'ft.search'], [('FT._LIST',), ('fT._lIsT',), ('FT.SEARCH', 'missing-index', '*')], True),
    ('unknown-errorstats', ['client'], [('CLIENT', 'NO-SUCH-SUBCOMMAND')], True),
    ('bare-parent-errorstats', ['client'], [('CLIENT',)], True),
    ('bare-command-valid', ['command'], [('COMMAND',), ('COMMAND', 'COUNT')], True),
    ('client-empty-then-bare', ['client'], [('CLIENT', ''), ('CLIENT',)], True),
    ('client-bare-then-empty', ['client'], [('CLIENT',), ('CLIENT', '')], True),
    ('command-empty-then-bare', ['command'], [('COMMAND', ''), ('COMMAND',)], True),
    ('command-bare-then-empty', ['command'], [('COMMAND',), ('COMMAND', '')], True),
]


def projection(row):
    result = dict(counts=row['counts'])
    if 'errors' in row:
        result['errors'] = row['errors']
    return result


def observe(port, protocol, cases=CASES):
    rows = []
    with closing(Connection(port, protocol)) as client:
        for case, prefixes, commands, errors in cases:
            assert client.request('CONFIG', 'RESETSTAT') == ['+', 'OK']
            replies = [dict(command=command, response=client.request(*command)) for command in commands]
            raw = client.request('INFO', 'COMMANDSTATS')
            counts = {}
            for line in plain(raw).splitlines():
                if not line.startswith('cmdstat_'):
                    continue
                name, values = line.split(':', 1)
                if any(name.lower() == 'cmdstat_' + prefix or name.lower().startswith('cmdstat_' + prefix + '|') for prefix in prefixes):
                    counts[name] = {key:int(value) for key, value in (item.split('=', 1) for item in values.split(','))
                                    if key in ('calls', 'rejected_calls', 'failed_calls')}
            row = dict(case=case, protocol=protocol, responses=replies, stats_response=raw, counts=counts)
            if errors:
                row['error_response'] = client.request('INFO', 'ERRORSTATS')
                row['errors'] = dict(line.split(':', 1) for line in plain(row['error_response']).splitlines()
                                     if line.startswith('errorstat_'))
            rows.append(row)
    return rows


def key(row):
    return row['case'], row['protocol']


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--redis-server', type=Path, required=True)
    parser.add_argument('--modules', type=Path, required=True)
    parser.add_argument('--candidate', type=Path)
    parser.add_argument('--reference-cache', type=Path, required=True)
    parser.add_argument('--output', type=Path, required=True)
    parser.add_argument('--reference-only', action='store_true')
    args = parser.parse_args()
    args.redis_server = args.redis_server.resolve()
    args.modules = args.modules.resolve()
    if args.candidate:
        args.candidate = args.candidate.resolve()
    reference = json.loads(args.reference_cache.read_text()) if args.reference_cache.exists() else []
    indexed = {key(row): row for row in reference}
    assert len(indexed) == len(reference), 'duplicate reference case'
    missing = {protocol:[case for case in CASES if (case[0], protocol) not in indexed] for protocol in (2, 3)}
    if any(missing.values()):
        with TemporaryDirectory(prefix='diagnostics-families-reference-') as temporary, redis_server(args, Path(temporary)) as port:
            for protocol, cases in missing.items():
                if cases:
                    reference.extend(observe(port, protocol, cases))
        args.reference_cache.write_text(json.dumps(reference, indent=2) + '\n')
        indexed = {key(row): row for row in reference}
        assert len(indexed) == len(reference), 'duplicate refreshed reference case'
    required = {p: {(case, p): indexed[case, p] for case, *_ in CASES} for p in (2, 3)}
    if args.reference_only:
        print(json.dumps(dict(reference_observations=len(reference), cache=str(args.reference_cache))))
        return
    assert args.candidate is not None, '--candidate is required for comparison'
    checks = differences = 0
    with args.output.open('w') as output, TemporaryDirectory(prefix='diagnostics-families-candidate-') as temporary, server(args.candidate, Path(temporary)) as port:
        for protocol in (2, 3):
            for expected, actual in match_observations(required[protocol], observe(port, protocol), key):
                assert [list(r['command']) for r in expected['responses']] == [list(r['command']) for r in actual['responses']], actual['case']
                equal = projection(expected) == projection(actual)
                checks += 1
                differences += not equal
                output.write(json.dumps(dict(equal=equal, expected=expected, actual=actual)) + '\n')
                output.flush()
        summary = dict(checks=checks, differences=differences, output=str(args.output))
        output.write(json.dumps(dict(summary=True, **summary)) + '\n')
    print(json.dumps(summary))
    raise SystemExit(bool(differences))


if __name__ == '__main__':
    main()
