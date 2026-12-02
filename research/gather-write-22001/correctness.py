#!/usr/bin/env python3
"""Run existing production fault contracts against the gather-write candidate."""
import hashlib
import json
from pathlib import Path
import subprocess

ROOT = Path(__file__).resolve().parents[2]
OUT = ROOT / 'research/gather-write-22001/evidence'
OUT.mkdir(parents=True, exist_ok=True)


def run(args):
    subprocess.run(args, cwd=ROOT, check=True)


def test_binary(name):
    data = subprocess.check_output(['cargo', '+1.100.0', 'test', '--features',
        'persistence', '--locked', '--test', name, '--no-run', '--message-format=json'], cwd=ROOT, text=True)
    return next(obj['executable'] for line in data.splitlines()
        if (obj := json.loads(line)).get('executable') and obj['target']['name'] == name)


for name, tool, output in [('write_contract', 'check_write_contract.py', 'write-faults.json'),
        ('owned_many_durable', 'check_owned_many_faults.py', 'owned-faults.json')]:
    run(['python3', str(ROOT / 'tools/acceptance' / tool), '--test-binary', test_binary(name),
         '--data-root', '/tmp', '--output', str(OUT / output)])
run(['python3', 'tools/acceptance/check_directory_sync.py', '--output', str(OUT / 'directory.json')])
run(['python3', 'crates/nazo-state-server/tests/linux/admission.py', 'target/release/nazo-state-server'])
run(['python3', 'crates/nazo-state-server/tests/linux/write_contract.py',
     'target/release/nazo-state-server', '--output', str(OUT / 'service.json')])
identity = {str(p.relative_to(ROOT)): hashlib.sha256(p.read_bytes()).hexdigest()
    for p in [ROOT / 'src/journal.rs', ROOT / 'Cargo.lock',
              ROOT / 'target/release/examples/reliability_probe', ROOT / 'target/release/nazo-state-server']}
(OUT / 'correctness-identity.json').write_text(json.dumps(identity, indent=2) + '\n')
print('ALL CONTROLS PASSED', flush=True)
