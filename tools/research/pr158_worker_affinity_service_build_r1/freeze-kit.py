"""Freeze the prepared source kit using source/text checks only; no helper imports."""
import ast
import difflib
import hashlib
import json
from pathlib import Path
import subprocess

ROOT = Path('/workspace/scratch/pr158-recovery-20261211-9b')
OUT = Path(__file__).resolve().parent
OLD = ROOT / 'recovery/completion-service-build-r1'
SOURCE = ROOT / 'recovery/lua-worker-affinity-current-d349-source-r3'
REPO = ROOT / 'repo'
WORKFLOW = 'pr158-worker-affinity-service-artifacts-r1.yml'
PREFIX = 'tools/research/pr158_worker_affinity_service_build_r1/'


def item(path):
    data = Path(path).read_bytes()
    return dict(bytes=len(data), sha256=hashlib.sha256(data).hexdigest())


def save(path, value):
    Path(path).write_text(json.dumps(value, indent=2, sort_keys=True) + '\n')


def constant(path, name):
    tree = ast.parse(Path(path).read_text())
    found = [node.value for node in tree.body if isinstance(node, ast.Assign)
             and any(isinstance(target, ast.Name) and target.id == name for target in node.targets)]
    assert len(found) == 1
    return ast.literal_eval(found[0])


def git(*args):
    return subprocess.check_output(['git', '-C', str(REPO), *args])


