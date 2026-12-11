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
    rows = []
    root = output.parent/'protocol-cases'
    root.mkdir(parents=True, exist_ok=False)
    checkpoint(output, rows)
    for mode in ('memory', 'write', 'sync'):
        for version in (2, 3):
            directory = root/(mode+'-resp'+str(version))
            directory.mkdir()
            row = dict(mode=mode, resp=version, passed=False, complete=False,
                       directory=str(directory), server_log=str(directory/'server.log'))
            rows.append(row)
            checkpoint(output, rows)
            command = [str(server), '127.0.0.1:0', '32']
            if mode != 'memory':
                command += [str(directory/'store'), mode]
            with recording() as raw:
                try:
                    with running(command, directory) as port:
                        row['observations'] = observations(port, version)
                    row['passed'] = True
                    row['complete'] = True
                except BaseException as error:
                    row['error'] = repr(error)
                    (directory/'failure.txt').write_text(traceback.format_exc())
                    raise
                finally:
                    row['raw'] = raw
                    checkpoint(output, rows)
            print(json.dumps(dict(mode=mode, resp=version, passed=True)), flush=True)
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
