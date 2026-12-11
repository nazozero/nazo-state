"""Execute actual service test binaries; this O0 gate is not release acceptance."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import time

ROOT = Path('/workspace/scratch/9b095fa4a08b')


def sha(path):
    with Path(path).open('rb') as stream:
        return hashlib.file_digest(stream, 'sha256').hexdigest()


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('--repo', required=True, type=Path)
    p.add_argument('--head', required=True)
    p.add_argument('--label', required=True)
    p.add_argument('--test-target')
    p.add_argument('--filter')
    a = p.parse_args()
    repo = a.repo.resolve()
    out = ROOT / 'validation' / a.label
    assert a.label.replace('-', '').isalnum() and not out.exists()

    def git(*args):
        return subprocess.check_output(['git', '-C', str(repo), *args], text=True).strip()

    assert git('rev-parse', 'HEAD') == a.head and not git('status', '--porcelain')
    out.mkdir(parents=True)
    env = os.environ.copy()
    env.update(CARGO_TARGET_DIR=str(ROOT/'dev-target'), CARGO_BUILD_JOBS='1', CARGO_INCREMENTAL='0',
               CARGO_PROFILE_DEV_DEBUG='0', CARGO_PROFILE_TEST_DEBUG='0',
               CARGO_PROFILE_DEV_OPT_LEVEL='0', CARGO_PROFILE_TEST_OPT_LEVEL='0',
               CARGO_PROFILE_DEV_CODEGEN_UNITS='512', CARGO_PROFILE_TEST_CODEGEN_UNITS='512')
    for key in ('RUSTFLAGS', 'CARGO_ENCODED_RUSTFLAGS', 'RUSTC_WRAPPER', 'RUSTC_WORKSPACE_WRAPPER'):
        env.pop(key, None)
    manifest = {'head': a.head, 'tree': git('rev-parse', 'HEAD^{tree}'), 'source_clean': True,
                'source_identity_basis': 'full Git tree; inherited source manifest is not used',
                'scope': 'Actual O0 service correctness; not release performance or release CI completion',
                'filter': a.filter, 'target': a.test_target or 'lib', 'complete': False,
                'rustc': subprocess.check_output([env.get('RUSTC', 'rustc'), '-Vv'], env=env, text=True),
                'env': {k:v for k,v in env.items() if k.startswith('CARGO_PROFILE_')}, 'stages': []}

    def save():
        (out/'manifest.json').write_text(json.dumps(manifest, indent=2)+'\n')

    def run(label, command):
        started = time.monotonic()
        log = out/(label+'.log')
        with log.open('x') as stream:
            result = subprocess.run(command, cwd=repo, env=env, stdout=stream, stderr=subprocess.STDOUT)
        stage = {'label': label, 'command': command, 'exit_code': result.returncode,
                 'seconds': time.monotonic()-started, 'log': str(log), 'sha256': sha(log)}
        manifest['stages'].append(stage)
        save()
        print(json.dumps(stage), flush=True)
        if result.returncode:
            raise SystemExit(result.returncode)
        return log

    save()
    run('clean', ['cargo', 'clean', '--offline', '--locked', '--profile', 'dev',
                  '-p', 'nazo-state-server', '-p', 'nazo-state', '-p', 'nazo-linux-io'])
    target = ['--test', a.test_target] if a.test_target else ['--lib']
    log = run('build', ['cargo', 'test', '--offline', '--locked', '-p', 'nazo-state-server',
                        *target, '--no-run', '--message-format=json-render-diagnostics'])
    artifacts = []
    name = a.test_target or 'nazo_state_server'
    for line in log.read_text().splitlines():
        try:
            item = json.loads(line)
        except ValueError:
            continue
        if (item.get('reason') == 'compiler-artifact' and item['target']['name'] == name
                and item.get('executable')):
            artifacts.append(item)
    assert len(artifacts) == 1
    artifact = artifacts[0]
    assert artifact['profile']['test'] is True and artifact['fresh'] is False
    binary = out/'tests'
    os.link(artifact['executable'], binary)
    manifest.update(artifact=artifact, binary=str(binary), binary_sha256=sha(binary))
    save()
    run('list', [str(binary), '--list'])
    result = run('tests', [str(binary), *([a.filter] if a.filter else []), '--test-threads=1'])
    match = re.search(r'test result: ok\. (\d+) passed; (\d+) failed; (\d+) ignored; (\d+) measured; (\d+) filtered out;', result.read_text())
    assert match
    counts = dict(zip(['passed','failed','ignored','measured','filtered'], map(int,match.groups())))
    assert counts['passed'] and not counts['failed']
    if not a.filter:
        assert not counts['filtered']
    assert git('rev-parse', 'HEAD') == a.head and not git('status', '--porcelain')
    manifest.update(counts=counts, complete=True, source_still_clean=True)
    save()
    print(json.dumps({'complete': True, 'label': a.label, 'head': a.head, 'counts': counts}), flush=True)


if __name__ == '__main__':
    main()