def main():
    assert not (OUT / 'source-receipt.json').exists(), 'do not overwrite a frozen source revision'
    original = json.loads((OLD / 'source-receipt.json').read_text())
    for name, value in original['source_files'].items():
        assert item(OLD / name) == value
    derivation = json.loads((OUT / 'derivation.json').read_text())
    replacements = derivation['exact_replacements']
    proof = {'schema': 'pr158-worker-affinity-default-service-author-static-proof-r1',
             'helper_imports_or_runs': 0, 'compiler_executions': 0, 'product_executions': 0,
             'normal_builder_inverse_text_equality': {}, 'source_inputs': {},
             'known_preparation_corrections': [
                 'Before freezing, the drafted two lifecycle oracle names were corrected from a guessed module name to the actual work::tests::lifecycle path, checked against the preserved R2 execution log and immutable source. No gate was run with the draft names.',
                 'The new oracle-only supervisor suppresses repeat asynchronous signal exceptions during child cleanup; only the live unreaped owned group is signalled, and unproven ownership permits receipt-only archival.'
             ],
             'not_a_product_validation': True}
    for name in ['build.py', 'common.py', 'ci-build.py']:
        current = (OUT / name).read_text()
        restored = current
        for before, after in reversed(replacements):
            restored = restored.replace(after, before)
        assert restored == (OLD / name).read_text(), name
        proof['normal_builder_inverse_text_equality'][name] = True
    unchanged = derivation['eleven_unchanged']
    assert len(unchanged) == 11
    for name in unchanged:
        assert (OUT / name).read_bytes() == (OLD / name).read_bytes()
    proof['eleven_unchanged_driver_workload_files'] = {name: item(OUT / name) for name in unchanged}
    assert constant(OUT / 'common.py', 'SOURCES') == constant(OLD / 'common.py', 'SOURCES')
    assert constant(OUT / 'build.py', 'DRIVER_FLAGS') == constant(OLD / 'build.py', 'DRIVER_FLAGS')
    assert constant(OUT / 'build.py', 'EXPECTED_FEATURES') == constant(OLD / 'build.py', 'EXPECTED_FEATURES')
    proof['normal_Cargo_all_flags_five_links_owned_cleanup_and_exact_feature_rosters_unchanged'] = True
    products = json.loads((OUT / 'products.json').read_text())
    public = json.loads((SOURCE / 'remote-publication.json').read_text())
    expected = {}
    for role, source_role in [('parent', 'common'), ('worker', 'candidate')]:
        source = products['roles'][role]
        assert source['head'] == public[source_role]['head']
        assert source['tree'] == public[source_role]['tree']
        assert source['local_equivalent'] == public[source_role]['local']
        actual_tree = git('rev-parse', source['local_equivalent'] + '^{tree}').decode().strip()
        assert actual_tree == source['tree']
        expected[source['head']] = source['tree']
        inputs = {}
        for path in ['Cargo.toml', 'Cargo.lock', 'crates/nazo-state-server/Cargo.toml']:
            data = git('show', source['local_equivalent'] + ':' + path)
            baseline = git('show', products['base'] + ':' + path)
            assert data == baseline
            inputs[path] = dict(bytes=len(data), sha256=hashlib.sha256(data).hexdigest())
        proof['source_inputs'][role] = inputs
    assert constant(OUT / 'build.py', 'EXPECTED_SOURCES') == expected
    assert constant(OUT / 'common.py', 'CURRENT_SOURCES') == expected
    proof['public_source_receipt'] = item(SOURCE / 'remote-publication.json')
    proof['worker_r3_source_receipt'] = item(SOURCE / 'source-receipt.json')
    proof['same_public_trees_as_checked_local_source'] = True
    assert products['full_profile'] == json.loads((OLD / 'products.json').read_text())['full_profile']
    proof['profile'] = products['full_profile']

    observed = json.loads((SOURCE / 'failure-analysis.json').read_text())['actual_worker_roster']
    common = constant(OUT / 'oracle-gate.py', 'COMMON')
    private = constant(OUT / 'oracle-gate.py', 'PRIVATE')
    assert len(common) == len(set(common)) == 5
    assert len(private) == len(set(private)) == 5
    assert set(common).isdisjoint(private)
    assert set(common + private) == {row['name'] for row in observed}
    assert all('::tests::' in name for name in common)
    assert all('::start_tests::' in name for name in private)
    proof['oracle_roster_matches_actual_R2_names_and_unchanged_R3_source_roster'] = True
    proof['oracle_contract'] = {'parent': common, 'worker': common + private,
        'test_profile': {'opt_level': '0', 'debuginfo': 1, 'debug_assertions': True, 'overflow_checks': True},
        'same_ELF_list_and_selected_run': True, 'selected_arguments': ['script::work::', '--show-output', '--test-threads=1'],
        'minimum_actual_logical_CPUs': 2, 'actual_mask_report_required': True,
        'source_deadlines_changed': False, 'fallback_eager_exception_explicit': True,
        'not_a_normal_release_or_performance_gate': True}
    workflow = json.loads((OUT / WORKFLOW).read_text())
    old_workflow = json.loads((OLD / 'pr158-completion-service-artifacts-r1.yml').read_text())
    assert set(workflow['jobs']) == {'build', 'oracles'}
    assert workflow['jobs']['build']['strategy']['matrix']['include'] == [
        {'role': 'parent', 'sha': products['roles']['parent']['head']},
        {'role': 'worker', 'sha': products['roles']['worker']['head']}]
    assert workflow['jobs']['oracles']['strategy'] == workflow['jobs']['build']['strategy']
    normalized_build = json.loads(json.dumps(workflow['jobs']['build']))
    normalized_build['strategy'] = old_workflow['jobs']['build']['strategy']
    for step in normalized_build['steps']:
        if step.get('uses') == 'Swatinem/rust-cache@v2':
            step['with']['key'] = 'pr158-service-ubuntu2404-completion-d349-default-cgu1-r1'
        if 'run' in step:
            step['run'] = step['run'].replace('pr158_worker_affinity_service_build_r1', 'pr158_completion_service_build_r1')
        if step.get('uses') == 'actions/upload-artifact@v4':
            step['with']['name'] = 'pr158-o3-completion-d349-default-${{ matrix.role }}-${{ github.run_id }}'
    assert normalized_build == old_workflow['jobs']['build']
    proof['normal_build_job_identical_after_only_roles_refs_paths_cache_and_artifact_labels'] = True
    proof['workflow_jobs'] = {'normal_build_matrix_arms': 2, 'separate_actual_oracle_matrix_arms': 2,
                              'host': 'ubuntu-24.04', 'fail_fast': False}
    for name in ['build.py', 'common.py', 'ci-build.py', 'oracle-gate.py', 'run.py', 'summary.py', 'freeze-kit.py']:
        ast.parse((OUT / name).read_text())
    proof['Python_AST_parsed_without_import_or_execution'] = True
    save(OUT / 'author-static-proof.json', proof)
    diffs = []
    for name in ['PLAN.md', 'build.py', 'common.py', 'ci-build.py']:
        diffs += difflib.unified_diff((OLD / name).read_text().splitlines(True),
                                     (OUT / name).read_text().splitlines(True),
                                     fromfile='completion-service-build-r1/' + name,
                                     tofile='worker-affinity-service-build-r1/' + name)
    (OUT / 'from-completion-service-build-r1.patch').write_text(''.join(diffs))
    deployment_names = sorted(path.name for path in OUT.iterdir() if path.is_file())
    deployment_names += ['deployment.json', 'source-pins.json', 'source-receipt.json']
    rows = [dict(source=name, destination=PREFIX + name) for name in sorted(set(deployment_names))]
    rows.append(dict(source=WORKFLOW, destination='.github/workflows/' + WORKFLOW))
    deployment = dict(schema='pr158-worker-affinity-default-service-deployment-r1',
                      branch='research/pr158-worker-affinity-service-artifacts-r1', workflow_copies=2,
                      note='Root publishes. Keep both workflow copies identical. No author build, product execution or push.', rows=rows)
    save(OUT / 'deployment.json', deployment)
    pins = {path.name: item(path) for path in sorted(OUT.iterdir()) if path.is_file()
            and path.name not in ['source-pins.json', 'source-receipt.json']}
    save(OUT / 'source-pins.json', pins)
    all_files = {path.name: item(path) for path in sorted(OUT.iterdir()) if path.is_file()
                 and path.name != 'source-receipt.json'}
    receipt = dict(schema='pr158-worker-affinity-default-service-source-r1', state='source-only-frozen',
                   root_only_execution=True, base=products['base'], roles=products['roles'],
                   builder_kind='single-normal-cargo-worker-affinity-d349-default-r1',
                   profile=products['full_profile'], original_fourteen_files_changed=['PLAN.md', 'build.py', 'common.py'],
                   eleven_driver_workload_files_byte_identical=True,
                   full_builds_planned=2, focused_oracle_builds_planned=2,
                   actual_builds=0, actual_products_or_measurements=0,
                   paired_oracle_contract=proof['oracle_contract'],
                   source_pin_sha256=item(OUT / 'source-pins.json')['sha256'],
                   deployment_sha256=item(OUT / 'deployment.json')['sha256'],
                   source_files=all_files, peer_status='Independent narrow new oracle/manifest source review pending; root owns execution.',
                   limitations=[
                       'No actual normal full-service build or focused oracle gate has run for this kit.',
                       'R2 actual lifecycle failure remains preserved; R3 production is unchanged and its bounded test correction still requires real execution.',
                       'Capture observation failure uses the explicit compatibility eager fallback; unused zero-thread claims exclude that case.',
                       'O0 focused oracle output is not an O3 timing, RSS, allocation or performance comparison.',
                       'Exact O3 paired artifacts are to be measured with the existing reviewed workloads, retaining all first-use, warm, AA, control and teardown costs.'
                   ])
    save(OUT / 'source-receipt.json', receipt)
    print(json.dumps(dict(receipt=item(OUT / 'source-receipt.json'), build=item(OUT / 'build.py'),
                         oracle=item(OUT / 'oracle-gate.py'), workflow=item(OUT / WORKFLOW),
                         roles=products['roles']), sort_keys=True))


if __name__ == '__main__':
    main()
