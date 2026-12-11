#!/usr/bin/env python3
"""Read-only failure review; no compiler, database, driver or network is run."""
import argparse
import ast
import hashlib
import json
from pathlib import Path
import subprocess
import zipfile

SHA = '898207002b391e3143d8bc53902c43855f49ad14038a2d6b65da6bc913e63e25'
HARNESS = '35e16d595a797c7f4642e97ff6c3b0a405a4c1f4'
HEALTH = '7411d47f631994b5248470fb3f216ed2519fe898'


def digest(data):
    return hashlib.sha256(data).hexdigest()


def omit_optional_empty(node):
    if isinstance(node, ast.AST):
        fields = []
        for name, value in ast.iter_fields(node):
            if value == [] or (value is None and getattr(type(node), name, ...) is None):
                continue
            fields.append(name + '=' + omit_optional_empty(value))
        return type(node).__name__ + '(' + ', '.join(fields) + ')'
    if isinstance(node, list):
        return '[' + ', '.join(omit_optional_empty(value) for value in node) + ']'
    return repr(node)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--repo', type=Path, required=True)
    parser.add_argument('--health-repo', type=Path, required=True)
    args = parser.parse_args()
    here = Path(__file__).resolve().parent
    data = (here / 'original.zip').read_bytes()
    assert len(data) == 54839 and digest(data) == SHA
    with zipfile.ZipFile(here / 'original.zip') as archive:
        assert archive.testzip() is None
        inputs = json.loads(archive.read('inputs.json'))
        assert len(inputs) == 12
        for name, expected in inputs.items():
            assert digest(archive.read('inputs/' + name)) == expected, name
        original = archive.read('inputs/modularity_perf.py')
        published = subprocess.check_output(['git', '-C', str(args.repo), 'show',
            HARNESS + ':tools/research/pr158_session_f_modularity_perf/modularity_perf.py'])
        assert original == published
        source = original.decode()
        parent = subprocess.check_output(['git', '-C', str(args.health_repo), 'show',
            HEALTH + ':tools/research/pr158_session_f/cluster_perf.py']).decode()
        old = json.loads(archive.read('inputs/protocol-origin.json'))
        new = json.loads((args.repo / 'tools/research/pr158_session_f_modularity_perf/protocol-origin.json').read_text())
        assert new['inherited_function_ast_sha256'] == old['inherited_function_ast_sha256']
        current_nodes = {node.name: node for node in ast.parse(source).body if isinstance(node, ast.FunctionDef)}
        parent_nodes = {node.name: node for node in ast.parse(parent).body if isinstance(node, ast.FunctionDef)}
        assert set(new['inherited_function_source_sha256']) == set(old['inherited_function_ast_sha256'])
        for name, expected in new['inherited_function_source_sha256'].items():
            body = ast.get_source_segment(source, current_nodes[name])
            assert body == ast.get_source_segment(parent, parent_nodes[name]), name
            assert digest(body.encode()) == expected, name
        assert digest(omit_optional_empty(current_nodes['measure']).encode()) == (
            '31bc2c2928e5008609bbd8931feab4f128455282225b9738700022db71dabb13')
        checks = json.loads(archive.read('static-checks.json'))
        assert checks['tests_run'] == 30 and checks['failures'] == 1 and checks['errors'] == 0
        assert 'test_measure_capacity_cleanup_ast_match_measured_health' in checks['failure_details'][0]
        orchestration = json.loads(archive.read('orchestration.json'))
        labels = [step['label'] for step in orchestration['steps']]
        assert labels == ['harness-head', 'measurement-checkout', 'source-head', 'source-status', 'static-harness-checks']
        assert orchestration['complete'] is False
    print(json.dumps({'review_passed': True, 'original_job_passed': False,
                      'retained_inputs_checked': 12, 'original_functions_byte_equal': 6,
                      'optional_empty_ast_rendering_matches_observed_runner_hash': True,
                      'product_builds_in_original_run': 0, 'performance_cells_in_original_run': 0}))


if __name__ == '__main__':
    main()
