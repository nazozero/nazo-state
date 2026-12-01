#!/usr/bin/env python3
"""Build this isolated cold-path probe against a fixed source checkout; run nothing."""
import argparse
import fcntl
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import time

HERE = Path(__file__).resolve().parent
RELATIVE = Path('research/parallel-cold')


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def inputs(source):
    files = [source / x for x in ('Cargo.toml', 'Cargo.lock', 'rust-toolchain.toml')]
    files += sorted((source / 'src').rglob('*.rs'))
    files += [source / RELATIVE / x for x in ('Cargo.toml', 'Cargo.lock', 'main.rs')]
    return {str(p.relative_to(source)): sha(p) for p in files}


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument('--source', type=Path, default=HERE.parents[1])
    ap.add_argument('--target', type=Path)
    ap.add_argument('--parallel', action='store_true')
    ap.add_argument('--cargo', default=shutil.which('cargo') or str(Path.home() / '.cargo/bin/cargo'))
    ap.add_argument('--lock', type=Path, default=Path('/tmp/nazo-state-round5-timing.lock'))
    args = ap.parse_args()
    source = args.source.resolve()
    target = (args.target or source / 'target/parallel-cold').resolve()
    cargo = str(Path(args.cargo).absolute())
    rustc = str(Path(cargo).with_name('rustc'))
    with args.lock.open('a') as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        # Cargo honors RUSTC even with +1.100.0. Bind the actual child compiler
        # to this toolchain instead of merely checking an unrelated proxy.
        sysroot = subprocess.check_output(
            [rustc, '+1.100.0', '--print', 'sysroot'], text=True).strip()
        actual_rustc = Path(sysroot) / 'bin/rustc'
        compiler = subprocess.check_output([str(actual_rustc), '-Vv'], text=True)
        if not compiler.startswith('rustc 1.100.0 '):
            raise RuntimeError('actual Rust 1.100.0 required')
        build_environment = os.environ.copy()
        for name in ('RUSTC_WRAPPER', 'RUSTC_WORKSPACE_WRAPPER'):
            if build_environment.get(name):
                raise RuntimeError(f'{name} must be unset for this fixed-compiler build')
        build_environment['RUSTC'] = str(actual_rustc)
        destination = source / RELATIVE
        destination.mkdir(parents=True, exist_ok=True)
        for name in ('main.rs', 'Cargo.toml', 'Cargo.lock'):
            if destination / name != HERE / name:
                shutil.copy2(HERE / name, destination / name)
        before = inputs(source)
        command = [cargo, '+1.100.0', 'build', '--release', '--locked', '--offline', '-j4',
                   '--manifest-path', str(destination / 'Cargo.toml'), '--target-dir', str(target)]
        if args.parallel:
            command += ['--features', 'parallel']
        started = time.time_ns()
        p = subprocess.run(command, text=True, capture_output=True, env=build_environment)
        ended = time.time_ns()
        target.mkdir(parents=True, exist_ok=True)
        (target / 'build.log').write_text(p.stdout + p.stderr)
        if p.returncode:
            raise RuntimeError(f'build failed; retained {target / "build.log"}')
        after = inputs(source)
        if before != after:
            raise RuntimeError('source changed while compiling')
        binary = target / 'release/parallel-cold-probe'
        receipt = dict(argv=command, start_utc_ns=started, end_utc_ns=ended,
                       source=str(source), source_files=after, binary=str(binary),
                       binary_sha256=sha(binary), rustc=compiler,
                       compiler_path=str(actual_rustc),
                       git_head=subprocess.check_output(['git', '-C', str(source), 'rev-parse', 'HEAD'], text=True).strip(),
                       engines=['serial', 'parallel'] if args.parallel else ['serial'],
                       harness_features=['parallel'] if args.parallel else [],
                       inherited_rustc_environment=os.environ.get('RUSTC'),
                       build_environment={x: build_environment.get(x) for x in
                           ('RUSTFLAGS', 'CARGO_ENCODED_RUSTFLAGS', 'RUSTC', 'RUSTC_WRAPPER',
                            'RUSTC_WORKSPACE_WRAPPER',
                            'CARGO_PROFILE_RELEASE_LTO', 'CARGO_PROFILE_RELEASE_CODEGEN_UNITS',
                            'CARGO_PROFILE_RELEASE_OPT_LEVEL', 'CARGO_PROFILE_RELEASE_DEBUG')},
                       build_script_sha256=sha(Path(__file__)), source_unchanged_during_build=True)
        (target / 'build.json').write_text(json.dumps(receipt, indent=2) + '\n')
        print(json.dumps(dict(build=str(target / 'build.json'), binary=str(binary))))


if __name__ == '__main__':
    main()
