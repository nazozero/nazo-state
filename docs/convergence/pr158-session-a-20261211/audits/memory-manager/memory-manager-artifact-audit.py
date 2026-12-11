#!/usr/bin/env python3
"""Independent read-only audit of the original memory publication CI artifacts."""
import argparse
import hashlib
import json
from pathlib import Path, PurePosixPath
import re
import shlex
import zipfile

EXPECTED = {
    'parent': ('956350d0de34cc32e5a506ec6aa14365403a4df0', '065a54780d2b5dd719dc7a24046e912ef589dcb1'),
    'candidate': ('653314e631efa3d5116f3dcc4b6ab08d153ea6c6', '59239f0582e70ba504650134200707fb57c0771a'),
}
FULL = ['cluster', 'default', 'json', 'lua', 'probabilistic', 'replication', 'search', 'sentinel', 'timeseries', 'vector']
TESTS = [
    'memory_controls::initialization_tests::initialization_cannot_restore_stale_policy_after_configuration',
    'memory_controls::initialization_tests::failed_initialization_can_retry_real_native_configuration',
    'memory_controls::initialization_tests::failed_configuration_preserves_native_policy_options_and_limit',
    'memory_controls::initialization_tests::completed_initialization_does_not_acquire_options_or_reconfigure',
    'memory_controls::initialization_tests::configuration_before_first_initialization_keeps_its_policy',
    'embedded::memory_tests::logical_access_and_reclamation_are_safe_inside_scripts_and_exec',
    'embedded::memory_tests::memory_expiration_and_ttl_reads_preserve_frequency',
    'embedded::memory_tests::ordinary_expiration_reads_preserve_frequency_in_memory_write_and_sync',
]


