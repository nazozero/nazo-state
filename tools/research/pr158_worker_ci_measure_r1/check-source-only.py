"""Offline source/JSON/AST proof only; no helper import, compiler or product execution."""
from pathlib import Path
import ast
import copy
import difflib
import hashlib
import json
import random

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
OLD = ROOT / 'recovery/completion-ci-measure-r2'
BUILD = ROOT / 'recovery/worker-affinity-service-build-r1'


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def read(path):
    return json.loads(path.read_text())


def function(path, name):
    source = path.read_text()
    node = next(node for node in ast.parse(source).body if isinstance(node, (ast.FunctionDef, ast.AsyncFunctionDef)) and node.name == name)
    return '\n'.join(source.splitlines()[node.lineno - 1:node.end_lineno])


def literal(path, name):
    for node in ast.parse(path.read_text()).body:
        if isinstance(node, ast.Assign) and any(isinstance(target, ast.Name) and target.id == name for target in node.targets):
            return ast.literal_eval(node.value)
    raise AssertionError(name)


def main():
    assert not (HERE / 'artifact-pins.json').exists(), 'This proof is for the unbound source template only'
    pins = read(OLD / 'source-pins.json')
    assert all(sha(OLD / name) == row['sha256'] and (OLD / name).stat().st_size == row['bytes'] for name, row in pins.items())
    derivation = read(HERE / 'derivation.json')
    ast_files = []
    for path in sorted(HERE.rglob('*.py')):
        ast.parse(path.read_text(), filename=str(path))
        ast_files.append(str(path.relative_to(HERE)))
    executable_deltas = []
    for name, changes in derivation['exact_executable_replacements'].items():
        new = (HERE / name).read_text()
        expected = (OLD / name).read_text()
        for old, updated in changes:
            assert old in expected
            expected = expected.replace(old, updated)
        assert new == expected, name
        restored = new
        for old, updated in reversed(changes):
            assert updated in restored
            restored = restored.replace(updated, old)
        assert restored == (OLD / name).read_text(), name
        executable_deltas.append(name)
    exact_paths = [
        'owned_runner.py', 'verify_ordinary.py', 'expected-orders.json', 'case-budgets.json',
        'budget-prospective.json', 'budget-reference/common-predicate-diagnosis.json',
        *['ordinary/' + name for name in ('driver.rs', 'run.py', 'service_launch.py', 'summary.py')],
        'lua/service_launch.py',
        *['cases/lua-' + mode + '.json' for mode in ('memory', 'write', 'sync')],
        *['frozen-original/' + name for name in ('bounded_rustc.sh', 'build.py', 'driver.rs', 'run.py', 'summary.py')],
        'R1-to-R2-change-receipt.json', 'R1-to-R2.diff', 'cargo-parser-offline-results.json',
        'check-cargo-parser-offline.py',
    ]
    for name in exact_paths:
        assert (HERE / name).read_bytes() == (OLD / name).read_bytes(), name
    tested_functions = {}
    for name, functions in {
        'artifact_import.py': ['cargo_rows', 'selected', 'link_profiles', 'release_contract', 'localize_role'],
        'ci-measure.py': ['capture_host', 'preserve_original_records', 'planned_order', 'paired_controls'],
        'lua/run.py': ['run_cell', 'bounds', 'snapshot', 'validate_case'],
    }.items():
        for item in functions:
            assert function(HERE / name, item) == function(OLD / name, item), (name, item)
        tested_functions[name] = functions
    builder = read(HERE / 'builder-sources.json')
    assert len(builder) == 14 and set(builder) == set(literal(HERE / 'builder/common.py', 'SOURCES'))
    for name, value in builder.items():
        assert sha(HERE / 'builder' / name) == sha(BUILD / name) == value
    unchanged_builder = [name for name in builder if (HERE / 'builder' / name).read_bytes() == (OLD / 'builder' / name).read_bytes()]
    assert len(unchanged_builder) == 11
    products = read(HERE / 'products.json')
    expected_sources = literal(HERE / 'builder/common.py', 'CURRENT_SOURCES')
    assert set(products) == {'parent', 'worker'}
    assert {value['source']: value['tree'] for value in products.values()} == expected_sources
    assert expected_sources == literal(HERE / 'builder/build.py', 'EXPECTED_SOURCES')
    for role, product in products.items():
        assert product['archive_role'] == role
        assert product['run_id'] == 48870209774 and product['harness'] == 'bd6f1282a288c2b462e8b11db740664d2504517c'
        assert product['artifact'] == f'pr158-o3-worker-affinity-d349-default-{role}-48870209774'
        assert product['builder_kind'] == literal(HERE / 'builder/common.py', 'CURRENT_BUILDER')
        assert product['ci_wrapper_sha256'] == sha(BUILD / 'ci-build.py')
        assert product['native_features'] == literal(HERE / 'builder/common.py', 'NATIVE_FEATURES')
        assert product['server_features'] == literal(HERE / 'builder/common.py', 'SERVER_FEATURES')
    old_plan, plan = read(OLD / 'plan.json'), read(HERE / 'plan.json')
    assert plan['jobs'] == old_plan['jobs']
    for key in set(plan) - {'schema', 'roles', 'source_scope'}:
        assert plan[key] == old_plan[key], key
    assert plan['roles'] == {'p0': 'parent', 'c0': 'worker', 'p1': 'parent'}
    assert plan['role_order'] == ['p0', 'c0', 'p1'] and plan['total_cells'] == 1377
    expected_orders = read(HERE / 'expected-orders.json')
    counts = {}
    for name, job in plan['jobs'].items():
        params = job['parameters']
        assert params['blocks'] == 3 and params['ms'] == 500 and params['min_batches'] == 1000
        assert params['max_ms'] == 60000 and params['seed'] == 158 and params['max_wal_mib'] == 4096
        cases = job['cases']
        rng = random.Random(158)
        mutable = copy.deepcopy(cases)
        order = []
        for block in range(3):
            if job['family'] == 'ordinary':
                rng.shuffle(mutable)
                chosen = mutable
            else:
                chosen = rng.sample(cases, len(cases))
            for case in chosen:
                for role in rng.sample(['p0', 'c0', 'p1'], 3):
                    order.append([block, role, *case] if job['family'] == 'ordinary' else [block, role, case['id']])
        assert order == expected_orders[name]
        assert len(order) == job['expected_cells']
        counts[name] = len(order)
    assert counts == {'lua-memory': 180, 'lua-write': 180, 'lua-sync': 180,
                      'ordinary-memory': 297, 'ordinary-write': 270, 'ordinary-sync': 270}
    pending = read(HERE / 'artifact-pins.pending.json')
    assert set(pending) == {'schema', 'complete', 'source_pins_sha256', 'products'}
    assert pending['schema'] == 'pr158-worker-default-artifact-pins-r1'
    assert pending['complete'] is False and pending['source_pins_sha256'] is None
    assert set(pending['products']) == set(products)
    expected_fields = {'artifact_id', 'archive_sha256', 'archive_bytes', 'manifest_sha256',
                       'ordinary_manifest_sha256', 'zip_sha256', 'zip_bytes'}
    assert all(set(row) == expected_fields and all(value is None for value in row.values()) for row in pending['products'].values())
    workflow = read(HERE / 'pr158-worker-measure-r1.yml')
    old_workflow = read(OLD / 'pr158-completion-measure-r2.yml')
    assert workflow['jobs']['measure']['strategy'] == old_workflow['jobs']['measure']['strategy']
    assert workflow['jobs']['measure']['timeout-minutes'] == 90
    assert workflow['jobs']['measure']['runs-on'] == 'ubuntu-24.04'
    downloads = [row for row in workflow['jobs']['measure']['steps'] if row.get('uses') == 'actions/download-artifact@v4']
    assert len(downloads) == 2
    for row in downloads:
        label = row['with']['path'].removeprefix('artifacts/')
        assert row['with']['run-id'] == products[label]['run_id']
        assert row['with']['name'] == products[label]['artifact']
    measurement = read(HERE / 'measurement-sources.json')
    for family, names in measurement.items():
        for name, digest in names.items():
            assert sha(HERE / family / name) == digest
    result = {'schema': 'pr158-worker-default-source-static-checks-r1', 'complete': True,
        'scope': 'Static JSON/AST/bytes/schedule verification only. No helper imports, isolated parser calls, compiler, product or workload execution.',
        'runtime_helper_imports': 0, 'compilers_executed': 0, 'products_executed': 0,
        'artifact_binding': 'unbound; no actual archive/manifest/ZIP digest or ID invented',
        'exact_executable_replacements_only': executable_deltas,
        'all_python_AST_parsed': ast_files, 'byte_equal_paths': exact_paths,
        'byte_equal_functions': tested_functions,
        'normal_builder_all_14_files_exact': True,
        'normal_builder_11_files_equal_to_Completion': unchanged_builder,
        'jobs_and_case_payloads_equal_to_Completion': True,
        'all_1377_frozen_orders_recomputed': True, 'jobs': counts,
        'total_cells': sum(counts.values()), 'measurement_sources': measurement,
        'same_checked_in_default_CGU1_contract': True,
        'actual_normal_build_or_performance_success_claimed': False}
    (HERE / 'source-static-checks.json').write_text(json.dumps(result, indent=2, sort_keys=True) + '\n')
    delta = []
    for name in ['artifact_import.py', 'ci-measure.py', 'lua/run.py', 'verify_lua.py',
                 'builder/PLAN.md', 'builder/build.py', 'builder/common.py', 'products.json', 'plan.json',
                 'artifact-pins.pending.json', 'builder-sources.json', 'measurement-sources.json']:
        delta += difflib.unified_diff((OLD / name).read_text().splitlines(keepends=True),
                                     (HERE / name).read_text().splitlines(keepends=True),
                                     fromfile='completion-r2/' + name, tofile='worker-r1/' + name)
    delta += difflib.unified_diff((OLD / 'pr158-completion-measure-r2.yml').read_text().splitlines(keepends=True),
                                 (HERE / 'pr158-worker-measure-r1.yml').read_text().splitlines(keepends=True),
                                 fromfile='completion-r2/pr158-completion-measure-r2.yml',
                                 tofile='worker-r1/pr158-worker-measure-r1.yml')
    (HERE / 'from-completion-r2.patch').write_text(''.join(delta))
    print(json.dumps({key: result[key] for key in ['complete', 'artifact_binding', 'jobs', 'total_cells',
                                                  'normal_builder_all_14_files_exact', 'all_1377_frozen_orders_recomputed']}, indent=2))


if __name__ == '__main__':
    main()
