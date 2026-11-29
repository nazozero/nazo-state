#!/usr/bin/env python3
"""Check all three native ownership representations in both orderings."""
import hashlib
import json
import os
from pathlib import Path
import subprocess
import time

ROOT = Path(__file__).resolve().parents[1]
REPO = ROOT.parents[1]
env = dict(os.environ, PATH='/home/agent/.cargo/bin:' + os.environ.get('PATH', ''))
commands = [['cargo', '+1.100.0', 'fmt', '--all', '--check']]
for features in ('', 'release-narrowing', 'edge-support', 'release-narrowing,edge-support', 'edge-ownership', 'release-narrowing,edge-ownership'):
    command = ['cargo', '+1.100.0', 'test', '--offline', '--all-targets']
    if features:
        command += ['--features', features]
    commands.append(command)
commands.append(['cargo', '+1.100.0', 'clippy', '--offline', '--all-targets', '--all-features', '--', '-D', 'warnings'])
results = []
for command in commands:
    start = time.monotonic()
    run = subprocess.run(command, cwd=ROOT / 'prototype', env=env,
                         capture_output=True, text=True, timeout=60)
    results.append({'command': command, 'status': run.returncode, 'elapsed_s': time.monotonic()-start,
                    'stdout': run.stdout, 'stderr': run.stderr})
    if run.returncode:
        break
paths = [p for directory in ('prototype/src', 'prototype/tests')
         for p in sorted((ROOT / directory).rglob('*')) if p.is_file() and '__pycache__' not in p.parts]
paths += [ROOT / 'model' / name for name in
          ('check_lifetime.py', 'check_release_narrowing.py', 'edge_support.py', 'ownership_partition.py')]
receipt = {
    'scope': 'trace/edge-index/direct-partition, each under SC and Release narrowing; native tests, not a complete weak-memory proof',
    'commands': results,
    'source_sha256': {str(p.relative_to(REPO)): hashlib.sha256(p.read_bytes()).hexdigest() for p in paths},
    'compiler': subprocess.check_output(['rustc', '+1.100.0', '-Vv'], env=env, text=True),
    'passed': len(results) == len(commands) and all(r['status'] == 0 for r in results),
}
(ROOT / 'results/verification-c4.json').write_text(json.dumps(receipt, indent=2)+'\n')
print(json.dumps({'passed': receipt['passed'], 'commands': len(results)}))
if not receipt['passed']:
    print(results[-1]['stdout'], results[-1]['stderr'])
    raise SystemExit(1)
