#!/usr/bin/env python3
"""Build one ELF containing serial Nazo, parallel Nazo and official Kevy."""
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
SOURCE = HERE.parents[1]
RELATIVE = Path('research/parallel-batched')


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def inputs(source):
    paths = [source / x for x in ('Cargo.toml', 'Cargo.lock', 'rust-toolchain.toml')]
    paths += sorted((source / 'src').rglob('*.rs'))
    paths += [source / RELATIVE / x for x in ('Cargo.toml', 'Cargo.lock', 'main.rs')]
    return {str(p.relative_to(source)): sha(p) for p in paths}


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument('--source', type=Path, default=SOURCE)
    ap.add_argument('--target', type=Path)
    ap.add_argument('--parallel', action='store_true', help='enable the explicit parallel API; omit to build against fixed baseline')
    ap.add_argument('--cargo', default=shutil.which('cargo') or str(Path.home() / '.cargo/bin/cargo'))
    ap.add_argument('--lock', type=Path, default=Path('/tmp/nazo-state-round5-timing.lock'))
    args = ap.parse_args()
    source = args.source.resolve()
    target = (args.target or source / 'target/parallel-batched').resolve()
    cargo = str(Path(args.cargo).absolute())
    rustc = str(Path(cargo).with_name('rustc'))
    with args.lock.open('a') as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        compiler = subprocess.check_output([rustc, '+1.100.0', '-Vv'], text=True)
        if not compiler.startswith('rustc 1.100.0 '):
            raise RuntimeError('this comparison requires actual Rust 1.100.0')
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
        p = subprocess.run(command, text=True, capture_output=True)
        ended = time.time_ns()
        target.mkdir(parents=True, exist_ok=True)
        (target / 'build.log').write_text(p.stdout + p.stderr)
        if p.returncode:
            raise RuntimeError(f'build failed; retained {target / "build.log"}')
        after = inputs(source)
        if before != after:
            raise RuntimeError('source changed while compiling; no build receipt published')
        binary = target / 'release/parallel-batched-bench'
        receipt = dict(argv=command, start_utc_ns=started, end_utc_ns=ended,
                       source=str(source), source_files=after, binary=str(binary),
                       binary_sha256=sha(binary), rustc=compiler,
                       git_head=subprocess.check_output(['git', '-C', str(source), 'rev-parse', 'HEAD'], text=True).strip(),
                       git_tracked_changes=subprocess.check_output(['git', '-C', str(source), 'diff', '--name-only', 'HEAD', '--', 'src', 'Cargo.toml', 'Cargo.lock', 'rust-toolchain.toml'], text=True).splitlines(),
                       build_script_sha256=sha(Path(__file__)), source_unchanged_during_build=True,
                       engines=['nazo', 'nazo_parallel', 'kevy'] if args.parallel else ['nazo', 'kevy'],
                       harness_features=['parallel'] if args.parallel else [],
                       build_environment={x: os.environ.get(x) for x in
                           ('RUSTFLAGS', 'CARGO_ENCODED_RUSTFLAGS', 'RUSTC', 'RUSTC_WRAPPER',
                            'CARGO_PROFILE_RELEASE_LTO', 'CARGO_PROFILE_RELEASE_CODEGEN_UNITS',
                            'CARGO_PROFILE_RELEASE_OPT_LEVEL', 'CARGO_PROFILE_RELEASE_DEBUG')})
        (target / 'build.json').write_text(json.dumps(receipt, indent=2) + '\n')
        print(json.dumps(dict(build=str(target / 'build.json'), binary=str(binary), sha256=receipt['binary_sha256'])))


if __name__ == '__main__':
    main()
