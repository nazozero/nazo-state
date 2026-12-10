"""A failed list move leaves an unvisited expired destination unobserved."""
import argparse
import json
from pathlib import Path
from tempfile import TemporaryDirectory

from hash_expiry import reference
from streams import server
from tracking_expiry import KEY, suite


def cases():
    source = 'move:unready'
    commands = (
        ('LMOVE', source, KEY, 'LEFT', 'RIGHT'),
        ('RPOPLPUSH', source, KEY),
        ('LMOVEM', source, KEY, 'LEFT', 'RIGHT', 'EXACTLY', 2, 'BULK'),
        ('BLMOVE', source, KEY, 'LEFT', 'RIGHT', '.001'),
        ('BRPOPLPUSH', source, KEY, '.001'),
        ('BLMOVEM', source, KEY, 'LEFT', 'RIGHT', '.001', 'EXACTLY', 2, 'BULK'),
    )
    for command in commands:
        for scope in ('direct', 'exec', 'lua', 'exec-lua'):
            yield scope, command


def exercise(port, version, source):
    setup = [('SET', 'move:unready', 'not a list')] if source == 'wrongtype' else []
    return suite(port, version, setup=setup, test_cases=cases())


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--redis-server', required=True)
    parser.add_argument('--nazo-server')
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    expected = {}
    checks = differences = 0
    with args.output.open('w') as output:
        with reference(args) as port:
            for version in (2, 3):
                for source in ('missing', 'wrongtype'):
                    rows = exercise(port, version, source)
                    assert all(row[2] == [] for row in rows if row[1] == 'expiry publication')
                    expected[version, source] = rows
                    output.write(json.dumps(dict(implementation='redis', protocol=version,
                                                 source=source, observations=rows)) + '\n')
                    output.flush()
        if args.nazo_server:
            for mode in (None, 'write-group', 'sync-group'):
                with TemporaryDirectory() as directory, server(
                        args.nazo_server, Path(directory), mode,
                        ['--enable-debug-command', 'yes']) as port:
                    for version in (2, 3):
                        for source in ('missing', 'wrongtype'):
                            rows = exercise(port, version, source)
                            diff = [dict(reference=want, candidate=got)
                                    for want, got in zip(expected[version, source], rows, strict=True)
                                    if want != got]
                            checks += len(rows)
                            differences += len(diff)
                            output.write(json.dumps(dict(implementation=mode or 'memory',
                                protocol=version, source=source, observations=rows,
                                differences=diff)) + '\n')
                            output.flush()
        print(json.dumps(dict(checks=checks, differences=differences)), flush=True)
    raise SystemExit(bool(differences))


if __name__ == '__main__':
    main()
