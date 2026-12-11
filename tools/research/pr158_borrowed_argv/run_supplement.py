#!/usr/bin/env python3
"""Run only the repaired exact-8 oracle; inherit independently audited evidence."""
import argparse
import json
import os
from pathlib import Path
import subprocess
import sys
import traceback

import run_gate as gate

HERE, ROOT = gate.HERE, gate.ROOT
EXACT = gate.COMMON[8]
ORACLE = 'crates/nazo-state-server/src/embedded/argv_tests.rs'
MANIFEST = 'docs/convergence/source-manifest.json'
SCOPE = ('Eight supplemental exact-test executions across full/minimal x O0/O3-off-128 x two arms. '
         'The original run remains failed. Its 74 passing Rust tests, 24 passing protocol cases and '
         '12 layout observations are inherited after same-product source verification. '
         'No default-profile performance or adoption claim.')


def verify_inheritance(plan, evidence):
    gate.verify_source_pair(plan)
    if evidence['run_id'] != 48837719100 or evidence['actual_passed'] != 74 or evidence['actual_failed'] != 8:
        raise ValueError('inherited test evidence differs')
    if evidence['protocol_cases'] != 24 or evidence['layout_observations'] != 12 or evidence['failed_test'] != EXACT:
        raise ValueError('inherited protocol/layout/failure scope differs')
    for arm in ('parent', 'candidate'):
        old, new = evidence['pair'][arm], plan[arm]
        if set(gate.git('diff', '--name-only', old, new).splitlines()) != {ORACLE, MANIFEST}:
            raise ValueError('same-product inheritance invalidated by changed non-oracle source: ' + arm)
        marker = '#[test]\nfn inline_and_typed_requests_preserve_negotiated_protocol_semantics() {'
        old_text, new_text = [gate.git('show', sha + ':' + ORACLE).split(marker) for sha in (old, new)]
        if len(old_text) != 2 or len(new_text) != 2 or old_text[0] != new_text[0]:
            raise ValueError('the inherited shared oracle prefix changed')
        if '\n#[test]' in old_text[1] or '\n#[test]' in new_text[1]:
            raise ValueError('exact-8 must remain the final independent test in this module')
        if gate.git('rev-parse', new + ':' + ORACLE) != plan['shared_blobs'][ORACLE]:
            raise ValueError('repaired common oracle blob differs')
    for path, blob in plan['unchanged_product_blobs'].items():
        if any(gate.git('rev-parse', sha + ':' + path) != blob
               for sha in (evidence['pair']['candidate'], plan['candidate'])):
            raise ValueError('reviewed product blob changed: ' + path)


def pending():
    return dict(name=EXACT, original_index=8, status='not_executed', complete=False,
                passed=False, executed=False, execution_finished=False, rust_passed=False)


