#!/usr/bin/env python3
"""Exact-source RESP3 correctness and allocation gate; no service/performance run."""
from __future__ import annotations

import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import signal
import subprocess
import sys
import time
import traceback
from datetime import datetime, timezone

PRODUCT = '3226f1cd42d45da09893312179d9f5096c01143a'
PRODUCT_TREE = '34deb721fd539a0c54bb236e97d85bad09725465'
PARENT = '3207c15d75d926846fde6d3e368d4de81a4dca3d'
PARENT_TREE = 'c91a238e945668baa3a291efc6ee47609bcacc4b'
FEATURES = ['fixed-clock', 'json', 'key-watch', 'persistence', 'probabilistic', 'search', 'timeseries', 'vector']
REL = 'research/pr158-session-c-resp3-gate-20261211'
WORKFLOW = '.github/workflows/session-c-resp3-gate.yml'
MODULES = ['resp_codec.rs', 'resp.rs', 'limits.rs', 'resp/inline.rs', 'resp/quoted.rs']
REQUIRED_TESTS = {
    'cross_source_tests::full_parent_projection_public_wire_errors_fragments_and_reset',
    'cross_source_tests::full_parent_partial_prefix_shrink_and_recovery',
    'cross_source_tests::full_parent_wide_projection_and_following_command',
    'cross_source_tests::full_parent_decode_encode_limits_types_and_exact_error_precedence',
    'cross_source_tests::full_parent_caller_constructed_encode_rollback_limits_and_depth',
}


def now():
    return datetime.now(timezone.utc).isoformat()


def digest(path):
    hasher = hashlib.sha256()
    with path.open('rb') as source:
        for block in iter(lambda: source.read(1024 * 1024), b''):
            hasher.update(block)
    return hasher.hexdigest()


def file_record(path):
    return {'path': str(path.resolve()), 'size': path.stat().st_size, 'sha256': digest(path)}


def write_json(path, value):
    path.write_text(json.dumps(value, indent=2) + '\n')


def tree_records(root):
    return {str(p.relative_to(root)): file_record(p) for p in sorted(root.rglob('*')) if p.is_file()}


def freeze_dependencies(artifacts, target, destination):
    # Cargo 1.100 can put each crate in build/<crate>/<hash>/out. The actual
    # artifact filenames, not an assumed target/debug/deps layout, are inputs.
    destination.mkdir()
    sources = {}
    copies = []
    for artifact in artifacts:
        for name in artifact['filenames']:
            source = Path(name).resolve()
            if source.suffix not in ('.rlib', '.rmeta', '.so', '.dylib', '.dll', '.a', '.lib'):
                continue
            assert source.is_relative_to(target) and source.is_file(), str(source)
            if str(source) in sources:
                continue
            identity = file_record(source)
            sources[str(source)] = identity
            copy = destination / source.name
            if copy.exists():
                assert digest(copy) == identity['sha256'], 'dependency filename collision: ' + source.name
            else:
                shutil.copyfile(source, copy)
            assert copy.stat().st_size == identity['size'] and digest(copy) == identity['sha256']
            copies.append({'source': identity, 'frozen': file_record(copy)})
    assert sources, 'Cargo did not expose any library artifacts'
    return sources, copies


