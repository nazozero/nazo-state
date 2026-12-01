#!/usr/bin/env python3
"""Restore fixed candidate sources from public baseline + portable patches.

Does not compile, run benchmarks, rewrite historical receipts, or require local
candidate commit objects. Every measured source digest is checked; complete
tree identity is checked where the portable patch includes the full commit. The full-path harness lockfile is derived exactly from the baseline
acceptance lockfile and checked against all historical full-path build receipts.
"""
import argparse
import ast
import hashlib
import io
import json
import shutil
import subprocess
import tarfile
import tomllib
from pathlib import Path

HERE = Path(__file__).resolve().parent
DEFAULT_REPO = HERE.parents[1]
BASE = 'af3f425c13d345e168eddb91dec60ee53baee237'

def digest(data):
    return hashlib.sha256(data).hexdigest()

def git(repo, *args):
    return subprocess.check_output(['git', '-C', str(repo), *args])

def verify_files(source, wanted):
    for name, expected in wanted.items():
        if isinstance(expected, dict): expected = expected['sha256']
        observed = digest((source / name).read_bytes())
        if observed != expected:
            raise RuntimeError(f'Frozen source mismatch: {source.name}/{name}: {observed} != {expected}')

def derive_full_path_lock(source):
    # Preserve Cargo's exact original blocks, including distinct versions of
    # the same package, while selecting the full-path dependency closure.
    text = (source / 'acceptance/Cargo.lock').read_text()
    header, *blocks = text.split('[[package]]\n')
    packages = {}
    for raw in blocks:
        item = tomllib.loads('[[package]]\n' + raw)['package'][0]
        if item['name'] == 'nazo-state-acceptance':
            raw = raw.replace('name = "nazo-state-acceptance"', 'name = "full-path-control"')
            raw = raw.replace(' "kevy-embedded",\n', '').replace(' "serde",\n', '')
            item = tomllib.loads('[[package]]\n' + raw)['package'][0]
        packages[(item['name'], item['version'])] = (item, raw)
    selected, pending = set(), [('full-path-control', '0.1.0')]
    while pending:
        key = pending.pop()
        if key in selected: continue
        selected.add(key)
        for dependency in packages[key][0].get('dependencies', []):
            parts = dependency.split()
            matches = [p for p in packages if p[0] == parts[0] and (len(parts) == 1 or p[1] == parts[1])]
            if len(matches) != 1: raise RuntimeError(f'Ambiguous locked dependency: {dependency}')
            pending.append(matches[0])
    return (header + ''.join('[[package]]\n' + packages[key][1] for key in sorted(selected))).encode()

def full_path_toml():
    # Read the historical driver, without changing or executing it.
    module = ast.parse((HERE / 'full-path/build.py').read_text())
    candidates = [node.args[0].value for node in ast.walk(module)
        if isinstance(node, ast.Call) and isinstance(node.func, ast.Attribute)
        and node.func.attr == 'write_text' and node.args
        and isinstance(node.args[0], ast.Constant) and isinstance(node.args[0].value, str)
        and 'name = "full-path-control"' in node.args[0].value]
    if len(candidates) != 1: raise RuntimeError('Historical full-path manifest template changed')
    return candidates[0].encode()

