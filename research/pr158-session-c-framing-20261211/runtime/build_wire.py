"""Compile a versioned TCP-only driver attachment without rebuilding any server."""
import argparse
from datetime import datetime, timezone
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess

HERE = Path(__file__).resolve().parent
SCHEMA = 'pr158-tcp-driver-attachment-v1'


def digest(path):
    with Path(path).open('rb') as file:
        return hashlib.file_digest(file, 'sha256').hexdigest()


def optimization_flags(profile):
    if profile not in ('release', 'ci-release', 'bounded', 'o3-off-128'):
        raise ValueError('unsupported wire-driver profile: '+profile)
    off_128 = profile in ('bounded', 'o3-off-128')
    return ['-C', 'opt-level=3',
            '-C', 'codegen-units='+('128' if off_128 else '1'),
            '-C', 'lto='+('off' if off_128 else 'thin'),
            '-C', 'debuginfo='+('0' if off_128 else '1'),
            '--edition=2024']


def compiler_command(compiler, profile, source, binary):
    return [str(compiler), *optimization_flags(profile),
            '--check-cfg', 'cfg(wire_only)', '--check-cfg', 'cfg(embedded_commands)',
            '--cfg', 'wire_only', str(source), '-o', str(binary)]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--output', required=True, type=Path)
    parser.add_argument('--profile', required=True, choices=['release', 'ci-release', 'bounded', 'o3-off-128'])
    parser.add_argument('--rustc', default=os.environ.get('RUSTC', 'rustc'))
    args = parser.parse_args()
    output = args.output.resolve()
    output.mkdir(parents=True, exist_ok=False)
    compiler = Path(shutil.which(args.rustc) or args.rustc).absolute()
    source = output/'driver.rs'
    before = digest(HERE/'driver.rs')
    shutil.copy2(HERE/'driver.rs', source)
    binary = output/'wire-driver'
    command = compiler_command(compiler, args.profile, source, binary)
    env = os.environ.copy()
    for key in ('RUSTFLAGS', 'CARGO_ENCODED_RUSTFLAGS', 'RUSTC_WRAPPER', 'RUSTC_WORKSPACE_WRAPPER'):
        env.pop(key, None)
    manifest = dict(schema=SCHEMA, complete=False, profile=args.profile,
                    built_at=datetime.now(timezone.utc).isoformat(),
                    builder_sha256=digest(__file__),
                    source=dict(path=str(source), sha256=before),
                    compiler=dict(path=str(compiler), sha256=digest(compiler)),
                    rustc=subprocess.check_output([str(compiler), '-Vv'], env=env, text=True),
                    optimization_flags=optimization_flags(args.profile),
                    command=command, available_surfaces=['tcp', 'tcp4'])
    incomplete = output/'wire-manifest.incomplete.json'
    incomplete.write_text(json.dumps(manifest, indent=2)+'\n')
    log = output/'build.log'
    with log.open('w') as file:
        subprocess.run(command, env=env, stdout=file, stderr=file, check=True)
    if before != digest(HERE/'driver.rs') or before != digest(source):
        raise RuntimeError('driver source changed during compilation')
    if manifest['compiler']['sha256'] != digest(compiler):
        raise RuntimeError('compiler changed during compilation')
    manifest.update(complete=True, binary=dict(path=str(binary), sha256=digest(binary)),
                    build_log=dict(path=str(log), sha256=digest(log)))
    (output/'wire-manifest.json').write_text(json.dumps(manifest, indent=2)+'\n')
    incomplete.unlink()
    print(output/'wire-manifest.json', flush=True)


if __name__ == '__main__':
    main()
