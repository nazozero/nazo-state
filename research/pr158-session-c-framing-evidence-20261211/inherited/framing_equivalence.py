#!/usr/bin/env python3
"""Prepare or run shared framing correctness and allocation mechanism oracles.

The extraction, real RESP encoder/limits, dependency verification and isolated
allocation counter are inherited from session C's array_equivalence.py. This
variant reads immutable git objects for the parent and one explicit candidate
source file, so a moved research branch cannot silently change the baseline.

No compilation or execution occurs without --run. Coordinate the shared heavy
resource lock before --run. This is not a TCP or whole-server performance test.
"""
from __future__ import annotations

import argparse
from datetime import datetime, timezone
import hashlib
import json
import os
import re
import shlex
import subprocess
import textwrap
from pathlib import Path


ROOT = Path('/workspace/scratch/8dd9d871cc6a')
STAGE = Path(__file__).resolve().parent
BASE = '3207c15d75d926846fde6d3e368d4de81a4dca3d'
SERVICE = Path('crates/nazo-state-server/src')


def digest(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def blob(repository: Path, revision: str, relative: Path) -> bytes:
    return subprocess.check_output([
        'git', '-C', str(repository), 'show', f'{revision}:{relative.as_posix()}',
    ])


def function(source: str, name: str) -> str:
    """Use the prior oracle's exact rustfmt-shaped function extraction rule."""
    declarations = list(re.finditer(
        rf'(?m)^(?P<indent>[ \t]*)fn {re.escape(name)}\b', source))
    if len(declarations) != 1:
        raise ValueError(f'expected one function {name}, found {len(declarations)}')
    declaration = declarations[0]
    end = re.search(rf'(?m)^{re.escape(declaration["indent"])}\}}[ \t]*$',
                    source[declaration.end():])
    if end is None:
        raise ValueError(f'no function boundary for {name}')
    result = source[declaration.start():declaration.end() + end.end()]
    return textwrap.dedent(result) + '\n'


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--repository', type=Path, default=ROOT / 'nazo-state-c-study')
    parser.add_argument('--base', default=BASE)
    parser.add_argument('--candidate-source', type=Path, default=STAGE / 'candidate-lib.rs')
    parser.add_argument('--oracle', type=Path, default=STAGE / 'common_oracle.rs')
    parser.add_argument('--probe', type=Path, default=STAGE / 'framing_probe.rs')
    parser.add_argument('--artifacts', type=Path, default=ROOT / 'builds/parent-ci/native.jsonl')
    parser.add_argument('--build-manifest', type=Path,
                        default=ROOT / 'builds/parent-ci/manifest.json')
    parser.add_argument('--out', type=Path, required=True)
    parser.add_argument('--rustc', type=Path)
    parser.add_argument('--run', action='store_true')
    args = parser.parse_args()
    args.out = args.out.resolve()
    args.out.mkdir(parents=True, exist_ok=False)

    build_manifest = json.loads(args.build_manifest.read_text())
    rustc = str(args.rustc or build_manifest['environment']['RUSTC'])
    artifacts = [json.loads(line) for line in args.artifacts.read_text().splitlines() if line.strip()]
    if not any(row.get('reason') == 'build-finished' and row.get('success') for row in artifacts):
        raise ValueError('native artifact log has no successful build-finished record')

    def artifact_libraries(row):
        hashed = {Path(name).with_suffix('.rlib') for name in row.get('filenames', [])
                  if name.endswith('.rmeta') and Path(name).with_suffix('.rlib').is_file()}
        return hashed or {Path(name) for name in row.get('filenames', []) if name.endswith('.rlib')}

    all_libraries = sorted({path for row in artifacts for path in artifact_libraries(row)})
    if not all_libraries or any(not path.is_file() for path in all_libraries):
        raise ValueError('one or more recorded native dependency libraries are missing')
    dependency_records = [row for row in artifacts if row.get('reason') == 'compiler-artifact'
                          and row.get('target', {}).get('name') == 'nazo_state']
    candidates = {path for row in dependency_records for path in artifact_libraries(row)}
    if len(candidates) != 1:
        raise ValueError(f'expected one recorded nazo_state rlib, found {candidates}')
    native_library = candidates.pop()

    source_inputs = {}
    for relative in ['resp.rs', 'resp/inline.rs', 'resp/quoted.rs', 'limits.rs']:
        path = SERVICE / relative
        data = blob(args.repository, args.base, path)
        source_inputs[f'{args.base}:{path.as_posix()}'] = digest(data)
        target = args.out / 'shared' / relative
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_bytes(data)
        if relative.startswith('resp/'):
            (args.out / 'shared' / Path(relative).name).write_bytes(data)
    codec = blob(args.repository, args.base, SERVICE / 'resp_codec.rs')
    source_inputs[f'{args.base}:{SERVICE.as_posix()}/resp_codec.rs'] = digest(codec)
    version = re.search(r'(?ms)^#\[derive[^\n]+\]\npub enum RespVersion \{.*?^\}', codec.decode())
    if not version:
        raise ValueError('cannot extract the exact production RespVersion enum')
    parent = blob(args.repository, args.base, SERVICE / 'lib.rs')
    candidate = args.candidate_source.read_bytes()
    source_inputs[f'{args.base}:{SERVICE.as_posix()}/lib.rs'] = digest(parent)
    source_inputs[str(args.candidate_source.resolve())] = digest(candidate)
    sources = {'parent': parent.decode(), 'candidate': candidate.decode()}
    retain = re.search(r'(?m)^const RETAIN_BUFFER:[^\n]+;', sources['parent'])
    if not retain:
        raise ValueError('missing production RETAIN_BUFFER constant')
    tests = args.oracle.read_text()
    probe = args.probe.read_text()
    source_inputs[str(args.oracle.resolve())] = digest(tests.encode())
    source_inputs[str(args.probe.resolve())] = digest(probe.encode())
    names = re.findall(r'(?m)^fn (partial_array_writes_[a-z_]+)\(', tests)
    if len(names) != 4 or len(set(names)) != 4:
        raise ValueError(f'expected the four shared array tests, found {names}')

    common = ('#![allow(dead_code)]\nuse std::io::{self, Write};\n'
              '#[path = "shared/limits.rs"] mod limits;\n'
              '#[path = "shared/resp.rs"] mod resp;\n'
              f'mod resp_codec {{\n{version.group()}\n}}\n{retain.group()}\n')
    arguments = [rustc, '--edition=2024', '-C', 'opt-level=3', '-C', 'lto=off',
                 '-C', 'codegen-units=1', '-C', 'debuginfo=0',
                 '--extern', f'nazo_state={native_library}']
    directories = {Path(name).parent for row in artifacts for name in row.get('filenames', [])}
    directories.update(path.parent for path in all_libraries)
    for directory in sorted(directories):
        arguments += ['-L', f'dependency={directory}']

    commands = []
    generated = {}
    functions = {}
    for role in ('parent', 'candidate'):
        production = function(sources[role], 'send_large_array')
        functions[role] = digest(production.encode())
        for kind, tail in [('tests', f'#[cfg(test)] mod array_oracles {{\nuse super::*;\n{tests}\n}}\n'),
                           ('probe', probe)]:
            source = args.out / f'{role}_{kind}.rs'
            source.write_text(common + production + tail)
            generated[source.name] = digest(source.read_bytes())
            binary = args.out / f'{role}-{kind}'
            command = [*arguments, '--crate-name', f'framing_{role}_{kind}', str(source), '-o', str(binary)]
            if kind == 'tests':
                command += ['--test', '-C', 'debug-assertions=yes', '-C', 'overflow-checks=yes']
                run = [str(binary), 'array_oracles::partial_array_writes', '--test-threads=1', '--nocapture']
            else:
                command += ['-C', 'debug-assertions=no', '-C', 'overflow-checks=no']
                run = [str(binary)]
            commands.append({'role': role, 'kind': kind, 'compile': command, 'run': run})
    library_hashes = {str(path): digest(path.read_bytes()) for path in all_libraries}
    manifest = {
        'scope': 'extracted-function correctness and allocation mechanism; not TCP performance',
        'frozen_head': args.base, 'source_inputs_sha256': source_inputs,
        'production_function_sha256': functions, 'shared_test_names': names,
        'shared_tests_sha256': digest(tests.encode()), 'generated_sha256': generated,
        'shared_tests_sha256_by_role': {
            role: digest((args.out / f'{role}_tests.rs').read_text().split(
                '#[cfg(test)] mod array_oracles {\nuse super::*;\n', 1)[1].removesuffix('\n}\n').encode())
            for role in ('parent', 'candidate')
        },
        'artifact_log': str(args.artifacts.resolve()),
        'artifact_log_sha256': digest(args.artifacts.read_bytes()),
        'build_manifest': str(args.build_manifest.resolve()),
        'build_manifest_sha256': digest(args.build_manifest.read_bytes()),
        'dependency_records': dependency_records, 'rlib_sha256': library_hashes,
        'commands': commands, 'ran': False,
    }
    manifest_path = args.out / 'manifest.json'
    manifest_path.write_text(json.dumps(manifest, indent=2) + '\n')
    (args.out / 'commands.txt').write_text('\n'.join(
        shlex.join(command[key]) for command in commands for key in ('compile', 'run')) + '\n')
    print(f'Prepared {manifest_path}; compilation requested: {args.run}', flush=True)
    if not args.run:
        return

    manifest['actual_rustc'] = subprocess.check_output([rustc, '-vV'], text=True)
    manifest['process_nice'] = os.getpriority(os.PRIO_PROCESS, 0)
    manifest['executions'] = []
    results = []
    try:
        for command in commands:
            stem = f'{command["role"]}-{command["kind"]}'
            for phase, suffix in [('compile', 'build'), ('run', 'run')]:
                started = datetime.now(timezone.utc).isoformat()
                with (args.out / f'{stem}.{suffix}.log').open('w') as log:
                    completed = subprocess.run(command[phase], stdout=log, stderr=subprocess.STDOUT)
                manifest['executions'].append({
                    'role': command['role'], 'kind': command['kind'], 'phase': phase,
                    'command': command[phase], 'started_utc': started,
                    'finished_utc': datetime.now(timezone.utc).isoformat(),
                    'exit_code': completed.returncode,
                })
                completed.check_returncode()
            output = (args.out / f'{stem}.run.log').read_text()
            if command['kind'] == 'tests':
                if not re.search(r'test result: ok\. 4 passed; 0 failed; 0 ignored;', output):
                    raise ValueError(f'{stem} did not report the four required passing tests')
                actual_tests = re.findall(r'(?m)^test (array_oracles::partial_array_writes_[a-z_]+) \.\.\. ok$', output)
                if len(actual_tests) != 4 or {name.removeprefix('array_oracles::') for name in actual_tests} != set(names):
                    raise ValueError(f'{stem} did not execute exactly the intended shared tests')
                results.append({'role': command['role'], 'kind': 'correctness', 'passed': 4,
                                'tests': [{'name': name, 'status': 'ok'} for name in actual_tests]})
            else:
                rows = [json.loads(line) for line in output.splitlines() if line.strip()]
                if sum(row.get('kind') == 'allocation' for row in rows) != 280:
                    raise ValueError(f'{stem} lacks one or more allocation windows')
                for row in rows:
                    row['role'] = command['role']
                    results.append(row)
        for path, expected in library_hashes.items():
            if digest(Path(path).read_bytes()) != expected:
                raise ValueError(f'dependency changed during oracle execution: {path}')
        manifest['ran'] = True
    finally:
        manifest['results'] = results
        manifest_path.write_text(json.dumps(manifest, indent=2) + '\n')
        (args.out / 'results.jsonl').write_text(''.join(json.dumps(row) + '\n' for row in results))
    print(json.dumps({'manifest': str(manifest_path), 'result_rows': len(results),
                      'mechanism_only': True}), flush=True)


if __name__ == '__main__':
    main()
