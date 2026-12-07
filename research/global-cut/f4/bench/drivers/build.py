#!/usr/bin/env python3
"""Build the same standalone Rust benchmark against an exact workspace and adapter."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess

here = Path(__file__).resolve().parent
parser = argparse.ArgumentParser()
parser.add_argument('engine', type=Path)
parser.add_argument('adapter', type=Path)
parser.add_argument('binary', type=Path)
parser.add_argument('--target-dir', type=Path, required=True)
parser.add_argument('--features', default='fixed-clock')
parser.add_argument('--incremental-save', action='store_true')
parser.add_argument('--package', default='nazo-state')
args = parser.parse_args()
root = args.engine.resolve()
binary = args.binary.resolve()
binary.parent.mkdir(parents=True, exist_ok=True)
env = os.environ.copy()
env['CARGO_TARGET_DIR'] = str(args.target_dir.resolve())
# Match the main crate's release settings for standalone research crates.
profile = {'CARGO_PROFILE_RELEASE_LTO': 'thin', 'CARGO_PROFILE_RELEASE_CODEGEN_UNITS': '1',
           'CARGO_PROFILE_RELEASE_DEBUG': '1'}
env.update(profile)
adapter = args.adapter.resolve()
env['NAZO_BENCH_ADAPTER'] = str(adapter)
cargo = ['cargo', 'build', '--locked', '--release', '-p', args.package, '--lib',
         '--message-format=json']
if args.features:
    cargo += ['--features', args.features]
crate = args.package.replace('-', '_')
output = subprocess.check_output(cargo, cwd=root, env=env, text=True)
rlibs = [Path(f) for line in output.splitlines() if (x := json.loads(line)).get('target', {}).get('name') == crate
         for f in x.get('filenames', []) if f.endswith('.rlib')]
assert len(rlibs) == 1, rlibs
profile_dir = Path(env['CARGO_TARGET_DIR']) / 'release'
# Cargo's release layout changed in Rust 1.100.0. Select directories containing
# Rust dependencies in either layout. rustc resolves their identity by hash.
deps = sorted({p.parent for pattern in ('*.rlib', '*.so') for p in profile_dir.rglob(pattern)})
rust = ['rustc', '--edition=2024', '-C', 'opt-level=3', '-C', 'codegen-units=1', '-C', 'debuginfo=1',
        '--extern', f'{crate}={rlibs[0]}',
        *(arg for d in deps for arg in ['-L', f'dependency={d}']), str(here / 'bench.rs'), '-o', str(binary)]
if args.incremental_save:
    rust += ['--cfg', 'bench_delta']
subprocess.run(rust, cwd=root, env=env, check=True)
def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()

sources = [root / 'Cargo.lock', root / 'Cargo.toml', *sorted((root / 'src').rglob('*.rs'))]
meta = {'binary': sha(binary), 'rlib': sha(rlibs[0]), 'adapter': sha(adapter), 'driver': sha(here / 'bench.rs'),
        'sources': {str(p.relative_to(root)): sha(p) for p in sources},
        'rustc': subprocess.check_output(['rustc', '-vV'], text=True),
        'release_profile': profile, 'cargo_command': cargo, 'rustc_command': rust}
binary.with_name(binary.name + '.build.json').write_text(json.dumps(meta, indent=2) + '\n')
