#!/usr/bin/env python3
"""Pure framing-plan checks. Never compile a binary, launch a server or measure it."""
import argparse
import ast
import hashlib
import importlib.util
import json
from pathlib import Path
import sys

sys.dont_write_bytecode = True
HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE / 'runtime'))
import run as framing_runtime
import plans


def digest(path):
    return hashlib.sha256(Path(path).read_bytes()).hexdigest()


def load_original_runtime():
    spec = importlib.util.spec_from_file_location('framing_original_runtime', HERE / 'inherited-d87/runtime/run.py')
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def function_text(source, name):
    node = next(node for node in ast.parse(source).body if isinstance(node, (ast.FunctionDef, ast.ClassDef)) and node.name == name)
    return '\n'.join(source.splitlines()[node.lineno - 1:node.end_lineno])


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    output = args.output.resolve()
    output.mkdir(parents=True, exist_ok=False)
    checks = []

    def check(name, passed, detail=None):
        checks.append(dict(name=name, passed=bool(passed), detail=detail))
        if not passed:
            raise AssertionError(name)

    result = dict(schema='session-c-framing-static-plan-v1', scope='source and geometry only; no binary compilation, TCP or performance execution',
                  product_correctness_passed=False, performance_claim=False)
    try:
        inherited = json.loads((HERE / 'inheritance-d87.json').read_text())
        modified = {'README.md', 'plans.py', 'ci_study.py', 'runtime/driver.rs', 'runtime/run.py'}
        archived = {'inheritance.json', 'inheritance-a5.json', 'source-receipt.json'}
        for relative, item in inherited['files'].items():
            path = HERE / ('inherited-d87/' + relative if relative in modified | archived else relative)
            check('inherited bytes ' + relative, path.is_file() and digest(path) == item['sha256'])
        old_driver = (HERE / 'inherited-d87/runtime/driver.rs').read_text()
        new_driver = (HERE / 'runtime/driver.rs').read_text()
        expected_driver = old_driver.replace('width > n', 'width > 512').replace(
            'width <= n, "MGET_KEYS must be in 1..=KEYS"', 'width <= 512, "MGET_KEYS must be in 1..=512"')
        check('driver exact three preparation guards only', new_driver == expected_driver)
        check('existing cyclic key selection retained', '(start + j + offset) % n' in new_driver)
        check('MGET count remains pipeline count', '// Each MGET is one command, regardless of its returned key count.\n        count = q;' in new_driver)
        check('driver checked allocation guard retained', 'memory_add(&[1024 * 1024, memory_mul(4, raw)?])?' in new_driver)
        old_run = (HERE / 'inherited-d87/runtime/run.py').read_text()
        new_run = (HERE / 'runtime/run.py').read_text()
        expected_run = old_run.replace('width > n', 'width > 512').replace(
            "if 'mget' in a.workloads and any(a.mget_keys > (a.tcp4_keys if s == 'tcp4' else a.keys) for s in a.surfaces):\n        p.error('MGET key count must fit the active keys in each selected TCP surface')",
            "if 'mget' in a.workloads and a.mget_keys > 512:\n        p.error('MGET key count must not exceed the declared 512-entry framing panel bound')")
        check('runner exact two preparation guards only', new_run == expected_run)
        for node in ast.parse(old_run).body:
            if isinstance(node, (ast.FunctionDef, ast.ClassDef)) and node.name not in {'main', 'mget_memory_bound'}:
                check('unchanged runner function ' + node.name,
                      function_text(old_run, node.name) == function_text(new_run, node.name))
        old_plans = (HERE / 'inherited-d87/plans.py').read_text()
        new_plans = (HERE / 'plans.py').read_text()
        for name in ('cell', 'array_wire_bytes', 'value_at_wire_boundary', 'UnsupportedTopology',
                     'parse_cpu_list', 'allocate_topology', 'cpu_allocation', 'schedule'):
            check('unchanged plan helper ' + name, function_text(old_plans, name) == function_text(new_plans, name))
        old_study = (HERE / 'inherited-d87/ci_study.py').read_text()
        new_study = (HERE / 'ci_study.py').read_text()
        def method(source, name):
            node = next(n for n in ast.walk(ast.parse(source)) if isinstance(n, ast.FunctionDef) and n.name == name)
            return '\n'.join(source.splitlines()[node.lineno - 1:node.end_lineno])
        for name in ('fixture_prerequisite', 'worktree', 'build', 'wire', 'execute'):
            check('unchanged study method ' + name, method(old_study, name) == method(new_study, name))
        check('original correctness gates retained verbatim',
              method(new_study, 'correctness').startswith(method(old_study, 'correctness')))
        oracle_spec = importlib.util.spec_from_file_location('framing_normal_wire', HERE / 'correctness/framing_wire_cases.py')
        oracle = importlib.util.module_from_spec(oracle_spec)
        oracle_spec.loader.exec_module(oracle)
        oracle_plan = oracle.plan()
        check('normal wide wire source identity', digest(HERE / 'correctness/framing_wire_cases.py') ==
              'dfecc1e1a7c809a5460c1b5a6a2e47d99508e38cd1d263759624920fe337d9f0')
        check('normal wide wire complete declared plan', oracle_plan['expected_cases'] == 36 and
              len(set(oracle_plan['cases'])) == 36 and oracle_plan['expected_commands'] == 786 and
              oracle_plan['expected_exchanges'] == 276 and oracle_plan['distinct_keys'] == 64)
        original = load_original_runtime()
        equal_cases = 0
        for n in range(1, 65):
            for width in range(1, n + 1):
                for value in (128, 4096):
                    for owner in (0, 3):
                        arguments = (n, 1, width, value, n, 8, owner)
                        check('original geometry estimate ' + str(arguments),
                              original.mget_memory_bound(*arguments) == framing_runtime.mget_memory_bound(*arguments))
                        equal_cases += 1
        for q in (4, 16):
            for width in range(1, 65):
                arguments = (64, q, width, 128, 64, 8, 3)
                check('original pipeline estimate ' + str(arguments),
                      original.mget_memory_bound(*arguments) == framing_runtime.mget_memory_bound(*arguments))
                equal_cases += 1
        for arguments in ((0, 1, 1, 128, 64, 8, 0), (64, 0, 1, 128, 64, 8, 0),
                          (64, 1, 0, 128, 64, 8, 0), (64, 1, 1, 0, 64, 8, 0),
                          (64, 3, 1, 128, 64, 8, 0), (64, 1, 1, 128, 63, 8, 0),
                          (64, 1, 513, 128, 64, 8, 0)):
            try:
                framing_runtime.mget_memory_bound(*arguments)
            except ValueError:
                rejected = True
            else:
                rejected = False
            check('invalid geometry rejected ' + str(arguments), rejected)
        cases, smokes = plans.blueprint('framing')
        check('exactly 21 unique cases', len(cases) == len({c['label'] for c in cases}) == 21)
        check('exactly three functional smokes', len(smokes) == 3 and all(c in cases for c in smokes))
        check('AA six and AB six unchanged', plans.AA_FIRST == plans.AB_FIRST == ['A', 'B', 'B', 'A', 'A', 'B'])
        check('predeclared duration and bounded widths', plans.TIMED_MS == 3000 and plans.MAX_MGET_WIDTH == 512)
        check('AA bounds unchanged', plans.AA_BOUNDS == {
            'commands_per_second': [0.95, 1.05], 'cpu_ns': [0.95, 1.05], 'p99_us': [0.85, 1.15],
            'client_cpu_ns_per_command': [0.95, 1.05], 'total_cpu_ns_per_command': [0.95, 1.05]})
        for roles, first in ((['baseline_a', 'baseline_b'], plans.AA_FIRST), (['baseline', 'candidate'], plans.AB_FIRST)):
            schedule = plans.schedule(cases, roles, first)
            check('complete schedule ' + roles[1], len(schedule) == 252)
            for case in cases:
                selected = [row for row in schedule if row['case']['label'] == case['label']]
                check('balanced case schedule ' + case['label'] + roles[1],
                      len(selected) == 12 and [row['role'] for row in selected[::2]].count(roles[0]) == 3)
        memory = []
        for case in cases:
            check('keys and pipeline ' + case['label'], case['keys'] == 64 and case['keys'] % case['pipeline'] == 0)
            if case['workload'] != 'mget':
                continue
            clients = 4 if case['surface'] == 'tcp4' else 1
            bound = framing_runtime.mget_memory_bound(64, case['pipeline'], case['mget_keys'],
                                                      case['value_bytes'], 64, 8, 3 if clients == 4 else 0)
            total = bound['bytes_per_client'] * clients
            check('256MiB aggregate client estimate ' + case['label'], total <= 256 * 1024 * 1024)
            check('at most 64 physical distinct keys ' + case['label'],
                  len({offset % 64 for offset in range(case['mget_keys'])}) == case['distinct_keys_per_command'] <= 64)
            if case['mget_keys'] > 64:
                try:
                    original.mget_memory_bound(64, 1, case['mget_keys'], 128, 64, 8, 0)
                except ValueError:
                    originally_rejected = True
                else:
                    originally_rejected = False
                check('explicit new geometry only ' + case['label'], originally_rejected)
                check('final-check header bound conservative ' + case['label'],
                      len(str(case['mget_keys'])) >= len(str(64)))
            memory.append(dict(label=case['label'], clients=clients, bytes_per_client=bound['bytes_per_client'],
                               total_bytes=total, budget_bytes=256 * 1024 * 1024, distinct_keys=case['distinct_keys_per_command'],
                               reply_positions=case['mget_keys'], estimate=bound))
        pure_topology = plans.allocate_topology('isolated', [0, 1, 2, 3],
                                               {0: '0-1', 1: '0-1', 2: '2-3', 3: '2-3'}, None)
        check('schema fixture isolated masks', pure_topology['server_cpus'] == [0] and pure_topology['client_cpus'] == [2])
        (output / 'schema-fixture-plan.json').write_text(json.dumps(dict(
            scope='pure schema fixture; not a host observation or executed service', resources=pure_topology,
            refs=plans.REFS, cases=cases, smokes=smokes, minimum_timed_seconds=21 * 24 * 3,
            aa_rows=252, ab_rows=252, smoke_rows=12), indent=2) + '\n')
        result.update(status='passed_static_only', checks=len(checks), original_geometry_equalities=equal_cases,
                      performance_cases=len(cases), minimum_timed_seconds=1512, memory_plans=memory,
                      maximum_aggregate_estimate_bytes=max(row['total_bytes'] for row in memory),
                      driver_sha256=digest(HERE / 'runtime/driver.rs'), run_sha256=digest(HERE / 'runtime/run.py'))
    except BaseException as error:
        result.update(status='failed', failure=dict(type=type(error).__name__, message=str(error)), checks=len(checks))
        raise
    finally:
        (output / 'checks.json').write_text(json.dumps(checks, indent=2) + '\n')
        (output / 'result.json').write_text(json.dumps(result, indent=2) + '\n')
    print(json.dumps({key: value for key, value in result.items() if key != 'memory_plans'}))


if __name__ == '__main__':
    main()