class Runner:
    def __init__(self, repo, output, work, seconds):
        self.repo, self.output, self.work = repo, output, work
        self.deadline = time.monotonic() + seconds
        self.env = os.environ.copy()
        self.removed = [key for key in ('RUSTFLAGS', 'CARGO_ENCODED_RUSTFLAGS', 'RUSTC_WRAPPER', 'RUSTC_WORKSPACE_WRAPPER') if self.env.pop(key, None) is not None]
        self.env.update({
            'CARGO_TERM_COLOR': 'never', 'PYTHONDONTWRITEBYTECODE': '1',
            'CARGO_INCREMENTAL': '0', 'CARGO_PROFILE_DEV_OPT_LEVEL': '0',
            'CARGO_PROFILE_DEV_DEBUG': '0', 'CARGO_PROFILE_DEV_LTO': 'false',
            'CARGO_PROFILE_DEV_CODEGEN_UNITS': '128',
        })

    def run(self, name, argv, timeout=60, stdout=None):
        stdout = stdout or self.output / 'logs' / (name + '.stdout.log')
        stderr = self.output / 'logs' / (name + '.stderr.log')
        remaining = self.deadline - time.monotonic()
        if remaining <= 0:
            raise TimeoutError('global gate budget exhausted before ' + name)
        record = {'name': name, 'argv': [str(v) for v in argv], 'cwd': str(self.repo), 'started': now(), 'timeout_seconds': min(timeout, remaining), 'stdout': str(stdout), 'stderr': str(stderr)}
        write_json(self.output / 'commands' / (name + '.json'), record)
        with stdout.open('wb') as out, stderr.open('wb') as err:
            process = subprocess.Popen(argv, cwd=self.repo, env=self.env, stdout=out, stderr=err, start_new_session=True)
            try:
                record['exit_code'] = process.wait(timeout=record['timeout_seconds'])
            except subprocess.TimeoutExpired:
                record['timed_out'] = True
                os.killpg(process.pid, signal.SIGTERM)
                try:
                    process.wait(timeout=3)
                except subprocess.TimeoutExpired:
                    os.killpg(process.pid, signal.SIGKILL)
                    process.wait()
                record['exit_code'] = process.returncode
        record['finished'] = now()
        record['stdout_file'] = file_record(stdout)
        record['stderr_file'] = file_record(stderr)
        write_json(self.output / 'commands' / (name + '.json'), record)
        if record.get('timed_out') or record['exit_code'] != 0:
            raise RuntimeError('command failed; see retained receipt: ' + name)
        return stdout

    def text(self, name, argv, timeout=60):
        return self.run(name, argv, timeout).read_text().strip()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--repo', type=Path, required=True)
    parser.add_argument('--output', type=Path, required=True)
    parser.add_argument('--work', type=Path, required=True)
    parser.add_argument('--budget-seconds', type=int, default=960)
    args = parser.parse_args()
    repo, output, work = (p.resolve() for p in (args.repo, args.output, args.work))
    if output.exists() or work.exists() or work.is_relative_to(output) or output.is_relative_to(work):
        raise SystemExit('output/work must be new, disjoint directories')
    output.mkdir(parents=True)
    work.mkdir(parents=True)
    for directory in ['logs', 'commands', 'sources']:
        (output / directory).mkdir()
    runner = Runner(repo, output, work, args.budget_seconds)
    result = {'schema': 'session-c-resp3-mechanism-gate-v1', 'started': now(), 'status': 'running', 'performance_claim': False, 'adoption': False, 'executed_compile': False, 'executed_tests': False, 'executed_probe': False, 'product': PRODUCT, 'parent': PARENT}
    source_before = None
    tracked = []
    exit_code = 1
    write_json(output / 'result.json', result)
    try:
        study = Path(__file__).resolve().parent
        frozen = study / 'frozen-cross-v2'
        manifest = json.loads((study / 'frozen-manifest.json').read_text())
        assert manifest['product'] == PRODUCT and manifest['product_tree'] == PRODUCT_TREE
        assert manifest['parent'] == PARENT and manifest['parent_tree'] == PARENT_TREE
        for row in manifest['files']:
            path = frozen / row['path']
            assert path.stat().st_size == row['size'] and digest(path) == row['sha256'], row['path']
        shutil.copyfile(study / 'frozen-manifest.json', output / 'frozen-manifest.json')
        shutil.copyfile(study / 'run_gate.py', output / 'run_gate.py')
        head = runner.text('checkout-head', ['git', 'rev-parse', 'HEAD'])
        assert not runner.text('checkout-clean', ['git', 'status', '--porcelain', '--untracked-files=no'])
        assert runner.text('product-tree', ['git', 'rev-parse', PRODUCT + '^{tree}']) == PRODUCT_TREE
        assert runner.text('parent-tree', ['git', 'rev-parse', PARENT + '^{tree}']) == PARENT_TREE
        assert runner.text('product-parent', ['git', 'show', '-s', '--format=%P', PRODUCT]) == PARENT
        changes = runner.text('research-only-diff', ['git', 'diff', '--name-only', PRODUCT, head]).splitlines()
        assert all(path == WORKFLOW or path.startswith(REL + '/') for path in changes), changes
        source_root = repo / 'crates/nazo-state-server/src'
        source_checks = []
        for rel in MODULES:
            source, snapshot = source_root / rel, frozen / rel
            assert source.read_bytes() == snapshot.read_bytes(), rel
            destination = output / 'sources' / rel
            destination.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(source, destination)
            row = {'source_path': str(source), 'snapshot': rel, **file_record(destination), 'complete_file': True}
            if rel != 'resp_codec.rs':
                parent_file = runner.run('parent-common-' + rel.replace('/', '-'), ['git', 'show', PARENT + ':crates/nazo-state-server/src/' + rel])
                assert parent_file.read_bytes() == source.read_bytes(), rel
                row['identical_to_parent'] = True
            source_checks.append(row)
        reference = runner.run('parent-complete-codec', ['git', 'show', PARENT + ':crates/nazo-state-server/src/resp_codec.rs'], stdout=output / 'sources/reference_codec.rs')
        assert reference.read_bytes() == (frozen / 'reference_codec.rs').read_bytes()
        for rel in ['harness.rs', 'cross_source_tests.rs', 'mechanism_probe.rs', 'analyze_ledger.py']:
            shutil.copyfile(frozen / rel, output / 'sources' / rel)
        source_before = tree_records(output / 'sources')
        tracked = runner.run('tracked-product-inputs', ['git', 'ls-files', '-z', '--', 'src', 'crates', 'Cargo.toml', 'Cargo.lock', 'build.rs', 'rust-toolchain.toml', '.cargo']).read_bytes().decode().split('\0')
        tracked = [path for path in tracked if path]
        assert 'Cargo.toml' in tracked and 'Cargo.lock' in tracked
        product_before = {path: file_record(repo / path) for path in tracked}
        write_json(output / 'source-before.json', {'head': head, 'product': PRODUCT, 'parent': PARENT, 'module_checks': source_checks, 'compiled_sources': source_before, 'product_inputs': product_before})
        compiler = Path(runner.text('compiler-location', ['rustup', 'which', '--toolchain', '1.100.0', 'rustc']))
        version = runner.text('compiler-version', [compiler, '--version', '--verbose'])
        assert 'release: 1.100.0' in version
        runner.env['RUSTC'] = str(compiler)
        cargo_version = runner.text('cargo-version', ['cargo', '+1.100.0', '--version'])
        assert cargo_version.startswith('cargo 1.100.0 ')
        declaration = {
            'head': head, 'product': PRODUCT, 'parent': PARENT, 'features': FEATURES,
            'core_profile': {'opt_level': '0', 'debug': 0, 'lto': False, 'codegen_units': 128, 'debug_assertions': True, 'incremental': False, 'jobs': 2},
            'module_profile': {'opt_level': 0, 'debug': 0, 'lto': 'off', 'codegen_units': 128},
            'probe_profile': {'opt_level': 3, 'debug': 0, 'lto': 'off', 'codegen_units': 128},
            'compiler': file_record(compiler), 'compiler_version': version, 'cargo_version': cargo_version,
            'removed_inherited_override_names': runner.removed,
            'cases': 22, 'paths_per_case': 2, 'arms': 2, 'stages': 3, 'ledger_rows': 264,
            'source_evidence': 'complete five candidate modules plus original parent codec; helper bytes identical to frozen cross-v2',
            'limits': ['No Connection/TCP/server build, benchmark or service-level inference.', 'Core is a new real Cargo library build with all eight declared features, O0; not a stub or the old O3 core receipt.', 'The request allocator exists only in the separate probe executable.', 'Peak counts live requested layout bytes; not RSS, usable size or internal realloc overlap.', 'Artifacts retain complete source snapshots, commands, hashes, dependency inventory and raw logs; ELF/rlib/dependency bytes are excluded.', 'Any positive requested-byte peak delta is retained as a counterexample and exits 2; zero such deltas is not product adoption.'],
        }
        write_json(output / 'declaration.json', declaration)
        target = work / 'target'
        result['executed_compile'] = True
        cargo_log = runner.run('core-build', ['cargo', '+1.100.0', 'build', '--locked', '--lib', '-p', 'nazo-state', '--no-default-features', '--features', ','.join(FEATURES), '--message-format=json-render-diagnostics', '--jobs', '2', '--target-dir', target], timeout=720, stdout=output / 'core-build.jsonl')
        messages = [json.loads(line) for line in cargo_log.read_text().splitlines() if line.strip()]
        artifacts = [row for row in messages if row.get('reason') == 'compiler-artifact']
        core = [row for row in artifacts if row['target']['name'] == 'nazo_state' and 'lib' in row['target']['kind']]
        assert len(core) == 1
        core = core[0]
        assert sorted(core['features']) == FEATURES, core['features']
        assert core['fresh'] is False and core['profile']['opt_level'] == '0' and core['profile']['test'] is False
        assert core['profile']['debuginfo'] == 0 and core['profile']['debug_assertions'] is True
        assert any(row.get('reason') == 'build-finished' and row.get('success') is True for row in messages)
        rlibs = [Path(path) for path in core['filenames'] if path.endswith('.rlib')]
        assert len(rlibs) == 1
        rlib = rlibs[0].resolve()
        assert rlib.is_relative_to(target) and rlib.is_file()
        deps = work / 'frozen-deps'
        dependency_sources_before, dependency_copies = freeze_dependencies(artifacts, target, deps)
        assert str(rlib) in dependency_sources_before
        dependencies_before = tree_records(deps)
        build_manifest = {'core_artifact': core, 'all_cargo_artifacts': artifacts, 'core_rlib': file_record(rlib), 'dependency_directory': str(deps), 'dependencies': dependencies_before, 'dependency_sources': dependency_sources_before, 'dependency_copies': dependency_copies, 'compiler_path': str(compiler), 'compiler_version': version, 'profile': declaration['core_profile']}
        write_json(output / 'build-manifest.json', build_manifest)
        result['core_build_verified'] = True
        module_binary, probe_binary = work / 'cross-tests', work / 'mechanism-probe'
        common = [compiler, '--edition=2024', '-C', 'debuginfo=0', '-C', 'lto=off', '-C', 'codegen-units=128', '--extern', 'nazo_state=' + str(rlib), '-L', 'dependency=' + str(deps)]
        runner.run('cross-build', common + ['--crate-name', 'resp_module_review', '--test', '-C', 'opt-level=0', output / 'sources/harness.rs', '-o', module_binary], timeout=150)
        binaries = {'cross_tests': file_record(module_binary)}
        listing = runner.run('cross-list', [module_binary, '--list']).read_text()
        names = [line[:-6] for line in listing.splitlines() if line.endswith(': test')]
        assert len(names) == 26 and len(set(names)) == len(names) and REQUIRED_TESTS <= set(names)
        write_json(output / 'test-list.json', {'names': names, 'count': len(names), 'required_cross_tests': sorted(REQUIRED_TESTS)})
        result['executed_tests'] = True
        result['tests_passed'] = 0
        for index, name in enumerate(names):
            log = runner.run('test-' + str(index).zfill(3), [module_binary, '--exact', name, '--test-threads=1', '--nocapture'], timeout=90)
            assert re.search(r'test result: ok\. 1 passed; 0 failed; 0 ignored;', log.read_text()), name
            result['tests_passed'] += 1
        runner.run('probe-build', common + ['--crate-name', 'resp3_mechanism', '-C', 'opt-level=3', output / 'sources/mechanism_probe.rs', '-o', probe_binary], timeout=150)
        binaries['mechanism_probe'] = file_record(probe_binary)
        write_json(output / 'binary-identities.json', binaries)
        result['executed_probe'] = True
        runner.run('probe', [probe_binary], timeout=180, stdout=output / 'allocation-ledger.jsonl')
        runner.run('ledger-analysis', [sys.executable, output / 'sources/analyze_ledger.py', '--input', output / 'allocation-ledger.jsonl', '--output', output / 'allocation-analysis.json'], timeout=30)
        analysis = json.loads((output / 'allocation-analysis.json').read_text())
        assert analysis['verified'] and analysis['cases'] == 22 and analysis['ledger_rows'] == 264 and analysis['paired_paths'] == 44
        assert tree_records(deps) == dependencies_before
        assert {path: file_record(Path(path)) for path in dependency_sources_before} == dependency_sources_before
        assert file_record(module_binary) == binaries['cross_tests'] and file_record(probe_binary) == binaries['mechanism_probe']
        result['ledger_verified'] = True
        result['peak_higher_pairs'] = analysis['peak_higher_pairs']
        result['status'] = 'completed_counterexample' if analysis['peak_higher_pairs'] else 'completed_mechanism_gate'
        exit_code = 2 if analysis['peak_higher_pairs'] else 0
    except BaseException as error:
        result['status'] = 'failed'
        result['failure'] = {'type': type(error).__name__, 'message': str(error), 'traceback': traceback.format_exc()}
    finally:
        try:
            if source_before is not None:
                source_after = tree_records(output / 'sources')
                product_after = {path: file_record(repo / path) for path in tracked}
                write_json(output / 'source-after.json', {'compiled_sources': source_after, 'product_inputs': product_after})
                assert source_after == source_before and product_after == product_before
                result['source_unchanged'] = True
        except BaseException as error:
            result['source_unchanged'] = False
            result['final_verification_failure'] = {'type': type(error).__name__, 'message': str(error)}
            result['status'] = 'failed'
            exit_code = 1
        result['finished'] = now()
        result['exit_code'] = exit_code
        write_json(output / 'result.json', result)
        print(json.dumps(result))
    return exit_code


if __name__ == '__main__':
    raise SystemExit(main())
