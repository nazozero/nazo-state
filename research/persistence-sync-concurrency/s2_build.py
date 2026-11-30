"""Build the single preregistered S2 candidate, preserving all local evidence."""
import difflib
import fcntl
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import time

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
SOURCE = ROOT.with_name('nazo-state-epoch-two')
OUT = HERE / 'evidence/build-epoch-two-v1'
CARGO = '/home/agent/.cargo/bin/cargo'
FIXED = 'af3f425c13d345e168eddb91dec60ee53baee237'


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def inputs():
    paths = [Path(x) for x in ['Cargo.toml', 'Cargo.lock', 'rust-toolchain.toml',
                               'acceptance/Cargo.toml', 'acceptance/Cargo.lock',
                               'tests/concurrent_durability.rs']]
    paths += [p.relative_to(SOURCE) for p in sorted((SOURCE / 'src').rglob('*.rs'))]
    paths += [p.relative_to(SOURCE) for p in sorted((SOURCE / 'acceptance/closed').rglob('*.rs'))]
    return {str(p): {'sha256': sha(SOURCE / p), 'text': (SOURCE / p).read_text()} for p in paths}


def run(label, command):
    receipt = {'argv': command, 'cwd': str(SOURCE), 'start_ns': time.time_ns()}
    print('START ' + label, flush=True)
    with (OUT / (label + '.stdout')).open('x') as out, (OUT / (label + '.stderr')).open('x') as err:
        result = subprocess.run(command, cwd=SOURCE, stdout=out, stderr=err)
    receipt.update(end_ns=time.time_ns(), returncode=result.returncode)
    receipt['stdout_sha256'] = sha(OUT / (label + '.stdout'))
    receipt['stderr_sha256'] = sha(OUT / (label + '.stderr'))
    (OUT / (label + '.json')).write_text(json.dumps(receipt, indent=2))
    print('END ' + label + ' returncode=' + str(result.returncode), flush=True)
    if result.returncode:
        raise RuntimeError(label + ' failed; evidence retained without retry')


def main():
    before = inputs()
    (OUT / 'source-snapshot.json').write_text(json.dumps(before, indent=2))
    s1 = json.loads((OUT / 's1-copied-source.json').read_text())
    delta = ''.join(''.join(difflib.unified_diff(s1[p]['text'].splitlines(True), before[p]['text'].splitlines(True),
                                               fromfile='a/' + p, tofile='b/' + p)) for p in s1)
    (OUT / 's2-vs-s1.patch').write_text(delta)
    patch = subprocess.check_output(['git', '-C', str(SOURCE), 'diff', '--binary', FIXED, '--', 'src'], text=True)
    path = 'tests/concurrent_durability.rs'
    patch += ''.join(difflib.unified_diff([], before[path]['text'].splitlines(True), fromfile='/dev/null', tofile='b/' + path))
    (OUT / 's2-vs-fixed.patch').write_text(patch)
    print('WAITING for shared timing lock', flush=True)
    with open('/tmp/nazo-state-round5-timing.lock', 'a') as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        print('LOCK ACQUIRED for S2 tests and build', flush=True)
        run('admission-tests', [CARGO, '+1.100.0', 'test', '--features', 'persistence', '--lib',
                               '--locked', '--offline', '--target-dir', str(SOURCE / 'target/functional'),
                               '-j4', 'bounded_admission', '--', '--test-threads=1'])
        target = SOURCE / 'target/acceptance'
        command = [CARGO, '+1.100.0', 'build', '--release', '--locked', '--offline', '-j4',
                   '--manifest-path', str(SOURCE / 'acceptance/Cargo.toml'),
                   '--target-dir', str(target), '--bin', 'acceptance-closed']
        run('acceptance-build', command)
        after = inputs()
        if before != after:
            raise RuntimeError('source changed during build; no successful identity published')
        binary = ROOT.parent / 'binaries/epoch-two-closed'
        if binary.exists():
            raise RuntimeError('S2 deliverable ELF already exists; refusing overwrite')
        shutil.copy2(target / 'release/acceptance-closed', binary)
        receipt = {'fixed_baseline': FIXED, 'source': str(SOURCE),
                   'source_files': {p: x['sha256'] for p, x in after.items()},
                   'binary': str(binary), 'binary_sha256': sha(binary),
                   'builder_sha256': sha(Path(__file__).resolve()),
                   'plan_sha256': sha(HERE / 'S2_PLAN.zh_CN.md'),
                   'argv': command, 'source_unchanged_during_build': True,
                   'rustc': subprocess.check_output(['/home/agent/.cargo/bin/rustc', '+1.100.0', '-Vv'], text=True),
                   'build_environment': {k: os.environ.get(k) for k in
                       ['RUSTFLAGS', 'CARGO_ENCODED_RUSTFLAGS', 'RUSTC', 'RUSTC_WRAPPER',
                        'CARGO_PROFILE_RELEASE_LTO', 'CARGO_PROFILE_RELEASE_CODEGEN_UNITS',
                        'CARGO_PROFILE_RELEASE_OPT_LEVEL', 'CARGO_PROFILE_RELEASE_DEBUG']}}
        (OUT / 'build.json').write_text(json.dumps(receipt, indent=2))
        print('BUILD IDENTITY ' + json.dumps({'binary': str(binary), 'sha256': sha(binary)}), flush=True)
    print('LOCK RELEASED; S2 tests and build complete', flush=True)


if __name__ == '__main__':
    main()
