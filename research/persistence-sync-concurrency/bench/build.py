"""Build the identical harness against an explicit source checkout and bind it."""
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
RELATIVE = Path('research/persistence-sync-concurrency/bench')

def digest(p):
    return hashlib.sha256(p.read_bytes()).hexdigest()

def inputs(source):
    names = ['Cargo.toml', 'Cargo.lock', 'rust-toolchain.toml']
    names += [str(p.relative_to(source)) for p in sorted((source / 'src').glob('*.rs'))]
    names += [str(RELATIVE / name) for name in ['Cargo.toml', 'Cargo.lock', 'main.rs']]
    return {name: digest(source / name) for name in names}

def main():
    ap = argparse.ArgumentParser()
    ap.add_argument('--source', type=Path, required=True)
    ap.add_argument('--target', type=Path, required=True)
    ap.add_argument('--cargo', default=shutil.which('cargo') or str(Path.home() / '.cargo/bin/cargo'))
    ap.add_argument('--lock', type=Path, default=Path('/tmp/nazo-state-round5-timing.lock'))
    args = ap.parse_args()
    source, target = args.source.resolve(), args.target.resolve()
    destination = source / RELATIVE
    destination.mkdir(parents=True, exist_ok=True)
    with args.lock.open('a') as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        for name in ['Cargo.toml', 'Cargo.lock', 'main.rs']:
            if destination / name != HERE / name:
                shutil.copy2(HERE / name, destination / name)
        before = inputs(source)
        build_script_sha256 = digest(Path(__file__).resolve())
        command = [args.cargo, '+1.100.0', 'build', '--release', '--locked', '--offline', '-j4',
                   '--manifest-path', str(destination / 'Cargo.toml'), '--target-dir', str(target)]
        started = time.time_ns()
        result = subprocess.run(command, text=True, capture_output=True)
        ended = time.time_ns()
        target.mkdir(parents=True, exist_ok=True)
        (target / 'build.log').write_text(result.stdout + result.stderr)
        if result.returncode:
            raise RuntimeError(f'build failed; see {target / "build.log"}')
        after = inputs(source)
        if before != after:
            raise RuntimeError('source changed during build; no identity receipt published')
        binary = target / 'release/persistence-sync-bench'
        receipt = {'argv': command, 'start_utc_ns': started, 'end_utc_ns': ended,
                   'source': str(source), 'source_files': after, 'binary': str(binary),
                   'binary_sha256': digest(binary),
                   'build_script_sha256': build_script_sha256,
                   'build_environment': {key: os.environ.get(key) for key in
                       ['RUSTFLAGS', 'CARGO_ENCODED_RUSTFLAGS', 'RUSTC', 'RUSTC_WRAPPER',
                        'CARGO_PROFILE_RELEASE_LTO', 'CARGO_PROFILE_RELEASE_CODEGEN_UNITS',
                        'CARGO_PROFILE_RELEASE_OPT_LEVEL', 'CARGO_PROFILE_RELEASE_DEBUG']},
                   'git_head': subprocess.check_output(['git', '-C', str(source), 'rev-parse', 'HEAD'], text=True).strip(),
                   'rustc': subprocess.check_output([str(Path(args.cargo).with_name('rustc')), '+1.100.0', '-Vv'], text=True),
                   'source_unchanged_during_build': True}
        (target / 'build.json').write_text(json.dumps(receipt, indent=2))
        print(json.dumps(receipt, indent=2))

if __name__ == '__main__':
    main()
