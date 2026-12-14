#!/usr/bin/env python3
"""Continue the current A acceptance only after every product/link step succeeds."""
import base64
import hashlib
import json
import os
from pathlib import Path
import subprocess
import tarfile
import time

p = Path('/root/a158-hap')
state = {'started': time.time(), 'current': 'waiting-for-builds', 'steps': []}


def save():
    (p / 'measure-status.json').write_text(json.dumps(state, indent=2) + '\n')


def run(name, command):
    state['current'] = name
    save()
    started = time.time()
    with (p / (name + '.log')).open('wb') as log:
        result = subprocess.run(command, cwd=p, stdout=log, stderr=subprocess.STDOUT)
    state['steps'].append({'name': name, 'rc': result.returncode, 'seconds': time.time() - started})
    save()
    if result.returncode:
        raise RuntimeError(f'{name} failed with {result.returncode}; preserve every output')


save()
try:
    while True:
        try:
            build = json.loads((p / 'build-status.json').read_text())
        except json.JSONDecodeError:
            time.sleep(0.1)
            continue
        assert all(row['rc'] == 0 for row in build['steps']), build
        if build['current'] == 'finished':
            break
        time.sleep(2)
    state['builds_completed'] = build['completed']
    state['build_steps'] = [(s['name'], s['rc']) for s in build['steps']]
    save()
    assert not any(k.startswith('CARGO_PROFILE_') or k in ('RUSTFLAGS', 'CARGO_ENCODED_RUSTFLAGS')
                   for k, v in os.environ.items() if v)
    environment = {'recorded': time.time(), 'uname': list(os.uname()),
                   'allowed_cpus': sorted(os.sched_getaffinity(0)),
                   'linker': subprocess.check_output(['cc', '--version'], text=True),
                   'link_editor': subprocess.check_output(['ld', '--version'], text=True)}
    (p / 'environment.json').write_text(json.dumps(environment, indent=2) + '\n')
    run('smoke', ['python3', str(p / 'control/panel.py'), str(p / 'bin'), str(p / 'smoke'), '--smoke'])
    run('panel', ['python3', str(p / 'control/panel.py'), str(p / 'bin'), str(p / 'panel')])
    run('analyze', ['python3', str(p / 'control/analyze.py'), str(p / 'panel')])
    state['current'] = 'complete'
    state['completed'] = time.time()
    save()
    sources = [p / name for name in ('build-all.py', 'measure-all.py', 'build-status.json',
                                    'measure-status.json', 'environment.json', 'bootstrap.sh')]
    sources += sorted(p.glob('build-*.jsonl')) + sorted(p.glob('build-*.log'))
    sources += sorted(p.glob('link-*.log'))
    sources += [p / name for name in ('smoke.log', 'panel.log', 'analyze.log')]
    sources += sorted((p / 'control').glob('*'))
    sources += sorted((p / 'bin').glob('*/receipt.json'))
    sources += sorted((p / 'smoke').glob('*')) + sorted((p / 'panel').glob('*'))
    archive = p / 'default-release-evidence.tar.gz'
    with tarfile.open(archive, 'w:gz') as tar:
        for file in sources:
            if file.is_file():
                tar.add(file, arcname=str(file.relative_to(p)), recursive=False)
    data = archive.read_bytes()
    transfer = {'kind': 'pr158-a-default-release-62f751a0', 'archive_bytes': len(data),
                'archive_sha256': hashlib.sha256(data).hexdigest(),
                'base64': base64.b64encode(data).decode()}
    (p / 'transfer-evidence.json').write_text(json.dumps(transfer, indent=2) + '\n')
    print(json.dumps({k: v for k, v in transfer.items() if k != 'base64'}), flush=True)
except BaseException as error:
    state['current'] = 'failed'
    state['error'] = repr(error)
    state['stopped'] = time.time()
    save()
    raise