def digest(stream):
    return hashlib.file_digest(stream, 'sha256').hexdigest()


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--zip', type=Path, required=True)
    parser.add_argument('--artifact', type=int, required=True)
    parser.add_argument('--digest', required=True)
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    checks = []
    report = dict(artifact=args.artifact, source_zip=str(args.zip), complete=False, checks=checks, arms={})

    def check(condition, description):
        if not condition:
            raise AssertionError(description)
        checks.append(description)

    try:
        with args.zip.open('rb') as stream:
            observed_digest = digest(stream)
        check(observed_digest == args.digest.removeprefix('sha256:'), 'original artifact SHA256')
        report['artifact_sha256'] = observed_digest
        with zipfile.ZipFile(args.zip) as archive:
            names = archive.namelist()
            check(len(names) == len(set(names)), 'unique ZIP members')
            check(all(not PurePosixPath(n).is_absolute() and '..' not in PurePosixPath(n).parts for n in names), 'bounded artifact paths')
            read_json = lambda name: json.loads(archive.read(name))
            result = read_json('result.json')
            plan = read_json('pair.json')
            profile, features = result['profile'], result['features']
            report.update(profile=profile, features=features)
            check(result['complete'] is True and set(result['arms']) == {'parent', 'candidate'}, 'two completed immutable arms')
            check(profile in ('debug', 'optimized') and features in ('full', 'minimal'), 'declared matrix cell')
            check(plan['oracle_blob'] == 'c00ea4fb4e2aba0a982b8ed0b5f0094fef65a5ce', 'common reachable-entry oracle identity')
            for arm, (sha, tree) in EXPECTED.items():
                data = result['arms'][arm]
                check(plan[arm] == sha and data['sha'] == sha and data['tree'] == tree, arm+' immutable source/tree')
                check([row['name'] for row in data['tests']] == TESTS, arm+' all eight exact tests')
                artifact = data['artifact']
                check(artifact['fresh'] is False, arm+' actual fresh compilation')
                check(sorted(artifact['features']) == (FULL if features == 'full' else []), arm+' exact compiled features')
                expected_profile = dict(opt_level='3' if profile == 'optimized' else '0', debuginfo=0,
                                        debug_assertions=profile == 'debug', overflow_checks=profile == 'debug', test=True)
                check(all(artifact['profile'].get(k) == v for k, v in expected_profile.items()), arm+' Cargo actual test profile')
                binary = arm+'/'+data['binary']['retained']
                check(data['binary']['path'] == artifact['executable'], arm+' exact executable selected')
                with archive.open(binary) as stream:
                    binary_hash = digest(stream)
                check(binary_hash == data['binary']['sha256'] and archive.getinfo(binary).file_size == data['binary']['bytes'], arm+' retained executed binary hash/size')
                with archive.open(binary) as stream:
                    check(stream.read(4) == b'\x7fELF', arm+' retained executable ELF')
                for label in ('source-manifest', 'source-manifest-after'):
                    observation = read_json(arm+'/'+label+'.stdout')
                    check(observation['passed'] is True and observation['failures'] == [], arm+' '+label)
                raw = archive.read(arm+'/build.stderr').decode()
                selected = []
                for line in raw.splitlines():
                    if 'Running `' not in line or not re.search(r'--crate-name (nazo_state|nazo_state_server)(?:\s|$)', line):
                        continue
                    words = shlex.split(line.split('Running `', 1)[1].rsplit('`', 1)[0])
                    crate = words[words.index('--crate-name')+1]
                    selected.append(crate)
                    flags = {}
                    for index, word in enumerate(words):
                        item = words[index+1] if word == '-C' else word[2:] if word.startswith('-C') else None
                        if item is not None:
                            key, _, value = item.partition('=')
                            flags[key] = value or True
                    check(flags.get('opt-level', '0') == expected_profile['opt_level'], arm+' '+crate+' executed optimization')
                    check(flags.get('debuginfo', '0') == '0' and flags.get('codegen-units') == '128', arm+' '+crate+' executed debug/CGU')
                    check(flags.get('lto') in (None, 'off', 'no') and flags.get('linker-plugin-lto') in (None, 'off', 'no'), arm+' '+crate+' executed LTO off')
                    check(('--test' in words) == (crate == 'nazo_state_server'), arm+' '+crate+' actual target type')
                check(sorted(selected) == ['nazo_state', 'nazo_state_server'], arm+' two executed first-party compiler targets')
                roster = archive.read(arm+'/roster.stdout').decode().splitlines()
                check(all(name+': test' in roster for name in TESTS), arm+' compiled test roster')
                observations = []
                for i, test in enumerate(TESTS):
                    stem = f'{arm}/exact-{i}'
                    process = read_json(stem+'.process.json')
                    out = archive.read(stem+'.stdout').decode()
                    err = archive.read(stem+'.stderr').decode()
                    negative = arm == 'parent' and i == 0
                    check(process['exit'] == process['expected_exit'] == (101 if negative else 0), stem+' actual exit code')
                    check(process['argv'] == [artifact['executable'], test, '--exact', '--nocapture', '--test-threads=1'], stem+' actual exact invocation')
                    check(('0 passed; 1 failed;' if negative else '1 passed; 0 failed;') in out, stem+' exactly one executed result')
                    check(data['tests'][i]['expected_failure'] == negative, stem+' original result classification')
                    if i == 0:
                        check('MEMORY_MANAGER_SCHEDULE publication_owned='+('false' if negative else 'true') in err, stem+' actual publication ordering')
                        check(('MEMORY_MANAGER_INITIALIZATION_RESTORED_STALE_POLICY' in err) == negative, stem+' final native-state counterexample marker')
                    observations.append(dict(test=test, exit=process['exit'], classification='expected parent counterexample' if negative else 'positive'))
                report['arms'][arm] = dict(source=sha, tree=tree, tests=observations, binary_sha256=binary_hash)
            process_count = 0
            file_count = 0
            for name in names:
                if not name.endswith('.process.json'):
                    continue
                process_count += 1
                process = read_json(name)
                check('interrupted' not in process and process['exit'] == process['expected_exit'], name+' no interruption/unexpected exit')
                for leaf, identity in process['files'].items():
                    member = str(PurePosixPath(name).parent/leaf)
                    with archive.open(member) as stream:
                        observed = digest(stream)
                    check(observed == identity['sha256'] and archive.getinfo(member).file_size == identity['bytes'], member+' original log hash/size')
                    file_count += 1
            report.update(complete=True, process_records=process_count, verified_process_files=file_count,
                          executed_tests=16, expected_parent_counterexamples=1, positive_results=15)
    except BaseException as error:
        report['error'] = repr(error)
        raise
    finally:
        report['check_count'] = len(checks)
        args.output.write_text(json.dumps(report, indent=2)+'\n')
        print(json.dumps({k:v for k,v in report.items() if k not in ('checks', 'arms')}))


if __name__ == '__main__':
    main()
