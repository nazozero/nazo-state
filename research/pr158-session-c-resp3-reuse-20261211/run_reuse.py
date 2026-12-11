#!/usr/bin/env python3
"""Isolated, exact-source consuming-Vec mechanism gate. No TCP or timing claims."""
from __future__ import annotations

import argparse
import json
from pathlib import Path
import re
import shutil
import sys
import time
import traceback

sys.dont_write_bytecode = True
from inherited_gate import (
    FEATURES, MODULES, PARENT, PARENT_TREE, PRODUCT, PRODUCT_TREE, REQUIRED_TESTS,
    Runner, digest, file_record, freeze_dependencies, now, tree_records, write_json,
)
from prepare_layout import prepare as prepare_layout

REL = 'research/pr158-session-c-resp3-reuse-20261211'
WORKFLOW = '.github/workflows/session-c-resp3-reuse.yml'
REGISTRY = 'docs/convergence/source-manifest.json'
VARIANTS = ('shrunk', 'unshrunk')


def registry_receipt(runner, prefix, head):
    """Preserve every old entry/metadata; permit only exact new research inputs."""
    repo = runner.repo
    baseline_path = runner.run(prefix + '-base-registry', ['git', 'show', PRODUCT + ':' + REGISTRY])
    baseline = json.loads(baseline_path.read_bytes())
    current = json.loads((repo / REGISTRY).read_bytes())
    assert {k: v for k, v in current.items() if k != 'files'} == {k: v for k, v in baseline.items() if k != 'files'}
    old = baseline['files']
    assert len(old) == 2415
    assert all(current['files'].get(path) == row for path, row in old.items())
    paths = runner.run(prefix + '-all-inputs', ['git', 'ls-files', '-z', '--cached', '--others', '--exclude-standard']).read_bytes().decode().split('\0')
    actual = {}
    for rel in paths:
        if not rel or rel == REGISTRY:
            continue
        path = repo / rel
        assert not path.is_symlink(), 'symlink input: ' + rel
        if not path.is_file():
            continue
        assert path.resolve().is_relative_to(repo)
        actual[rel] = {'bytes': path.stat().st_size, 'sha256': digest(path)}
    assert actual == current['files'], 'source-manifest entries must equal every actual tracked/new nonignored file'
    extras = set(actual) - set(old)
    assert extras and all(path == WORKFLOW or path.startswith(REL + '/') for path in extras), sorted(extras)
    changes = set(runner.text(prefix + '-research-diff', ['git', 'diff', '--name-only', PRODUCT, head]).splitlines())
    assert changes == extras | {REGISTRY}, {'changes': sorted(changes), 'expected': sorted(extras | {REGISTRY})}
    assert runner.text(prefix + '-head', ['git', 'rev-parse', 'HEAD']) == head
    assert not runner.text(prefix + '-clean', ['git', 'status', '--porcelain', '--untracked-files=no'])
    return {'head': head, 'base': PRODUCT, 'base_registry': file_record(baseline_path), 'current_registry': file_record(repo / REGISTRY), 'base_count': len(old), 'registered_count': len(actual), 'metadata_and_all_old_entries_unchanged': True, 'added_entries': {path: actual[path] for path in sorted(extras)}, 'all_input_identities': actual}


def same_registry(before, after):
    # git-show receipts live at different log paths; compare their bytes and hash.
    first, second = dict(before), dict(after)
    first['base_registry'] = {k: v for k, v in first['base_registry'].items() if k != 'path'}
    second['base_registry'] = {k: v for k, v in second['base_registry'].items() if k != 'path'}
    return first == second


