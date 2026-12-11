#!/usr/bin/env python3
"""Reuse the frozen public diagnostics oracle against each real service ELF."""
import argparse
import json
from pathlib import Path
import sys
import tempfile

parser = argparse.ArgumentParser()
parser.add_argument('--source', type=Path, required=True)
parser.add_argument('--server', type=Path, required=True)
parser.add_argument('--output', type=Path, required=True)
args = parser.parse_args()
sys.path.insert(0, str(args.source/'tools/redis_compat'))
from diagnostics import observations
from matrix import running
from wire import recording

rows = []
try:
    for mode in ('memory', 'write', 'sync'):
        for version in (2, 3):
            row = dict(mode=mode, resp=version, passed=False)
            rows.append(row)
            with tempfile.TemporaryDirectory(prefix='pr158-thread-cpu-wire-') as temporary:
                directory = Path(temporary)
                command = [str(args.server), '127.0.0.1:0', '32']
                if mode != 'memory':
                    command += [str(directory/'store'), mode]
                with running(command, directory) as port, recording() as raw:
                    try:
                        row['observations'] = observations(port, version)
                        row['passed'] = True
                    finally:
                        row['raw'] = raw
            print(json.dumps(dict(mode=mode, resp=version, passed=True)), flush=True)
finally:
    args.output.write_text(json.dumps(rows, indent=2)+'\n')
