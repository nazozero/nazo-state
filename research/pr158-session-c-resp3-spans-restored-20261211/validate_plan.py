#!/usr/bin/env python3
"""Pure source, plan and labelled schema checks; never launch Rust or TCP."""
import argparse
import ast
import hashlib
import json
from pathlib import Path
import re
import sys
from types import SimpleNamespace

sys.dont_write_bytecode = True
HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE/'runtime'))
import plans
import request_shapes
import run as runtime
import validate_actual_compile
import validate_fixture_schema
import validate_elf_schema


def digest(path):
    return hashlib.sha256(Path(path).read_bytes()).hexdigest()


def python_function(source, name):
    node = next(node for node in ast.walk(ast.parse(source))
                if isinstance(node, (ast.FunctionDef, ast.ClassDef)) and node.name == name)
    return '\n'.join(source.splitlines()[node.lineno-1:node.end_lineno])


def rust_function(source, name):
    found = re.search(r'^fn '+re.escape(name)+r'\b[\s\S]*?^}\n?', source, re.MULTILINE)
    if not found:
        raise AssertionError('missing complete top-level Rust function '+name)
    return found.group()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--output', type=Path, required=True)
    parser.add_argument('--require-execution-ready', action='store_true')
    args = parser.parse_args()
    output = args.output.resolve()
    output.mkdir(parents=True, exist_ok=False)
    checks = []
    result = dict(schema='session-c-resp3-restored-static-v1', compiler_executed=False,
                  product_executed=False, sockets_executed=False, performance_claim=False,
                  correctness_scope='fake transport is a labelled branch/schema counter only; synthetic rustc strings are not builds')

    def check(name, passed, detail=None):
        checks.append(dict(name=name, passed=bool(passed), detail=detail))
        if not passed:
            raise AssertionError(name)

    try:
        original = HERE/'inherited-a8e'
        inheritance = json.loads((HERE/'inheritance-a8e.json').read_text())
        check('exact 28 historical originals', len(inheritance['original_files']) == 28)
        for relative, entry in inheritance['original_files'].items():
            check('archive '+relative, digest(original/relative) == entry['sha256'] and
                  (original/relative).stat().st_size == entry['bytes'])
        for path in HERE.rglob('*.py'):
            ast.parse(path.read_bytes())
        check('all Python files parse without executing archived runners', True)
        for relative in ('correctness/network_semantics.py', 'correctness/tracking_tcp.py',
                         'correctness/framing_wire_cases.py', 'runtime/build_wire.py', 'vendor/e_ci_study.py'):
            check('unchanged inherited helper '+relative, (HERE/relative).read_bytes() == (original/relative).read_bytes())
        before, after = (original/'runtime/driver.rs').read_text(), (HERE/'runtime/driver.rs').read_text()
        for name in ('measure', 'tcp', 'batches', 'check', 'resident', 'tracking_control', 'hello3_response'):
            check('entire Rust function unchanged '+name, rust_function(before, name) == rust_function(after, name),
                  hashlib.sha256(rust_function(after, name).encode()).hexdigest())
        check('frozen request-preparation driver', digest(HERE/'runtime/driver.rs') ==
              'ff84b051efb0b27bddedd60d92c0915211737beac84b61bb4f2b03c332efff0f')
        check('unchanged cyclic mapping', '(start + j + offset) % n' in after)
        old_run, new_run = (original/'runtime/run.py').read_text(), (HERE/'runtime/run.py').read_text()
        launch_delta = (HERE/'preparation-revisions/launch-receipt-delta.txt').read_text()
        check('startup receipt exact isolated added block', new_run.count(launch_delta) == 1)
        without_launch = new_run.replace(launch_delta, '')
        check('startup telemetry leaves prior runner byte-identical', without_launch == (HERE/'preparation-revisions/run-before-launch-receipt.py').read_text())
        reversed_run = without_launch.replace("                             REQUEST_SHAPE=getattr(a, 'request_shape', 'ordinary'),\n", '')
        reversed_run = reversed_run.replace("samples=rows, request_shape=getattr(a, 'request_shape', 'ordinary'),\n                      request_memory_plan=getattr(a, 'request_memory_plans', {}).get(surface))", 'samples=rows)')
        check('runner exactly two preparation deltas plus isolated startup receipt', reversed_run == old_run)
        check('paired estimator whole function unchanged', python_function((HERE/'ci_panel.py').read_text(), 'summarize') ==
              python_function((original/'ci_panel.py').read_text(), 'summarize'))
        for name in ('panel', 'worktree', 'fixture_prerequisite'):
            check('study scheduling/source/fixture method unchanged '+name,
                  python_function((HERE/'ci_study.py').read_text(), name) == python_function((original/'ci_study.py').read_text(), name))
        old_builder = (original/'runtime/session-b-build-reviewed-v1.py').read_text()
        expected_builder = old_builder.replace("'--message-format=json-render-diagnostics']\n        command +=",
                                               "'--message-format=json-render-diagnostics', '-vv']\n        command +=")
        check('builder only verbose argv delta', (HERE/'runtime/session-b-build-reviewed-v1.py').read_text() == expected_builder)
        check('builder fixed verbose hash', digest(HERE/'runtime/session-b-build-reviewed-v1.py') ==
              '96e160b744f50b5faf995cae34afe75e3268f50ae1be140323b8389b8670301c')
        cases, smokes = plans.blueprint('spans')
        old24_path = HERE/'preparation-revisions/plans-24-before-capacity-controls.py'
        check('pre-append 24-cell source retained', digest(old24_path) ==
              '44b5ff2e65db555e2545ea4b03c7821fa27b08aab1532617eb1ef51e18baef14')
        old_blueprint = next(node for node in ast.parse(old24_path.read_text()).body
                             if isinstance(node, ast.FunctionDef) and node.name == 'blueprint')
        namespace = dict(vars(plans))
        exec(compile(ast.Module(body=[old_blueprint], type_ignores=[]), '<pure-old-24-blueprint>', 'exec'), namespace)
        old_cases, old_smokes = namespace['blueprint']('spans')
        check('all original 24 cells retained at same indices', cases[:24] == old_cases)
        check('smoke identities unchanged after append', smokes == old_smokes)
        check('two exact capacity controls appended', [(c['label'], c['mget_keys']+1) for c in cases[24:]] ==
              [('attribute-mget-n63-p1',64),('combo-mget-n511-p1',512)])
        check('exact 26 unique cells', len(cases) == len({c['label'] for c in cases}) == 26)
        check('timed and loop budgets unchanged', (plans.TIMED_MS,plans.LOOP_BUDGET_MS) == (3000,12000))
        check('AA and AB six balanced pairs unchanged', plans.AA_FIRST == plans.AB_FIRST == ['A','B','B','A','A','B'])
        check('AA bounds exact inherited object', plans.AA_BOUNDS == plans.original.AA_BOUNDS)
        for roles, first in ((['baseline_a','baseline_b'],plans.AA_FIRST),(['baseline','candidate'],plans.AB_FIRST)):
            sequence = plans.schedule(cases, roles, first)
            check('312-row complete schedule '+roles[1], len(sequence) == 312)
            for case in cases:
                rows = [row for row in sequence if row['case']['label'] == case['label']]
                check('six balanced pairs '+roles[1]+' '+case['label'], len(rows) == 12 and
                      [row['role'] for row in rows[::2]].count(roles[0]) == 3)
        memory = []
        for case in cases:
            a = SimpleNamespace(request_shape=case['request_shape'],resp_version=case['resp_version'],
                max_driver_mib=256,workloads=[case['workload']],surfaces=[case['surface']],
                keys=64,tcp4_keys=64,value_bytes=32,tcp4_value_bytes=32,resident_keys=None,
                key_bytes=8,pipeline=case['pipeline'],mget_keys=case['mget_keys'])
            bound = request_shapes.plans(a,runtime.mget_memory_bound)[case['surface']]
            memory.append(dict(label=case['label'],**bound))
            check('request budget '+case['label'], bound['total_bytes'] <= 256*1024*1024)
            check('extended requires RESP3 '+case['label'], case['request_shape'] == 'ordinary' or case['resp_version'] == 3)
            check('mode WAL and Sync pipeline '+case['label'], case['wal_mib'] == (4096 if case['mode'] == 'write' else 512)
                  and (case['mode'] != 'sync' or case['pipeline'] == 1))
        for count in (1,2,3,64,65,512,513):
            for size in (0,1,2,9,32,256):
                arguments = tuple(bytes((i%256 for i in range(size))) for _ in range(count))
                base = request_shapes.encode(arguments,'ordinary')
                for shape in request_shapes.SHAPES:
                    wire = request_shapes.encode(arguments,shape)
                    check(f'encoding overhead {count}/{size}/{shape}', len(wire)-len(base) <= request_shapes.overhead(shape,count))
        check('frozen candidate exact', plans.require_frozen()['commit'] == 'bd9a93a2b9c418c7b01f10509bed8353014eb69e' and
              plans.REFS['spans']['tree'] == '7bceb45e6f7037e1f493b13661f780ddec0ac77c')
        try:
            plans.require_execution_ready()
            ready = True
        except ValueError:
            ready = False
        clock = next(node.value.value for node in ast.parse((HERE/'ci_study.py').read_text()).body
                     if isinstance(node, ast.Assign) and any(isinstance(t,ast.Name) and t.id=='CLOCK_PREPARATION_OBSERVATION' for t in node.targets))
        check('unfrozen clock blocks actual entry', ready == (not clock.startswith('UNFROZEN')))
        if args.require_execution_ready:
            check('publication requires actual frozen clock', ready)
        fixture = validate_fixture_schema.validate(output/'labelled-fixture-schema')
        check('72 fixture schema branches only', fixture['case_count'] == 72 and fixture['commands'] == 386 and
              fixture['exchanges'] == 204 and fixture['durable_reopens'] == 4 and not fixture['product_or_socket_executed'])
        compiler = validate_actual_compile.validate(output/'synthetic-compiler-schemas')
        check('one synthetic positive and nine strict rejections', compiler['complete'] and
              compiler['positive_cases'] == 1 and compiler['negative_cases'] == 9 and not compiler['compiler_executed'])
        elf = validate_elf_schema.validate(output/'synthetic-elf-copy-schemas')
        check('incremental primary-body copy schemas', elf['complete'] and
              elf['incomplete_cannot_enter_performance'] and elf['partial_failure_bodies_verified_without_completion_claim'])
        check('complete frozen cross oracle body', digest(HERE/'cross-oracle/cross_source_tests.rs') ==
              '7c647700938d455afe86c29ad6e0771c0528bb86ec9c1a92755efa716ae727b9')
        check('one combined 26-test oracle', len(json.loads((HERE/'cross-oracle/expected-tests.json').read_text())) == 26)
        maximum = max(row['total_bytes'] for row in memory)
        check('capacity controls do not increase max request budget', maximum == 26444944)
        result.update(status='passed_static_only', checks=len(checks), cases=26, measured_windows=624,
                      functional_windows=12, minimum_timed_seconds=1872, execution_clock_frozen=ready,
                      request_memory_plans=memory, maximum_aggregate_estimate_bytes=maximum,
                      fixture_schema=dict(cases=72,positive=60,negative=12,commands=386,exchanges=204,reopens=4),
                      source_sha256={str(p.relative_to(HERE)):digest(p) for p in sorted(HERE.rglob('*')) if p.is_file()})
    except BaseException as error:
        result.update(status='failed_static', failure=dict(type=type(error).__name__,message=str(error)), checks=len(checks))
        raise
    finally:
        (output/'checks.json').write_text(json.dumps(checks,indent=2)+'\n')
        (output/'result.json').write_text(json.dumps(result,indent=2)+'\n')
    print(json.dumps({key:value for key,value in result.items() if key not in ('request_memory_plans','source_sha256')}))


if __name__ == '__main__':
    main()
