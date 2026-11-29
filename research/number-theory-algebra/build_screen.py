#!/usr/bin/env python3
"""Controlled pinned build, with source/flags/features/binary provenance."""
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]
CARGO = shutil.which('cargo') or '/home/agent/.cargo/bin/cargo'
RUSTC = shutil.which('rustc') or '/home/agent/.cargo/bin/rustc'
FLAGS = '-C target-cpu=native'
TARGET = 'x86_64-unknown-linux-gnu'


def output(args):
    return subprocess.check_output(args, text=True, cwd=REPO).strip()


def source_hashes():
    names = output(['git', 'ls-files', 'research/number-theory-algebra/kernel',
                    'research/number-theory-algebra/build_screen.py',
                    'research/number-theory-algebra/run_screen.py',
                    'research/number-theory-algebra/summarize_screen.py']).splitlines()
    return {name: hashlib.sha256((REPO / name).read_bytes()).hexdigest() for name in names}


def main():
    assert not output(['git', 'status', '--porcelain', '--untracked-files=no']), 'Freeze and publish source first.'
    sources = source_hashes()
    assert any(name.endswith('/src/bin/page_screen.rs') for name in sources)
    compiler = output([RUSTC, '+1.100.0', '-Vv'])
    assert 'release: 1.100.0\n' in compiler
    assert f'host: {TARGET}\n' in compiler
    env = os.environ.copy()
    for name in ['CARGO_ENCODED_RUSTFLAGS', 'RUSTC', 'RUSTC_WRAPPER', 'RUSTC_WORKSPACE_WRAPPER',
                 'CARGO_TARGET_DIR', 'CARGO_PROFILE_RELEASE_OPT_LEVEL', 'CARGO_PROFILE_RELEASE_LTO',
                 'CARGO_PROFILE_RELEASE_CODEGEN_UNITS', 'CARGO_PROFILE_RELEASE_DEBUG']:
        env.pop(name, None)
    for name in list(env):
        if name.startswith(('CARGO_BUILD_', 'CARGO_PROFILE_RELEASE_',
                            'CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_')):
            env.pop(name)
    env['RUSTFLAGS'] = FLAGS
    command = [CARGO, '+1.100.0', 'build', '--manifest-path',
               str(HERE / 'kernel/Cargo.toml'), '--locked', '--release',
               '--no-default-features', '--target', TARGET, '--bin', 'page_screen']
    subprocess.run(command, cwd=REPO, env=env, check=True)
    assert sources == source_hashes(), 'Source changed while building.'
    binary = HERE / f'kernel/target/{TARGET}/release/page_screen'
    manifest = dict(schema=1, source=output(['git', 'rev-parse', 'HEAD']),
                    sources_sha256=sources, rustc=compiler,
                    cargo=output([CARGO, '+1.100.0', '-V']), rustflags=FLAGS,
                    target=TARGET,
                    features=[], default_features=False, command=command,
                    binary_sha256=hashlib.sha256(binary.read_bytes()).hexdigest())
    Path(str(binary) + '.build.json').write_text(json.dumps(manifest, indent=2) + '\n')
    print(json.dumps({'binary_sha256': manifest['binary_sha256'], 'source': manifest['source'],
                      'features': [], 'rustflags': FLAGS}))


if __name__ == '__main__':
    main()
