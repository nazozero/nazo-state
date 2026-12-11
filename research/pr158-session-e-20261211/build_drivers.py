#!/usr/bin/env python3
"""Link identical research drivers to an exact recorded Cargo build.

Pass Cargo --message-format=json output for one exact default-service build.
The driver profile must equal that build's recorded profile; this helper does
not infer a production release guarantee from a directory name.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess


def sha(path):
    with open(path, 'rb') as f:
        return hashlib.file_digest(f, 'sha256').hexdigest()


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('--artifacts', type=Path, required=True)
    p.add_argument('--rustc', type=Path, required=True)
    p.add_argument('--output', type=Path, required=True)
    p.add_argument('--lto', choices=['off', 'thin'], required=True)
    p.add_argument('--cgu', type=int, required=True)
    p.add_argument('--debug', type=int, required=True)
    p.add_argument('--metadata-only', action='store_true',
                   help='typecheck drivers without creating executable or performance evidence')
    p.add_argument('--test-source', type=Path,
                   help='build only this independent public integration oracle')
    p.add_argument('--drivers', nargs='+', choices=['native', 'json', 'service', 'tcp_pipeline', 'field'],
                   help='select drivers; default is native, json, service')
    p.add_argument('--dependency-directory', type=Path,
                   help='immutable copy of the exact Cargo dependency closure')
    a = p.parse_args()
    if a.test_source and a.drivers:
        p.error('--test-source and --drivers cannot be combined')
    selected = ['oracle'] if a.test_source else (a.drivers or ['native', 'json', 'service'])
    if len(set(selected)) != len(selected):
        p.error('--drivers must not contain duplicates')
    records = []
    for line in a.artifacts.read_text().splitlines():
        try:
            value = json.loads(line)
        except ValueError:
            continue
        if value.get('reason') == 'compiler-artifact':
            records.append(value)
    def target_records(name):
        # build.rs also links a host serde_json with different features. Choose
        # the optimized target library used by JSON/Search, never the first
        # similarly named artifact or an unrelated copied top-level rlib.
        return [r for r in records if r['target']['name'] == name
                and r['profile']['opt_level'] == '3'
                and (name != 'serde_json' or 'preserve_order' in r['features'])]
    def library(name):
        matches = {f for r in target_records(name)
                   for f in r['filenames'] if f.endswith('.rlib')}
        if len(matches) != 1:
            raise ValueError(f'expected one exact {name} rlib, found {matches}')
        path = Path(next(iter(matches)))
        if a.dependency_directory:
            path = a.dependency_directory / path.name
            if not path.is_file():
                raise FileNotFoundError(path)
        return str(path)
    required_libraries = {'serde_json'}
    if any(name != 'tcp_pipeline' for name in selected):
        required_libraries.add('nazo_state')
    if any(name in ('service', 'oracle') for name in selected):
        required_libraries.add('nazo_state_server')
    libraries = {name: library(name) for name in sorted(required_libraries)}
    features = {name: [r['features'] for r in target_records(name)]
                for name in libraries}
    if 'nazo_state' in features and not {'json', 'search', 'vector'} <= set(features['nazo_state'][0]):
        raise ValueError('research drivers require the actual full-service core feature union')
    directories = ([str(a.dependency_directory.resolve())] if a.dependency_directory else
                   sorted({str(Path(f).parent) for r in records for f in r['filenames']}))
    a.output.mkdir(parents=True, exist_ok=False)
    identity = {'rustc': subprocess.check_output([a.rustc, '-Vv'], text=True),
                'artifacts_path': str(a.artifacts.resolve()), 'artifacts_sha256': sha(a.artifacts),
                'features': features, 'libraries': {k: {'path': v, 'sha256': sha(v)}
                                                   for k, v in libraries.items()},
                'profile': {'opt_level': 3, 'lto': a.lto, 'codegen_units': a.cgu, 'debug': a.debug},
                'metadata_only': a.metadata_only, 'dependency_directories': directories,
                'selected_drivers': selected, 'drivers': {}, 'commands': []}
    here = Path(__file__).resolve().parent
    for name in selected:
        source = a.test_source if a.test_source else here / (name + '_driver.rs')
        executable = a.output / (name + ('.rmeta' if a.metadata_only else '-driver'))
        command = [str(a.rustc), '--edition=2024', '-C', 'opt-level=3', '-C', 'lto=' + a.lto,
                   '-C', 'codegen-units=' + str(a.cgu), '-C', 'debuginfo=' + str(a.debug)]
        for directory in directories:
            command += ['-L', 'dependency=' + directory]
        crates = ['serde_json']
        if name != 'tcp_pipeline':
            crates.append('nazo_state')
        if name in ('service', 'oracle'):
            crates.append('nazo_state_server')
        for crate in crates:
            command += ['--extern', crate + '=' + libraries[crate]]
        if a.test_source:
            command += ['--test', '--cfg', 'feature="search"']
        if a.metadata_only:
            command += ['--emit=metadata']
        command += [str(source), '-o', str(executable)]
        identity['commands'].append(command)
        (a.output / 'incomplete.json').write_text(json.dumps(identity, indent=2) + '\n')
        with (a.output / (name + '.log')).open('w') as log:
            subprocess.run(command, check=True, stdout=log, stderr=subprocess.STDOUT)
        identity['drivers'][name] = {'source_sha256': sha(source), 'artifact_sha256': sha(executable),
                                     'executable': not a.metadata_only,
                                     'path': str(executable.resolve())}
    (a.output / 'manifest.json').write_text(json.dumps(identity, indent=2) + '\n')
    (a.output / 'incomplete.json').unlink()


if __name__ == '__main__':
    main()
