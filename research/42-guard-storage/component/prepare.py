"""Construct two small, same-executable controls from the frozen #42 harness."""
import argparse
import hashlib
import json
import os
import shutil
import subprocess
from pathlib import Path

ORIGINAL = {
    'src/main.rs': 'b63078257f7406bf9c2e8578d42e0395874fad66d1d5e9780e57d73eed983a45',
    'Cargo.toml': 'af662a3f18cbf44213bc9d5f401130fa3d572457e1f5b3a9de38731f3cdf5460',
    'Cargo.lock': '8150607d2aa387e4fe314b4ed7104cad798fa71a7a6e78b46b3d99d22a10f763',
}
BASE = '42fbfe23eae90b58c7a8dc713daeee991f2a7d6bf687644fae517d1574df0053'
CANDIDATE = '6dd9fafafe77306bd0902a756362e899a773d34da9d32ae5800cd3dbe82716e7'

def digest(path):
    with path.open('rb') as f:
        return hashlib.file_digest(f, 'sha256').hexdigest()

def replace_one(text, old, new):
    if text.count(old) != 1:
        raise ValueError('unexpected reference source: ' + old)
    return text.replace(old, new)

def scalar_control(text):
    text = replace_one(text, 'type Value = [u64; 8]', 'type Value = i64')
    start, end = text.index('fn value('), text.index('fn fold(')
    text = text[:start] + '''fn value(_index: usize, counter: u64) -> Value { counter as i64 }
fn consume(v: &Value) -> u64 { *v as u64 }
''' + text[end:]
    for key in ['first', 'second']:
        old = f'expect("{key} key").value[0]'
        text = replace_one(text, old, f'expect("{key} key").value.to_owned() as u64')
    text = replace_one(text, 'let old_a = values[a][0];', 'let old_a = values[a] as u64;')
    text = replace_one(text, 'let old_b = values[a + 1][0];', 'let old_b = values[a + 1] as u64;')
    return replace_one(text, 'native [u64;8], 64 bytes', 'native i64, 8 bytes')

def main():
    p = argparse.ArgumentParser(description=__doc__)
    for argument in ['archive', 'base', 'candidate', 'work']:
        p.add_argument('--' + argument, required=True, type=Path)
    args = p.parse_args()
    archive = args.archive / 'research/42-cost-isolation/transaction-clock-control'
    for file, expected in ORIGINAL.items():
        if digest(archive/file) != expected:
            raise ValueError('archive mismatch: ' + file)
    if digest(args.base/'src/store.rs') != BASE or digest(args.candidate/'src/store.rs') != CANDIDATE:
        raise ValueError('engine identity mismatch')
    if args.work.exists() and any(args.work.iterdir()):
        raise ValueError('use a fresh build directory')
    args.work.mkdir(parents=True, exist_ok=True)
    os.environ['RUSTUP_TOOLCHAIN'] = '1.100.0'
    version = subprocess.check_output(['rustc', '-vV'], text=True)
    if 'release: 1.100.0\n' not in version:
        raise ValueError('Rust 1.100.0 required')
    build = {
        'archive_commit': '72ad24732422f5c180f4133f5d61220ea9541e38', 'archive_sha256': ORIGINAL,
        'baseline_store_sha256': BASE, 'candidate_store_sha256': CANDIDATE,
        'rustc': version,
        'cargo': subprocess.check_output(['cargo', '-V'], text=True).strip(), 'controls': {},
    }
    for name in ['i64', 'inline64']:
        path = args.work / name
        (path/'src').mkdir(parents=True)
        (path/'sources').mkdir()
        for kind, root in [('baseline', args.base), ('candidate', args.candidate)]:
            shutil.copyfile(root/'src/store.rs', path/'sources'/f'{kind}.rs')
        cargo = replace_one((archive/'Cargo.toml').read_text(), '[dependencies]', '[dependencies]\nsmallvec = "=1.16.6"')
        lock = replace_one((archive/'Cargo.lock').read_text(), ' "serde_json",\n]', ' "serde_json",\n "smallvec",\n]')
        (path/'Cargo.toml').write_text(cargo)
        (path/'Cargo.lock').write_text(lock)
        source = (archive/'src/main.rs').read_text()
        (path/'src/main.rs').write_text(scalar_control(source) if name == 'i64' else source)
        (path/'source-manifest.json').write_text(json.dumps({'baseline':BASE, 'candidate':CANDIDATE, 'payload':name}))
        command = ['cargo', 'build', '--release', '--offline', '--locked', '--target-dir', str((args.work/'target').resolve())]
        subprocess.run(command, cwd=path, check=True)
        shutil.copy(args.work/'target/release/transaction-clock-control', args.work/name/'control')
        build['controls'][name] = {
            'sha256': digest(path/'control'), 'main_sha256': digest(path/'src/main.rs'),
            'manifest_sha256': digest(path/'Cargo.toml'), 'lock_sha256': digest(path/'Cargo.lock'),
            'command': command,
        }
    (args.work/'build.json').write_text(json.dumps(build, indent=2)+'\n')

if __name__ == '__main__':
    main()
