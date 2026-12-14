#!/usr/bin/env python3
"""Final integrated H57 acceptance, after the completed H56 evidence."""
import base64
import copy
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import tarfile
import time

p = Path('/root/a158-hap')
q = p / 'h57'
repo = p / 'repo'
control = q / 'control'
head = '4ab8844f63080921cc07bcda36015f730e0e8563'
rustbin = p / 'rustup/toolchains/1.100.0-x86_64-unknown-linux-gnu/bin'
env = dict(os.environ)
assert not any(k.startswith('CARGO_PROFILE_') or k in ('RUSTFLAGS', 'CARGO_ENCODED_RUSTFLAGS')
               for k, v in env.items() if v)
env.update(CARGO_HOME=str(p / 'cargo'), RUSTUP_HOME=str(p / 'rustup'),
           CARGO_TARGET_DIR=str(p / 'target'), CARGO_BUILD_PIPELINING='false')
env['PATH'] = str(rustbin) + ':/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin'
state = {'started': time.time(), 'head': head, 'steps': []}


def sha(path):
    return hashlib.sha256(Path(path).read_bytes()).hexdigest()


def save():
    (q / 'status.json').write_text(json.dumps(state, indent=2) + '\n')


def run(name, command, cwd=repo, compiler=False):
    state['current'] = name
    save()
    started = time.time()
    with (q / (name + '.log')).open('wb') as err:
        if compiler:
            with (q / (name + '.jsonl')).open('wb') as out:
                r = subprocess.run(command, cwd=cwd, env=env, stdout=out, stderr=err)
        else:
            r = subprocess.run(command, cwd=cwd, env=env, stdout=err, stderr=subprocess.STDOUT)
    state['steps'].append({'name': name, 'rc': r.returncode, 'seconds': time.time() - started})
    save()
    if r.returncode:
        raise RuntimeError(name + ' failed; preserve its outputs')