def prepare_sources(runner, study, identity):
    frozen = study / 'frozen-cross-v2'
    manifest = json.loads((study / 'frozen-manifest.json').read_bytes())
    assert manifest['product'] == PRODUCT and manifest['product_tree'] == PRODUCT_TREE
    assert manifest['parent'] == PARENT and manifest['parent_tree'] == PARENT_TREE
    assert len(manifest['files']) == 12
    assert {row['path'] for row in manifest['files']} == {str(path.relative_to(frozen)) for path in frozen.rglob('*') if path.is_file()}
    for row in manifest['files']:
        path = frozen / row['path']
        assert path.stat().st_size == row['size'] and digest(path) == row['sha256'], row['path']
    source_root = runner.repo / 'crates/nazo-state-server/src'
    checks = []
    for rel in MODULES:
        source = source_root / rel
        assert source.read_bytes() == (frozen / rel).read_bytes(), rel
        record = {'module': rel, 'complete_file': True, 'base_product': file_record(source)}
        if rel != 'resp_codec.rs':
            parent = runner.run('parent-common-' + rel.replace('/', '-'), ['git', 'show', PARENT + ':crates/nazo-state-server/src/' + rel])
            assert parent.read_bytes() == source.read_bytes(), rel
            record['unchanged_from_parent'] = True
        checks.append(record)
    original = runner.run('parent-complete-codec', ['git', 'show', PARENT + ':crates/nazo-state-server/src/resp_codec.rs'])
    assert original.read_bytes() == (frozen / 'reference_codec.rs').read_bytes()
    assert identity['base_commit'] == PRODUCT and identity['base_codec_sha256'] == digest(frozen / 'resp_codec.rs')
    for variant in VARIANTS:
        root = runner.output / 'sources' / variant
        root.mkdir(parents=True)
        variant_root = study / 'variants' / variant
        row = identity['variants'][variant]
        codec = variant_root / 'resp_codec.rs'
        assert digest(codec) == row['source_sha256'] and codec.stat().st_size == row['source_bytes']
        assert digest(variant_root / 'source-vs-3226.patch') == row['patch_sha256']
        for rel in MODULES + ['reference_codec.rs', 'harness.rs', 'cross_source_tests.rs', 'mechanism_probe.rs', 'analyze_ledger.py']:
            destination = root / rel
            destination.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(codec if rel == 'resp_codec.rs' else frozen / rel, destination)
        assert digest(root / 'mechanism_probe.rs') == digest(frozen / 'mechanism_probe.rs')
        probe = (root / 'mechanism_probe.rs').read_text()
        assert probe.count('fn main() {') == 1
        prefix = probe[:probe.index('fn main() {')]
        error_source = prefix + (study / 'error_drop_tail.rs').read_text()
        (root / 'error_probe.rs').write_text(error_source)
        write_json(root / 'error-source-inheritance.json', {'schema': 'resp3-error-probe-source-v1', 'frozen_probe': file_record(root / 'mechanism_probe.rs'), 'prefix_bytes': len(prefix.encode()), 'prefix_exact': True, 'suffix': file_record(study / 'error_drop_tail.rs'), 'error_probe': file_record(root / 'error_probe.rs'), 'separate_from_original_22_cases': True})
        prepare_layout(study, root, root / 'layout', variant)
    return checks


