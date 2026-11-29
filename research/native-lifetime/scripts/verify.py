#!/usr/bin/env python3
"""Focused checks for the new native protocol, not a parent benchmark replay."""
import hashlib
import json
import os
from pathlib import Path
import subprocess
import time

ROOT = Path(__file__).resolve().parents[1]
REPO = ROOT.parents[1]
env = dict(os.environ, PATH='/home/agent/.cargo/bin:' + os.environ.get('PATH', ''))
out = ROOT / 'results'
out.mkdir(exist_ok=True)
commands = [
    ['cargo', '+1.100.0', 'fmt', '--all', '--check'],
    ['cargo', '+1.100.0', 'test', '--offline', '--all-targets'],
    ['cargo', '+1.100.0', 'clippy', '--offline', '--all-targets', '--', '-D', 'warnings'],
    ['python3', str(ROOT / 'model/check_lifetime.py'), '--out', str(out / 'lifetime-model.json')],
]
results = []
for command in commands:
    start = time.monotonic()
    run = subprocess.run(command, cwd=ROOT / 'prototype', env=env, capture_output=True,
                         text=True, timeout=60)
    results.append({'command': command, 'status': run.returncode,
                    'elapsed_s': time.monotonic() - start,
                    'stdout': run.stdout, 'stderr': run.stderr})
    if run.returncode:
        break
paths = [p for directory in ('prototype/src', 'prototype/tests', 'model')
         for p in sorted((ROOT / directory).rglob('*')) if p.is_file() and '__pycache__' not in p.parts]
receipt = {
    'scope': 'focused Rust tests/lint and bounded SC models; no Miri or weak-memory claim',
    'compiler': subprocess.check_output(['rustc', '+1.100.0', '-Vv'], env=env, text=True),
    'commands': results,
    'source_sha256': {str(p.relative_to(REPO)): hashlib.sha256(p.read_bytes()).hexdigest() for p in paths},
    'passed': len(results) == len(commands) and all(r['status'] == 0 for r in results),
}
(out / 'verification.json').write_text(json.dumps(receipt, indent=2) + '\n')
print(json.dumps({'passed': receipt['passed'], 'commands': len(results)}))
if not receipt['passed']:
    print(results[-1]['stdout'], results[-1]['stderr'])
    raise SystemExit(1)
