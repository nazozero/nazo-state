"""List/sorted-pop expiry follows actual lookup order, including command errors."""
import argparse
import json
from pathlib import Path
from tempfile import TemporaryDirectory

from hash_expiry import reference
from list_move_expiry import cases as move_cases
from streams import server
from tracking_expiry import KEY, suite


SCOPES = ('direct', 'exec', 'lua', 'exec-lua')
GROUPS = ('source', 'same-key', 'target', 'error', 'tail', 'large')


def seed(script):
    return ('EVAL', script + ";return {ok='OK'}", 0)


def moves(source, target):
    for scope, command in move_cases():
        yield scope, (command[0], source, target, *command[3:])


def plan(group):
    if group in ('source', 'same-key'):
        target = KEY if group == 'same-key' else 'move:other'
        return [], list(moves(KEY, target)), True
    if group == 'target':
        return [seed("redis.call('RPUSH','move:ready','a','b')")], list(moves('move:ready', KEY)), True
    if group == 'error':
        commands = [
            ('BLPOP', KEY, 'move:wrong', '.001'),
            ('BRPOP', KEY, 'move:wrong', '.001'),
            ('LMPOP', 2, KEY, 'move:wrong', 'LEFT'),
            ('BLMPOP', '.001', 2, KEY, 'move:wrong', 'RIGHT'),
            ('BZPOPMIN', KEY, 'move:wrong', '.001'),
            ('BZMPOP', '.001', 2, KEY, 'move:wrong', 'MAX'),
        ]
        return [('SET', 'move:wrong', 'wrongtype')], [(s, c) for c in commands for s in SCOPES], True
    if group == 'tail':
        setup = [seed("redis.call('RPUSH','move:ready','a','b');redis.call('ZADD','move:sorted',1,'one',2,'two')")]
        commands = [
            ('BLPOP', 'move:ready', KEY, '.001'),
            ('LMPOP', 2, 'move:ready', KEY, 'LEFT'),
            ('BZPOPMIN', 'move:sorted', KEY, '.001'),
            ('BZMPOP', '.001', 2, 'move:sorted', KEY, 'MIN'),
        ]
        return setup, [(s, c) for c in commands for s in SCOPES], False
    if group == 'large':
        # The 65th lookup expires. The 128-key variant then reaches WRONGTYPE,
        # so an error must retain that expiry without truncating a u64 mask.
        missing = tuple(f'move:missing:{i:03}' for i in range(64))
        commands = []
        for count in (65, 128):
            keys = (*missing, KEY)
            if count == 128:
                keys += ('move:wrong', *(f'move:later:{i:03}' for i in range(62)))
            commands.extend([('LMPOP', count, *keys, 'LEFT'), ('BLPOP', *keys, '.001')])
        return [('SET', 'move:wrong', 'wrongtype')], [(s, c) for c in commands for s in SCOPES], True
    raise ValueError(group)


def exercise(port, version, group):
    setup, cases, _ = plan(group)
    return suite(port, version, setup=setup, test_cases=cases)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--redis-server', required=True)
    parser.add_argument('--nazo-server')
    parser.add_argument('--groups', default=','.join(GROUPS))
    parser.add_argument('--protocols', default='2,3')
    parser.add_argument('--modes', default='memory,write-group,sync-group')
    parser.add_argument('--reference-json', type=Path,
                        help='Reuse an earlier reference run of these exact groups and protocols')
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    groups = args.groups.split(',')
    versions = [int(v) for v in args.protocols.split(',')]
    expected = {}
    if args.reference_json:
        for line in args.reference_json.read_text().splitlines():
            row = json.loads(line)
            if row['implementation'] == 'redis':
                expected[row['protocol'], row['group']] = row['observations']
        assert all((version, group) in expected for version in versions for group in groups)
        for version in versions:
            for group in groups:
                labels = [[scope, list(command)] for scope, command in plan(group)[1]]
                assert [row[0] for row in expected[version, group] if row[1] == 'reply'] == labels
    checks = differences = 0
    with args.output.open('w') as output:
        if not expected:
            with reference(args) as port:
                for version in versions:
                    for group in groups:
                        rows = exercise(port, version, group)
                        publishes = plan(group)[2]
                        assert all(bool(row[2]) == publishes for row in rows
                                   if row[1] == 'expiry publication'), (version, group)
                        expected[version, group] = rows
                        print(json.dumps(dict(implementation='redis', protocol=version,
                                              group=group, observations=rows)), file=output, flush=True)
        else:
            for version in versions:
                for group in groups:
                    print(json.dumps(dict(implementation='redis', protocol=version, group=group,
                                          observations=expected[version, group],
                                          reused_from=str(args.reference_json))), file=output, flush=True)
        if args.nazo_server:
            for mode in args.modes.split(','):
                with TemporaryDirectory() as directory, server(
                        args.nazo_server, Path(directory), None if mode == 'memory' else mode,
                        ['--enable-debug-command', 'yes']) as port:
                    for version in versions:
                        for group in groups:
                            rows = exercise(port, version, group)
                            diff = [dict(reference=want, candidate=got)
                                    for want, got in zip(expected[version, group], rows, strict=True)
                                    if want != got]
                            checks += len(rows)
                            differences += len(diff)
                            print(json.dumps(dict(implementation=mode, protocol=version, group=group,
                                                  observations=rows, differences=diff)),
                                  file=output, flush=True)
        print(json.dumps(dict(checks=checks, differences=differences)), flush=True)
    raise SystemExit(bool(differences))


if __name__ == '__main__':
    main()