def exercise(data, arm, executable, source, env, directory, save, failures, runner=None):
    runner = runner or gate.run
    row = data['tests'][0]
    row['status'] = 'running'
    save()
    try:
        log = runner([executable, EXACT, '--exact', '--nocapture', '--test-threads=1'],
                     source, env, directory, 'exact-8', 180)
        gate.exact_pass(log.read_text())
        row.update(status='passed', complete=True, passed=True, rust_passed=True)
    except Exception as error:
        row.update(status='failed', error=repr(error))
        failures.append(dict(arm=arm, phase='exact-test', test=EXACT, error=repr(error)))
        (directory/'exact-8.failure.txt').write_text(traceback.format_exc())
    finally:
        for suffix in ('stdout', 'stderr'):
            path = directory / ('exact-8.' + suffix)
            if path.exists():
                row[suffix + '_sha256'] = gate.sha(path)
        receipt = directory/'exact-8.process.json'
        if receipt.exists():
            process = json.loads(receipt.read_text())
            row.update(executed='pid' in process, execution_finished='exit' in process,
                       process_exit=process.get('exit'))
        save()


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--features', choices=['full', 'minimal'], required=True)
    parser.add_argument('--profile', choices=['debug', 'optimized'], required=True)
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    output = args.output.resolve()
    output.mkdir(parents=True, exist_ok=False)
    plan = json.loads((HERE/'supplement-pair.json').read_text())
    evidence = json.loads((HERE/'inherited-evidence.json').read_text())
    gate.checkpoint(output/'pair.json', plan)
    gate.checkpoint(output/'inherited-evidence.json', evidence)
    result = dict(features=args.features, profile=args.profile, complete=False, collection_finished=False,
                  tools_sha=gate.git('rev-parse', 'HEAD'), tools_tree=gate.git('rev-parse', 'HEAD^{tree}'),
                  scope=SCOPE, inherited_run=evidence['run_id'], inheritance_verified=False,
                  original_run_status='failed', prior_passes_rerun=False,
                  inherited_rust_passes=74, inherited_protocol_cases=24, inherited_layout_observations=12,
                  new_protocol_cases=0, new_layout_observations=0, failures=[],
                  arms={arm: dict(sha=plan[arm], tree=plan['trees'][arm], complete=False,
                                  tests=[pending()], phase='not_executed') for arm in ('parent', 'candidate')})
    save = lambda: gate.checkpoint(output/'result.json', result)
    save()
    try:
        verify_inheritance(plan, evidence)
        result['inheritance_verified'] = True
        save()
        gate.run([sys.executable, 'tools/source_manifest.py', 'check'], ROOT, os.environ.copy(), output, 'tools-manifest', 60)
        toolchain = gate.run(['rustc', '+1.100.0', '--version', '--verbose'], ROOT, os.environ.copy(), output, 'toolchain', 60)
        if 'release: 1.100.0' not in toolchain.read_text().splitlines():
            raise ValueError('unexpected actual rustc version')
        flags = (['--release', '--config', 'profile.release.lto="off"', '--config', 'profile.release.codegen-units=128',
                  '--config', 'profile.release.debug=0'] if args.profile == 'optimized'
                 else ['--config', 'profile.dev.debug=0', '--config', 'profile.test.debug=0'])
        features = [] if args.features == 'full' else ['--no-default-features']
        for arm in ('parent', 'candidate'):
            data = result['arms'][arm]
            directory = output/arm
            directory.mkdir()
            try:
                source = output.parent / (output.name + '-' + arm + '-source')
                target = output.parent / (output.name + '-' + arm + '-target')
                if source.exists() or target.exists():
                    raise ValueError('source and target directories must be new per arm')
                data.update(source=str(source), target=str(target), cargo_flags=flags+features, phase='checkout')
                save()
                gate.run(['git', '-C', str(ROOT), 'worktree', 'add', '--detach', str(source), plan[arm]],
                         ROOT, os.environ.copy(), directory, 'checkout', 60)
                env = gate.environment(target)
                gate.run([sys.executable, 'tools/source_manifest.py', 'check'], source, env, directory, 'source-manifest', 60)
                data['phase'] = 'compile-unit-tests'
                save()
                identity, found = gate.build_identity(source, target, directory, env, flags, features, args.profile, True)
                if sorted(identity['artifact']['features']) != plan['service_features'][args.features]:
                    raise ValueError('actual feature set differs')
                if args.features == 'minimal' and any(a['target']['name'] in ('omnilua', 'nazo_lua_libraries') for a in found):
                    raise ValueError('minimal source compiled a Lua dependency')
                data['identity'] = identity
                executable = identity['binary']['path']
                listed = gate.run([executable, '--list'], source, env, directory, 'roster', 60).read_text()
                actual = {line.removesuffix(': test') for line in listed.splitlines() if line.endswith(': test')}
                prefixes = ('embedded::argv_tests::', 'resp::args_contract_tests::', 'resp::borrowed_args_tests::')
                if {name for name in actual if name.startswith(prefixes)} != set(gate.selected_tests(args.features, arm)):
                    raise ValueError('compiled test roster changed beyond the reviewed repair')
                data['phase'] = 'execute-exact-8-only'
                save()
                exercise(data, arm, executable, source, env, directory, save, result['failures'])
                if subprocess.check_output(['git', 'status', '--porcelain'], cwd=source).strip():
                    raise ValueError('tested source changed')
                data.update(complete=data['tests'][0]['passed'],
                            phase='complete' if data['tests'][0]['passed'] else 'completed_with_failures')
                save()
            except Exception as error:
                phase = data['phase']
                data.update(complete=False, error=repr(error), failure_phase=phase, phase='failed')
                if data['tests'][0]['status'] == 'not_executed':
                    data['tests'][0].update(status='blocked', blocked_by=phase)
                result['failures'].append(dict(arm=arm, phase=phase, error=repr(error)))
                (directory/'arm-failure.txt').write_text(traceback.format_exc())
                save()
        result['collection_finished'] = True
        result['complete'] = not result['failures'] and all(a['complete'] for a in result['arms'].values())
        result['new_exact_executions'] = sum(a['tests'][0]['executed'] for a in result['arms'].values())
        if not result['complete']:
            raise RuntimeError('independent supplement failure or blocked exact execution; original evidence preserved')
    except BaseException as error:
        result['error'] = repr(error)
        (output/'failure.txt').write_text(traceback.format_exc())
        raise
    finally:
        save()
        files = {str(p.relative_to(output)): dict(bytes=p.stat().st_size, sha256=gate.sha(p))
                 for p in sorted(output.rglob('*')) if p.is_file() and p.name != 'files.json'}
        gate.checkpoint(output/'files.json', files)
        print(json.dumps(dict(complete=result['complete'], scope=SCOPE,
                              new_passed={a: d['tests'][0]['passed'] for a, d in result['arms'].items()})), flush=True)


if __name__ == '__main__':
    main()