def run_variant(runner, variant, compiler, core_rlib, deps, study):
    out = runner.output / 'variants' / variant
    out.mkdir(parents=True)
    source = runner.output / 'sources' / variant
    variant_work = runner.work / variant
    variant_work.mkdir()
    result = {'variant': variant, 'status': 'running', 'experimental_source': file_record(source / 'resp_codec.rs'), 'published_product': False, 'tests_passed': 0, 'executed_probe': False, 'executed_layout': False, 'executed_error_probe': False, 'performance_claim': False, 'adoption': False}
    binaries = {}
    write_json(out / 'result.json', result)
    common = [compiler, '--edition=2024', '-C', 'debuginfo=0', '-C', 'lto=off', '-C', 'codegen-units=128', '--extern', 'nazo_state=' + str(core_rlib), '-L', 'dependency=' + str(deps)]
    def build(kind, path, test=False):
        binary = variant_work / kind
        arguments = ['--crate-name', 'resp_reuse_' + variant + '_' + kind.replace('-', '_')]
        if test:
            arguments += ['--test']
        runner.run(variant + '-' + kind + '-build', common + arguments + ['-C', 'opt-level=' + ('0' if test else '3'), path, '-o', binary], timeout=150)
        binaries[kind] = file_record(binary)
        write_json(out / 'binary-identities.json', binaries)
        return binary
    try:
        cross = build('cross-tests', source / 'harness.rs', test=True)
        listing = runner.run(variant + '-cross-list', [cross, '--list']).read_text()
        names = [line[:-6] for line in listing.splitlines() if line.endswith(': test')]
        assert len(names) == 26 and len(set(names)) == 26 and REQUIRED_TESTS <= set(names)
        write_json(out / 'test-list.json', {'names': names, 'count': len(names), 'required_cross_tests': sorted(REQUIRED_TESTS)})
        for index, name in enumerate(names):
            log = runner.run(variant + '-test-' + str(index).zfill(3), [cross, '--exact', name, '--test-threads=1', '--nocapture'], timeout=90)
            assert re.search(r'test result: ok\. 1 passed; 0 failed; 0 ignored;', log.read_text()), name
            result['tests_passed'] += 1
            write_json(out / 'result.json', result)
        probe = build('mechanism-probe', source / 'mechanism_probe.rs')
        result['executed_probe'] = True
        runner.run(variant + '-probe', [probe], timeout=180, stdout=out / 'allocation-ledger.jsonl')
        runner.run(variant + '-ledger-analysis', [sys.executable, source / 'analyze_ledger.py', '--input', out / 'allocation-ledger.jsonl', '--output', out / 'allocation-analysis.json'], timeout=30)
        ledger = json.loads((out / 'allocation-analysis.json').read_bytes())
        assert ledger['verified'] and ledger['cases'] == 22 and ledger['ledger_rows'] == 264 and ledger['paired_paths'] == 44
        layout = build('layout-probe', source / 'layout/layout_probe.rs')
        result['executed_layout'] = True
        runner.run(variant + '-layout', [layout], timeout=180, stdout=out / 'layout.jsonl')
        runner.run(variant + '-layout-analysis', [sys.executable, study / 'analyze_layout.py', '--layout', out / 'layout.jsonl', '--ledger', out / 'allocation-ledger.jsonl', '--variant', variant, '--output', out / 'layout-analysis.json'], timeout=30)
        layout_analysis = json.loads((out / 'layout-analysis.json').read_bytes())
        assert layout_analysis['verified'] and layout_analysis['rows'] == 44 and layout_analysis['instrumented_layout_matches_uninstrumented_ready_live']
        errors = build('error-probe', source / 'error_probe.rs')
        result['executed_error_probe'] = True
        runner.run(variant + '-errors', [errors], timeout=120, stdout=out / 'error-ledger.jsonl')
        runner.run(variant + '-errors-analysis', [sys.executable, study / 'analyze_errors.py', '--input', out / 'error-ledger.jsonl', '--output', out / 'error-analysis.json'], timeout=30)
        error_analysis = json.loads((out / 'error-analysis.json').read_bytes())
        assert error_analysis['verified'] and error_analysis['rows'] == 36 and error_analysis['paired_paths'] == 6
        assert all(file_record(Path(row['path'])) == row for row in binaries.values())
        violations = {}
        for scope, pairs in [('original', ledger['deltas']), ('error', error_analysis['pairs'])]:
            for metric, field in [('peak', 'peak_delta_bytes'), ('ready_live', 'ready_live_delta_bytes'), ('allocator_calls', 'allocator_calls_delta')]:
                violations[scope + '_' + metric + '_higher_pairs'] = sum(row[field] > 0 for row in pairs)
        result.update({'status': 'completed', 'tests_passed': 26, 'ledger_rows': 264, 'paired_paths': 44, 'layout_rows': 44, 'error_rows': 36, 'error_paired_paths': 6, 'violations': violations, 'has_positive_delta': any(violations.values()), 'binaries_unchanged': True})
    except Exception as error:
        result.update({'status': 'failed', 'failure_class': 'construction-test-execution-or-analysis', 'error': type(error).__name__ + ': ' + str(error)})
        (out / 'failure.txt').write_text(traceback.format_exc())
    finally:
        result['finished'] = now()
        write_json(out / 'result.json', result)
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--repo', type=Path, required=True)
    parser.add_argument('--output', type=Path, required=True)
    parser.add_argument('--work', type=Path, required=True)
    parser.add_argument('--budget-seconds', type=int, default=960)
    args = parser.parse_args()
    repo, output, work = (path.resolve() for path in (args.repo, args.output, args.work))
    if output.exists() or work.exists() or work.is_relative_to(output) or output.is_relative_to(work) or output.is_relative_to(repo) or work.is_relative_to(repo):
        raise SystemExit('output/work must be new, disjoint directories outside the checkout')
    output.mkdir(parents=True)
    work.mkdir(parents=True)
    for name in ('logs', 'commands', 'sources', 'variants'):
        (output / name).mkdir()
    runner = Runner(repo, output, work, args.budget_seconds)
    result = {'schema': 'session-c-resp3-consuming-gate-v1', 'started': now(), 'status': 'running', 'performance_claim': False, 'adoption': False, 'base_product_core_source': PRODUCT, 'reference_parent': PARENT, 'executed_compile': False, 'variants': {}}
    exit_code = 1
    source_before = harness_before = before_registry = None
    deps = dependencies_before = dependency_sources_before = None
    compiler_before = None
    write_json(output / 'result.json', result)
    try:
        study = Path(__file__).resolve().parent
        assert study == repo / REL, 'Run the committed research entry point inside the checked checkout'
        head = runner.text('checkout-head', ['git', 'rev-parse', 'HEAD'])
        assert runner.text('product-tree', ['git', 'rev-parse', PRODUCT + '^{tree}']) == PRODUCT_TREE
        assert runner.text('parent-tree', ['git', 'rev-parse', PARENT + '^{tree}']) == PARENT_TREE
        assert runner.text('product-parent', ['git', 'show', '-s', '--format=%P', PRODUCT]) == PARENT
        before_registry = registry_receipt(runner, 'before', head)
        write_json(output / 'registry-before.json', before_registry)
        shutil.copytree(study, output / 'harness')
        shutil.copyfile(repo / REGISTRY, output / 'source-manifest.json')
        shutil.copyfile(repo / WORKFLOW, output / 'workflow.yml')
        shutil.copyfile(Path(before_registry['base_registry']['path']), output / 'base-source-manifest.json')
        harness_before = tree_records(output / 'harness')
        assert {path: {'bytes': row['size'], 'sha256': row['sha256']} for path, row in harness_before.items()} == {path[len(REL) + 1:]: row for path, row in before_registry['added_entries'].items() if path.startswith(REL + '/')}
        identity = json.loads((study / 'variants.json').read_bytes())
        checks = prepare_sources(runner, study, identity)
        source_before = tree_records(output / 'sources')
        write_json(output / 'source-before.json', {'head': head, 'base_product_core_source': PRODUCT, 'reference_parent': PARENT, 'module_checks': checks, 'compiled_sources': source_before, 'complete_study_harness': harness_before, 'current_registry': file_record(output / 'source-manifest.json'), 'workflow': file_record(output / 'workflow.yml'), 'variants': identity})
        compiler = Path(runner.text('compiler-location', ['rustup', 'which', '--toolchain', '1.100.0', 'rustc']))
        version = runner.text('compiler-version', [compiler, '--version', '--verbose'])
        assert 'release: 1.100.0' in version
        compiler_before = file_record(compiler)
        runner.env['RUSTC'] = str(compiler)
        cargo_version = runner.text('cargo-version', ['cargo', '+1.100.0', '--version'])
        assert cargo_version.startswith('cargo 1.100.0 ')
        declaration = {
            'head': head, 'base_product_core_source': PRODUCT, 'reference_parent': PARENT,
            'experimental_variant_sources': identity, 'variants_are_published_products': False,
            'features': FEATURES,
            'core_profile': {'opt_level': '0', 'debug': 0, 'lto': False, 'codegen_units': 128, 'debug_assertions': True, 'incremental': False, 'jobs': 2},
            'core_profile_evidence': {'cargo_json_verified': ['features', 'fresh=false', 'opt_level=0', 'debuginfo=0', 'debug_assertions=true', 'test=false'], 'configured_environment_only': ['lto=false', 'codegen_units=128', 'incremental=0'], 'verbose_cargo_rustc_commands_recorded': False},
            'module_profile': {'opt_level': 0, 'debug': 0, 'lto': 'off', 'codegen_units': 128},
            'probe_profile': {'opt_level': 3, 'debug': 0, 'lto': 'off', 'codegen_units': 128},
            'compiler': compiler_before, 'compiler_version': version, 'cargo_version': cargo_version,
            'environment_overrides': {key: value for key, value in runner.env.items() if key.startswith('CARGO_PROFILE_DEV_') or key in ('CARGO_INCREMENTAL', 'PYTHONDONTWRITEBYTECODE', 'RUSTC')},
            'removed_inherited_override_names': runner.removed,
            'variant_order': list(VARIANTS), 'no_counterexample_short_circuit': True,
            'execution_budget_seconds': args.budget_seconds, 'final_source_verification_allowance_seconds': 30,
            'per_variant': {'complete_exact_tests': 26, 'unchanged_probe_cases': 22, 'ledger_rows': 264, 'paired_paths': 44, 'separate_layout_rows': 44, 'separate_error_cases': 3, 'separate_error_rows': 36, 'separate_error_pairs': 6},
            'repeated_parent_rows_are_not_independent_samples': True,
            'exit_policy': {'failed': '1: either required variant fails construction, tests, execution, or analysis; source/dependency identity changes; or common budget is insufficient', 'completed_counterexample': '2: both variants complete, and shrunk has any positive requested-byte peak, ready-live, or allocator-call delta in the original or separate error pairs', 'completed_mechanism_gate': '0: both variants complete with no such positive shrunk delta; not product adoption', 'unshrunk': 'diagnostic only; positive deltas do not short-circuit or decide the candidate outcome'},
            'limits': ['No TCP, server build, benchmark, wall-time, throughput, P99, CPU or RSS claim.', 'One new real core Cargo library build with eight features at O0; no stub. Base-product CI does not validate experimental variant bytes.', 'The request counting allocator is confined to mechanism/error probe executables. Separate layout instrumentation never enters the unchanged 22-case probe.', 'Peak counts requested allocation-layout bytes; usable size, RSS, allocator-internal realloc overlap/copying and OOM behavior remain unobserved.', 'Explicit shrink can call the allocator and fail at a new OOM boundary. Equal addresses do not prove shrink was free or had no internal overlap.', 'Complete harness, registry, workflow, module sources, receipts, raw logs, hashes and dependency inventory are retained. Executable, rlib and dependency bodies are excluded.', 'A positive delta is retained as a counterexample, not relabeled a construction failure. Both variants are attempted within one bounded budget, shrunk first.'],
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
        rlibs = [Path(path).resolve() for path in core['filenames'] if path.endswith('.rlib')]
        assert len(rlibs) == 1
        rlib = rlibs[0]
        assert rlib.is_relative_to(target) and rlib.is_file()
        deps = work / 'frozen-deps'
        dependency_sources_before, dependency_copies = freeze_dependencies(artifacts, target, deps)
        assert str(rlib) in dependency_sources_before
        dependencies_before = tree_records(deps)
        write_json(output / 'build-manifest.json', {'core_artifact': core, 'all_cargo_artifacts': artifacts, 'core_rlib': file_record(rlib), 'dependency_directory': str(deps), 'dependencies': dependencies_before, 'dependency_sources': dependency_sources_before, 'dependency_copies': dependency_copies, 'compiler_path': str(compiler), 'compiler_version': version, 'profile': declaration['core_profile'], 'profile_evidence': declaration['core_profile_evidence']})
        result['core_build_verified'] = True
        for variant in VARIANTS:
            result['variants'][variant] = run_variant(runner, variant, compiler, rlib, deps, study)
            write_json(output / 'result.json', result)
        assert all(result['variants'][variant]['status'] == 'completed' for variant in VARIANTS), 'one or more required variants failed; see retained per-variant evidence'
        result['status'] = 'completed_counterexample' if result['variants']['shrunk']['has_positive_delta'] else 'completed_mechanism_gate'
        result['original_ledger_rows_total'] = 528
        result['separate_error_rows_total'] = 72
        exit_code = 2 if result['status'] == 'completed_counterexample' else 0
    except Exception as error:
        result.update({'status': 'failed', 'error': type(error).__name__ + ': ' + str(error)})
        (output / 'failure.txt').write_text(traceback.format_exc())
    finally:
        # This allowance cannot start/continue builds, probes or tests.
        runner.deadline = max(runner.deadline, time.monotonic() + 30)
        try:
            if before_registry is not None:
                after_registry = registry_receipt(runner, 'after', head)
                write_json(output / 'registry-after.json', after_registry)
                assert same_registry(before_registry, after_registry)
                assert (output / 'source-manifest.json').read_bytes() == (repo / REGISTRY).read_bytes()
                assert (output / 'workflow.yml').read_bytes() == (repo / WORKFLOW).read_bytes()
                result['checkout_and_registry_unchanged'] = True
            if source_before is not None:
                after = tree_records(output / 'sources')
                write_json(output / 'source-after.json', after)
                assert after == source_before
                result['compiled_sources_unchanged'] = True
            if harness_before is not None:
                assert tree_records(output / 'harness') == harness_before
                assert {path: (row['size'], row['sha256']) for path, row in tree_records(study).items()} == {path: (row['size'], row['sha256']) for path, row in harness_before.items()}
                result['complete_harness_unchanged'] = True
            if dependencies_before is not None:
                assert tree_records(deps) == dependencies_before
                assert {path: file_record(Path(path)) for path in dependency_sources_before} == dependency_sources_before
                result['dependencies_unchanged'] = True
            if compiler_before is not None:
                assert file_record(Path(compiler_before['path'])) == compiler_before
                result['compiler_unchanged'] = True
        except Exception as error:
            result.update({'status': 'failed', 'identity_verification_error': type(error).__name__ + ': ' + str(error)})
            (output / 'identity-failure.txt').write_text(traceback.format_exc())
            exit_code = 1
        if result['status'] == 'failed':
            exit_code = 1
        result.update({'finished': now(), 'exit_code': exit_code})
        write_json(output / 'result.json', result)
        write_json(output / 'artifact-identities.json', {rel: row for rel, row in tree_records(output).items() if rel != 'artifact-identities.json'})
        print(json.dumps(result))
    return exit_code


if __name__ == '__main__':
    raise SystemExit(main())