def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--repo', type=Path, default=DEFAULT_REPO)
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    output = args.output.resolve()
    if output.exists() and any(output.iterdir()): raise SystemExit('Output must be new or empty')
    output.mkdir(parents=True, exist_ok=True)
    manifests = json.loads((HERE / 'candidates/manifest.json').read_text())
    by_label = {m['label']: m for m in manifests}
    source_identity = json.loads((HERE / 'PUBLIC_SOURCE_IDENTITY.json').read_text())
    build = json.loads((HERE / 'full-path/results/fixed-001/BUILD.json').read_text())
    acceptance = json.loads((HERE / 'acceptance-control/BUILD.json').read_text())
    fixed_builds = {m['label']: m for m in build['variants']}
    expected_trees = {'baseline': git(args.repo, 'rev-parse', BASE + '^{tree}').decode().strip(),
        'lazy': by_label['lazy']['local_tree'], 'reader': by_label['reader']['local_tree'],
        'transaction-clock': source_identity['identical_complete_tree']}
    base_archive = git(args.repo, 'archive', '--format=tar', BASE)
    receipt = {'schema': 1, 'baseline': BASE, 'compiled': False, 'benchmarks_run': False, 'snapshots': {}, 'full_path_projects': {}}
    for label in ('baseline', 'lazy', 'reader', 'transaction-clock'):
        source = output / 'snapshots' / label
        source.mkdir(parents=True)
        with tarfile.open(fileobj=io.BytesIO(base_archive)) as archive:
            if any(m.issym() or m.islnk() for m in archive.getmembers()):
                raise RuntimeError('Unexpected link in baseline source export')
            archive.extractall(source, filter='data')
        git(source, 'init', '-q')
        patch_sha = None
        if label != 'baseline':
            record = by_label[label]
            if record['base'] != BASE: raise RuntimeError('Candidate has another baseline')
            patch = HERE / 'candidates' / record['patch']
            patch_sha = digest(patch.read_bytes())
            if patch_sha != record['patch_sha256']: raise RuntimeError('Candidate patch checksum mismatch')
            git(source, 'apply', '--check', '--whitespace=nowarn', str(patch))
            git(source, 'apply', '--whitespace=nowarn', str(patch))
        # This is a fresh isolated source repository, with no generated target
        # or data files. Force stages baseline tracked files despite its ignore rules.
        git(source, 'add', '-f', '--all')
        tree = git(source, 'write-tree').decode().strip()
        # The reader commit also included six ancillary report/log files that
        # were intentionally not part of its code-only portable patch.
        if label != 'reader' and tree != expected_trees[label]:
            raise RuntimeError(f'Complete source tree mismatch: {label}')
        if label in fixed_builds:
            verify_files(source, fixed_builds[label]['source_sha256'])
        if label in ('baseline', 'transaction-clock'):
            variant = next(v for v in acceptance['variants'] if v['label'] == ('baseline' if label == 'baseline' else 'tiny'))
            verify_files(source, variant['files'])
        files = sorted(p for p in source.rglob('*') if p.is_file() and '.git' not in p.relative_to(source).parts)
        receipt['snapshots'][label] = {'path': str(source), 'reconstructed_tree': tree, 'historical_tree': expected_trees[label],
            'matches_historical_complete_tree': tree == expected_trees[label],
            'scope': 'exact measured source; ancillary reader-commit reports not restored' if label == 'reader' else 'exact complete source tree',
            'patch_sha256': patch_sha,
            'files': len(files), 'bytes': sum(p.stat().st_size for p in files),
            'store_sha256': digest((source / 'src/store.rs').read_bytes())}
    lock = derive_full_path_lock(output / 'snapshots/baseline')
    wanted_locks = {variant['cargo_lock_sha256'] for variant in build['variants']}
    if wanted_locks != {digest(lock)}: raise RuntimeError('Derived full-path lock does not match measured inputs')
    harness = (HERE / 'full-path/main.rs').read_bytes()
    if digest(harness) != build['harness_sha256']: raise RuntimeError('Historical measured harness was modified')
    manifest = full_path_toml()
    for label in ('baseline', 'lazy', 'reader'):
        project = output / 'full-path' / label / 'harness'
        source = project.parent / 'source'
        shutil.copytree(output / 'snapshots' / label, source, ignore=shutil.ignore_patterns('.git'))
        project.mkdir()
        (project / 'main.rs').write_bytes(harness)
        (project / 'Cargo.toml').write_bytes(manifest)
        (project / 'Cargo.lock').write_bytes(lock)
        receipt['full_path_projects'][label] = {'manifest': str(project / 'Cargo.toml'),
            'harness_sha256': digest(harness), 'cargo_toml_sha256': digest(manifest), 'cargo_lock_sha256': digest(lock)}
    (output / 'RECONSTRUCTION.json').write_text(json.dumps(receipt, indent=2) + '\n')
    print(json.dumps({'reconstructed': True, 'source_trees': {k:{'tree':v['reconstructed_tree'],'historical_complete_match':v['matches_historical_complete_tree']} for k,v in receipt['snapshots'].items()},
        'exact_full_path_lock_sha256': digest(lock), 'compiled': False, 'benchmarks_run': False}))

if __name__ == '__main__': main()