try:
    save()
    previous = json.loads((p / 'h56/status.json').read_text())
    assert previous['current'] == 'complete' and all(s['rc'] == 0 for s in previous['steps'])
    identity = json.loads((p / 'h56-identity/identity.json').read_text())
    assert identity['passed'] and identity['head'] == '07d4099eb56a0d6db61341f688e6f6c80d63d55b'
    assert json.loads((p / 'h56-identity/status.json').read_text())['current'] == 'complete'
    for folder in ('bin/main', 'bin/pr', 'h56/bin/candidate'):
        receipt = json.loads((p / folder / 'receipt.json').read_text())
        for name, entry in receipt['drivers'].items():
            assert sha(p / folder / name) == entry['sha256']
    shutil.copy2(p / 'environment.json', q / 'inherited-environment.json')
    shutil.copy2(p / 'h56/worker-topology.json', q / 'worker-topology.json')
    shutil.copy2(p / 'h56-identity/identity.json', q / 'parent-identity.json')
    run('fetch', ['git', 'fetch', 'origin', 'feat/redis-capability-modules'])
    run('checkout', ['git', 'checkout', '--detach', head])
    assert subprocess.check_output(['git', 'rev-parse', 'HEAD^{tree}'], cwd=repo, text=True).strip() == 'e0695906686b3a4843bc5e0ef6bbafac50957b7a'
    run('source-manifest', ['python3', 'tools/source_manifest.py', 'check'])
    control.mkdir()
    for name in ('embedded.rs', 'sessions.rs', 'life.rs', 'owners.rs', 'cycle.rs', 'link.py'):
        source = head + ':research/pr158-session-a/h48-53-integration-20261214/' + name
        (control / name).write_bytes(subprocess.check_output(['git', 'show', source], cwd=repo))
    for name in ('panel.py', 'cycles.py', 'analyze.py'):
        shutil.copy2(p / 'h56/control' / name, control / name)
    analyzer = (control / 'analyze.py').read_text()
    assert '44 cells' in analyzer
    (control / 'analyze.py').write_text(analyzer.replace('44 cells', '{len(groups)} cells'))
    (control / 'mget.py').write_text('import panel\npanel.cells = lambda: [("native", "mget", n, 64, 262144) for n in (1, 4)]\npanel.main()\n')
    run('build-final', [str(rustbin / 'cargo'), 'build', '--release', '--locked', '-j1',
                        '-p', 'nazo-state-server', '--bin', 'nazo-state-server', '--message-format=json'], compiler=True)
    run('link-final', ['python3', str(control / 'link.py'), str(repo), str(q / 'build-final.jsonl'),
                       str(q / 'bin/candidate'), '--rustc', str(rustbin / 'rustc')])
    receipt = json.loads((q / 'bin/candidate/receipt.json').read_text())
    output = q / 'cycle-bin/candidate'
    output.mkdir(parents=True)
    command = receipt['drivers']['owners']['command'].copy()
    source = next(s for s in command if s.endswith('/owners.rs'))
    command[command.index(source)] = str(control / 'cycle.rs')
    command[command.index('-o') + 1] = str(output / 'cycle')
    core = Path(next(s.split('=', 1)[1] for s in command if s.startswith('nazo_state=')))
    run('cycle-link', command)
    record = copy.deepcopy(receipt)
    record['core_rlib_sha256'] = sha(core)
    record['drivers'] = {'cycle': {'source_sha256': sha(control / 'cycle.rs'),
                                  'sha256': sha(output / 'cycle'), 'command': command}}
    (output / 'receipt.json').write_text(json.dumps(record, indent=2) + '\n')
    for arm in ('main', 'pr'):
        (q / 'bin' / arm).symlink_to(p / 'bin' / arm, target_is_directory=True)
        (q / 'cycle-bin' / arm).symlink_to(p / 'h56/cycle-bin' / arm, target_is_directory=True)
    (q / 'parent-bin').mkdir()
    for arm, target in (('main', p / 'bin/main'), ('pr', p / 'h56/bin/candidate'),
                        ('candidate', q / 'bin/candidate')):
        (q / 'parent-bin' / arm).symlink_to(target, target_is_directory=True)
    state['all_compilers_completed'] = time.time()
    save()
    run('smoke', ['python3', str(control / 'panel.py'), str(q / 'bin'), str(q / 'smoke'), '--smoke'], q)
    run('panel', ['python3', str(control / 'panel.py'), str(q / 'bin'), str(q / 'panel')], q)
    run('cycles', ['python3', str(control / 'cycles.py'), str(q / 'cycle-bin'), str(q / 'cycles')], q)
    run('mget', ['python3', str(control / 'mget.py'), str(q / 'parent-bin'), str(q / 'mget')], q)
    for name, windows, cells in (('panel', 912, 44), ('cycles', 144, 6), ('mget', 48, 2)):
        run('analyze-' + name, ['python3', str(control / 'analyze.py'), str(q / name),
                               '--expected-windows', str(windows), '--expected-cells', str(cells)], q)
    state['current'] = 'complete'
    state['completed'] = time.time()
    save()
    sources = sorted(q.glob('*.py')) + sorted(q.glob('*.json'))
    sources += sorted(q.glob('*.log')) + sorted(q.glob('*.jsonl'))
    sources += sorted(control.glob('*'))
    sources += [q / folder / arm / 'receipt.json' for folder in ('bin', 'cycle-bin', 'parent-bin')
                for arm in ('main', 'pr', 'candidate')]
    sources += [f for name in ('smoke', 'panel', 'cycles', 'mget') for f in sorted((q / name).glob('*'))]
    sources = list(dict.fromkeys(f for f in sources if f.is_file()))
    index = {str(f.relative_to(q)): {'sha256': sha(f), 'bytes': f.stat().st_size} for f in sources}
    (q / 'INDEX.json').write_text(json.dumps(index, indent=2) + '\n')
    archive = q / 'evidence.tar.gz'
    with tarfile.open(archive, 'w:gz') as tar:
        for f in sources + [q / 'INDEX.json']:
            tar.add(f, arcname=str(f.relative_to(q)), recursive=False)
    data = archive.read_bytes()
    transfer = {'kind': 'pr158-a-default-release-4ab8844f', 'archive_bytes': len(data),
                'archive_sha256': hashlib.sha256(data).hexdigest(), 'base64': base64.b64encode(data).decode()}
    (q / 'transfer.json').write_text(json.dumps(transfer, indent=2) + '\n')
    print(json.dumps({k: v for k, v in transfer.items() if k != 'base64'}), flush=True)
except BaseException as error:
    state['current'] = 'failed'
    state['error'] = repr(error)
    state['stopped'] = time.time()
    save()
    raise
