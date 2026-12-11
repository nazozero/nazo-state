"""Sequential original-CI builds; stop on any failure and never run workloads."""
import argparse
import hashlib
import json
from pathlib import Path
import subprocess
import time

ROOT = Path('/workspace/scratch/9b095fa4a08b')


def digest(path):
    with Path(path).open('rb') as stream:
        return hashlib.file_digest(stream, 'sha256').hexdigest()


def codegen_flags(argv):
    return [argv[i+1] for i, item in enumerate(argv[:-1]) if item == '-C']


def verify(source):
    role = source['role']
    path = ROOT / 'validation' / (role+'-ci/manifest.json')
    manifest = json.loads(path.read_text())
    observed = json.loads((ROOT / 'validation' / (role+'-rustc-argv.json')).read_text())
    observation = json.loads((ROOT / 'validation' / (role+'-build-observation.json')).read_text())
    checks = []

    def check(name, condition, details=None):
        checks.append({'name': name, 'passed': bool(condition), 'details': details})

    check('exact_clean_source', manifest['source']['head'] == source['head']
          and manifest['source']['head_tree'] == source['head_tree'] and not manifest['source']['dirty']
          and not manifest['source']['untracked'] and observation['source_still_exact'] and observation['source_still_clean'])
    check('complete_original_ci', manifest['complete'] and manifest['profile'] == 'ci-release'
          and manifest['checked_in_release_profile'] == {'debug':1, 'lto':'thin', 'codegen-units':1})
    check('native_only_contract', manifest['native_only'] and manifest['available_surfaces'] == ['native']
          and set(manifest['binaries']) == {'native-driver'})
    check('rust_1_100', manifest['rustc'].startswith('rustc 1.100.0 '))
    check('no_compiler_wrapper', manifest['wrapper_sha256'] is None and observation['compiler_wrapper'] is None)
    check('original_driver', manifest['driver_source_sha256'] == '3be5ffcced64ad4b5386924b9023aabd701e679c8fb6e98f8ebab8a545e478c6')
    check('frozen_source_snapshot', digest(source['source_snapshot']) == source['source_snapshot_sha256'])
    binary = manifest['binaries']['native-driver']
    check('binary_sha256', digest(binary['path']) == binary['sha256'], binary['sha256'])
    for name in ('nazo_state','nazo_linux_io'):
        artifacts = [item for item in manifest['artifacts']['native'] if item['target']['name'] == name]
        check(name+'_fresh', len(artifacts) == 1 and artifacts[0]['fresh'] is False,
              [{'package_id': item['package_id'], 'fresh': item['fresh']} for item in artifacts])
        check(name+'_profile', len(artifacts) == 1 and artifacts[0]['profile'] == {
            'opt_level':'3', 'debuginfo':1, 'debug_assertions':False, 'overflow_checks':False, 'test':False})
        if name == 'nazo_state':
            check('native_features', len(artifacts) == 1 and artifacts[0]['features'] == ['default','fixed-clock','persistence'])
    core = [item['argv'] for item in observed if '--crate-name' in item['argv']
            and item['argv'][item['argv'].index('--crate-name')+1] == 'nazo_state']
    driver = [item['argv'] for item in observed if any(arg.endswith('/pr158_performance/driver.rs') for arg in item['argv'])]
    check('actual_core_argv', len(core) == 1 and {'opt-level=3','codegen-units=1','debuginfo=1','linker-plugin-lto'} <= set(codegen_flags(core[0])), core)
    check('actual_driver_argv', len(driver) == 1 and {'opt-level=3','codegen-units=1','debuginfo=1','lto=thin'} <= set(codegen_flags(driver[0])), driver)
    report = {'role':role, 'status':'passed' if all(item['passed'] for item in checks) else 'failed',
              'source_head':source['head'], 'manifest_sha256':digest(path),
              'runtime_tests_or_benchmarks_executed':False, 'checks':checks}
    with (ROOT / 'validation' / (role+'-build-verification.json')).open('x') as out:
        json.dump(report, out, indent=2)
        out.write('\n')
    if report['status'] != 'passed':
        raise RuntimeError('build verification failed for '+role)
    return {'role':role, 'head':source['head'], 'manifest':str(path),
            'manifest_sha256':report['manifest_sha256'], 'native_driver_sha256':binary['sha256'],
            'seconds':observation['seconds'], 'max_child_rss_kib':observation['max_child_rss_kib']}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--include-overwrite', action='store_true')
    args = parser.parse_args()
    index = json.loads((ROOT / 'validation/native-causal-source-index.json').read_text())
    sources = [row for row in index['sources'] if row['role'] != 'main'
               and (row['role'] != 'overwrite' or args.include_overwrite)]
    sequence = ROOT / 'validation/native-stage-build-sequence.jsonl'
    assert not sequence.exists()
    with sequence.open('x') as log:
        for source in sources:
            cmd = ['python3', str(ROOT / 'recovery/observe_ci_build.py'), '--label', source['role'],
                   '--repo', source['source'], '--head', source['head'], '--native-only']
            log.write(json.dumps({'event':'started', 'role':source['role'], 'command':cmd, 'unix':time.time()})+'\n')
            log.flush()
            result = subprocess.run(cmd, cwd=ROOT)
            if result.returncode:
                log.write(json.dumps({'event':'failed', 'role':source['role'], 'exit_code':result.returncode, 'unix':time.time()})+'\n')
                log.flush()
                raise SystemExit(result.returncode)
            try:
                result = verify(source)
            except Exception as exc:
                log.write(json.dumps({'event':'verification_failed', 'role':source['role'], 'error':repr(exc), 'unix':time.time()})+'\n')
                log.flush()
                raise
            log.write(json.dumps({'event':'verified', **result, 'unix':time.time()})+'\n')
            log.flush()
            print(json.dumps({'event':'verified', **result}), flush=True)
    print(json.dumps({'event':'all_requested_native_builds_verified', 'roles':[row['role'] for row in sources],
                      'workloads_executed':False}), flush=True)


if __name__ == '__main__':
    main()
