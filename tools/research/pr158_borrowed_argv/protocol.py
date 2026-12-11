#!/usr/bin/env python3
"""Reuse the frozen public diagnostics oracle against each real service ELF."""
import argparse
import json
import os
from pathlib import Path
import sys
import traceback


def checkpoint(output, rows):
    temporary = output.with_name(output.name+'.tmp')
    with temporary.open('w') as stream:
        json.dump(rows, stream, indent=2)
        stream.write('\n')
        stream.flush()
    os.replace(temporary, output)


def run_matrix(server, output, observations, running, recording):
    rows = [dict(mode=mode, resp=version, status='not_executed', passed=False, complete=False,
                 observations_started=False, remaining_observations='not_executed')
            for mode in ('memory', 'write', 'sync') for version in (2, 3)]
    root = output.parent/'protocol-cases'
    root.mkdir(parents=True, exist_ok=False)
    checkpoint(output, rows)
    for row in rows:
        mode, version = row['mode'], row['resp']
        directory = root/(mode+'-resp'+str(version))
        directory.mkdir()
        row.update(status='starting', directory=str(directory), server_log=str(directory/'server.log'))
        checkpoint(output, rows)
        command = [str(server), '127.0.0.1:0', '32']
        if mode != 'memory':
            command += [str(directory/'store'), mode]
        with recording() as raw:
            try:
                with running(command, directory) as port:
                    row.update(status='running', observations_started=True)
                    checkpoint(output, rows)
                    row['observations'] = observations(port, version)
                    row['remaining_observations'] = 'complete'
                row.update(status='passed', passed=True, complete=True)
            except Exception as error:
                row.update(status='failed' if row['observations_started'] else 'blocked',
                           error=repr(error),
                           failure_phase='cleanup' if row['remaining_observations'] == 'complete'
                           else 'observations' if row['observations_started'] else 'server-start')
                if row['remaining_observations'] != 'complete':
                    row['remaining_observations'] = 'blocked_after_exception'
                (directory/'failure.txt').write_text(traceback.format_exc())
                # The rest of this stateful observation function remains blocked.
                # Only the next independent server/mode/protocol case may start.
            finally:
                row['raw'] = raw
                checkpoint(output, rows)
        print(json.dumps(dict(mode=mode, resp=version, status=row['status'], passed=row['passed'])), flush=True)
    if not all(row['passed'] for row in rows):
        raise RuntimeError('public diagnostics cases failed or were blocked; original evidence retained')
    return rows


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--source', type=Path, required=True)
    parser.add_argument('--server', type=Path, required=True)
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    sys.path.insert(0, str(args.source/'tools/redis_compat'))
    from diagnostics import observations
    from matrix import running
    from wire import recording
    run_matrix(args.server, args.output, observations, running, recording)


if __name__ == '__main__':
    main()
