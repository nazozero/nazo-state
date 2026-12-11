#!/usr/bin/env python3
"""Read source/AST/Git objects only. Never import or execute the CI/product helpers."""
import ast
import hashlib
import json
from pathlib import Path
import random
import re
import subprocess
import tomllib

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent.parent
BASE_KIT = HERE.parent / 'current-zero-native-ci-r1'
REPO = ROOT / 'repo'


def sha(data):
    return hashlib.sha256(data).hexdigest()


def read(path):
    return json.loads(path.read_text())


def git(*args):
    return subprocess.check_output(['git', *args], cwd=REPO)


def named_constants(tree):
    return {node.targets[0].id: ast.literal_eval(node.value) for node in tree.body
            if isinstance(node, ast.Assign) and len(node.targets) == 1
            and isinstance(node.targets[0], ast.Name)
            and isinstance(node.value, (ast.List, ast.Set, ast.Dict, ast.Constant))}


def main():
    base_receipt = BASE_KIT / 'source-receipt.json'
    assert sha(base_receipt.read_bytes()) == '29087071c414078989cef1cb9b0cd61a9b686e0a314cbe690fdd79cdd2e5f8e6'
    base_pins = read(BASE_KIT / 'source-pins.json')
    assert all(sha((BASE_KIT / name).read_bytes()) == value for name, value in base_pins.items())
    unchanged_names = ['analyze.py', 'owned.py', 'ordinary/driver.rs', 'ordinary/run.py',
                       'ordinary/summary.py', 'controls/driver.rs', 'controls/run.py',
                       'controls/summary.py', 'restored-inputs.json']
    unchanged = {}
    for name in unchanged_names:
        before, after = (BASE_KIT / name).read_bytes(), (HERE / name).read_bytes()
        assert before == after, name
        unchanged[name] = {'bytes': len(after), 'sha256': sha(after)}

    old_build = (BASE_KIT / 'build.py').read_text()
    new_build = (HERE / 'build.py').read_text()
    assert new_build.replace('pr158-current-accounting-native-normal-ci-r1',
                             'pr158-current-zero-native-normal-ci-r1') == old_build
    old_gate = (BASE_KIT / 'native-pair-gates.py').read_text()
    new_gate = (HERE / 'native-pair-gates.py').read_text()
    addition = "   test_command=[str(binary.resolve()),'--test-threads=1','--show-output']\n   stage['test_command']=test_command;save()\n"
    assert new_gate.count(addition) == 1
    restored_gate = new_gate.replace(addition, '').replace(
        'subprocess.run(test_command,cwd=repo,env=env,stdout=log,stderr=subprocess.STDOUT)',
        "subprocess.run([str(binary.resolve()),'--test-threads=1'],cwd=repo,env=env,stdout=log,stderr=subprocess.STDOUT)")
    assert restored_gate == old_gate

    old_ci, new_ci = [(path / 'ci.py').read_text() for path in (BASE_KIT, HERE)]
    old_tree, new_tree = [ast.parse(text) for text in (old_ci, new_ci)]
    before_functions = {node.name: node for node in old_tree.body if isinstance(node, ast.FunctionDef)}
    after_functions = {node.name: node for node in new_tree.body if isinstance(node, ast.FunctionDef)}
    assert set(after_functions) == set(before_functions) | {'read_layout'}
    unchanged_functions = []
    for name, node in before_functions.items():
        if name in ('verify_gates', 'main'):
            continue
        assert ast.dump(node, include_attributes=False) == ast.dump(after_functions[name], include_attributes=False), name
        unchanged_functions.append(name)

    class NormalizeLabel(ast.NodeTransformer):
        def visit_Constant(self, node):
            if node.value == 'pr158-current-accounting-native-ci-research-r1':
                return ast.Constant(value='pr158-current-zero-native-ci-research-r1')
            return node

    assert ast.dump(before_functions['main'], include_attributes=False) == ast.dump(
        NormalizeLabel().visit(after_functions['main']), include_attributes=False)
    old_constants, new_constants = [named_constants(tree) for tree in (old_tree, new_tree)]
    for name in ('EXPECTED_ALL', 'ACK', 'IGNORED'):
        assert old_constants[name] == new_constants[name], name

    source_contract = read(HERE / 'source-contract.json')
    source_proof = {}
    for role, contract in source_contract['roles'].items():
        revision = contract['local_content_revision']
        assert git('rev-parse', revision + '^{tree}').decode().strip() == contract['tree']
        for name, expected in contract['files'].items():
            data = git('show', revision + ':' + name)
            assert {'bytes': len(data), 'sha256': sha(data)} == expected, (role, name)
        source_proof[role] = {'local_content_revision': revision, 'expected_remote_head': contract['head'],
                              'tree': contract['tree'], 'critical_files_verified': len(contract['files'])}
    parent = source_contract['roles']['parent']['local_content_revision']
    candidate = source_contract['roles']['candidate']['local_content_revision']
    assert git('rev-parse', candidate + '^').decode().strip() == parent
    common_path = 'src/byte_memory/table/memory_tests.rs'
    common = git('show', parent + ':' + common_path)
    assert common == git('show', candidate + ':' + common_path)
    declarations = re.findall(r'#\[test\]\nfn (\w+)\(', common.decode())
    common_names = ['byte_memory::table::memory_tests::' + name for name in declarations]
    assert common_names == new_constants['COMMON'] and len(common_names) == 6
    assert '#[cfg(test)]\nmod memory_tests;' in git('show', parent + ':src/byte_memory/table.rs').decode()
    assert '#[cfg(feature = "persistence")]\n#[test]\nfn publication_accounting_covers_exclusive_restore_and_rejection' in common.decode()
    assert new_constants['LAYOUT'] == common_names[2]

    cargo = tomllib.loads(git('show', parent + ':Cargo.toml').decode())
    features = cargo['features']

    def expand(initial):
        found = set()
        def visit(name):
            if name not in features or name in found:
                return
            found.add(name)
            for dependency in features[name]:
                visit(dependency)
        for name in initial:
            visit(name)
        return sorted(found)

    build_constants = named_constants(ast.parse(new_build))
    expected_features = build_constants['FEATURES']
    assert expand(['default', 'fixed-clock']) == expected_features['default']
    assert expand(['fixed-clock','json','key-watch','persistence','probabilistic','replication','search','timeseries','vector']) == expected_features['full']
    assert sorted(features) == new_constants['EXPECTED_ALL']
    assert all('persistence' in closure for closure in (expected_features['default'], new_constants['EXPECTED_ALL']))

    old_plan, new_plan = [read(path / 'plan.json') for path in (BASE_KIT, HERE)]
    allowed_plan_changes = {'schema', 'source_base', 'common_oracle_configuration', 'later_head_notice',
                            'source_boundary_notice', 'accounting_layout_evidence'}
    assert {k:v for k,v in old_plan.items() if k not in allowed_plan_changes} == {
        k:v for k,v in new_plan.items() if k not in allowed_plan_changes}
    for label in ('default-fixed', 'all'):
        item = new_plan['common_oracle_configuration'][label]
        assert item['expected_compiled'] == 6 and item['required_ok'] == common_names and item['explicitly_absent'] == []
    assert new_plan['accounting_layout_evidence']['test'] == new_constants['LAYOUT']
    order_proof = []
    for spec in new_plan['ordinary'] + new_plan['controls']:
        cases = [('native',spec['mode'],work) for work in spec['workloads']]
        rng = random.Random(new_plan['timing']['seed'])
        order = []
        for block in range(new_plan['timing']['blocks']):
            rng.shuffle(cases)
            for case in cases:
                order.extend([block,role,*case] for role in rng.sample(['p0','c0','p1'],3))
        order_proof.append({'id':spec['id'], 'cells':len(order),
                            'order_sha256':sha(json.dumps(order,separators=(',',':')).encode())})
    assert sum(item['cells'] for item in order_proof) == 324

    old_workflow = read(BASE_KIT / 'pr158-current-zero-native-ci-r1.yml')
    new_workflow = read(HERE / 'pr158-current-accounting-native-ci-r1.yml')
    assert new_workflow['jobs']['native']['steps'][1]['with']['ref'] == source_contract['roles']['candidate']['head']
    normalized = json.loads(json.dumps(new_workflow))
    normalized['name'] = old_workflow['name']
    normalized['on']['push']['branches'] = old_workflow['on']['push']['branches']
    normalized['concurrency']['group'] = old_workflow['concurrency']['group']
    for index, key in [(1, 'with'), (3, 'run'), (4, 'with')]:
        if key == 'with':
            field = 'ref' if index == 1 else 'name'
            normalized['jobs']['native']['steps'][index][key][field] = old_workflow['jobs']['native']['steps'][index][key][field]
        else:
            normalized['jobs']['native']['steps'][index][key] = old_workflow['jobs']['native']['steps'][index][key]
    assert normalized == old_workflow
    assert '\n' in new_workflow['jobs']['native']['steps'][1]['with']['sparse-checkout']

    pins = read(HERE / 'source-pins.json')
    assert len(pins) == 14
    assert all(sha((HERE / name).read_bytes()) == value for name,value in pins.items())
    for path in HERE.rglob('*.py'):
        ast.parse(path.read_text(), filename=str(path))
    print(json.dumps({
        'schema':'current-accounting-native-ci-author-static-proof-v1',
        'scope':'source/AST/Git identity only; no runtime helper import or execution, compiler, product, test suite, or workload',
        'base_receipt_sha256':sha(base_receipt.read_bytes()),
        'unchanged_members':unchanged,
        'normal_builder_only_label_changed':True,
        'gate_helper_only_added_show_output_and_exact_argv_receipt':True,
        'ci_unchanged_functions':unchanged_functions,
        'ci_main_only_schema_label_changed':True,
        'ci_new_function':'read_layout',
        'ci_other_changed_function':'verify_gates',
        'unchanged_actual_feature_arrays':expected_features,
        'common_actual_required_each_gate':common_names,
        'common_source_sha256':sha(common),
        'ack_required_each_gate':new_constants['ACK'],
        'source_roles':source_proof,
        'remote_identity_limit':'Public candidate commit identity is supplied by root publication receipt; only local content trees are verified here. Actual CI enforces public HEAD/tree/direct ancestry.',
        'allowed_plan_metadata_delta':sorted(allowed_plan_changes),
        'unchanged_order_proof':order_proof,
        'total_cells':324,
        'workflow_only_identity_and_paths_changed':True,
        'helper_relative_workflow_in_runtime_pins':True,
        'runtime_pin_count':len(pins),
        'syntax':'all Python sources parsed without import/execution',
        'actual_compiles':0,'actual_tests':0,'actual_workloads':0,
    },indent=2,sort_keys=True))


if __name__ == '__main__':
    main()
