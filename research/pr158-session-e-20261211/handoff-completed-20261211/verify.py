#!/usr/bin/env python3
"""Verify retained completed-run evidence using only Python's standard library.

This script reads archives and JSON/text. It never starts subprocesses, builds,
tests, product binaries, network requests, or workloads, and never extracts paths.
"""
from pathlib import Path
import hashlib
import json
import re
import tarfile

BASE = Path(__file__).resolve().parent
EXPECTED = {
    'parent': ('40b63f412de611650317d11cb926f18494232383', 10, 34),
    'raw_fix': ('a98c02bc17a13e91c0667c4d1d1b6aa564b7cc6a', 26, 18),
    'scope_fix': ('07a1ad5e3d4621da5670b8f2b277a92c38d5a213', 44, 0),
}
COUNTS = {'admission-000': 7, 'admission-001': 2, 'admission-002': 3, 'admission-003': 10}
CORE_FULL = sorted('fixed-clock json key-watch persistence probabilistic search timeseries vector'.split())
CORE_REDUCED = sorted('fixed-clock key-watch persistence probabilistic timeseries vector'.split())
SERVICE_FULL = sorted('default json probabilistic search sentinel timeseries vector'.split())
SERVICE_REDUCED = sorted('probabilistic sentinel timeseries vector'.split())
SUMMARY = re.compile(r'test result: (ok|FAILED)\. (\d+) passed; (\d+) failed; (\d+) ignored; (\d+) measured; (\d+) filtered out')

def digest(data):
    return hashlib.sha256(data).hexdigest()

def require(condition, message):
    if not condition:
        raise ValueError(message)

manifest = json.loads((BASE / 'manifest.json').read_text())
archive = BASE / manifest['archive']['path']
require(archive.stat().st_size == manifest['archive']['bytes'], 'archive size mismatch')
require(digest(archive.read_bytes()) == manifest['archive']['sha256'], 'archive digest mismatch')
raw = {}
with tarfile.open(archive, mode='r:xz') as tar:
    for member in tar:
        require(member.isfile(), f'non-file member: {member.name}')
        require(not member.name.startswith('/') and '..' not in Path(member.name).parts, 'unsafe member name')
        require(member.name not in raw, f'duplicate member: {member.name}')
        raw[member.name] = tar.extractfile(member).read()
require(set(raw) == {f['path'] for f in manifest['files']} | {'PROVENANCE.json'}, 'archive membership mismatch')
embedded = json.loads(raw['PROVENANCE.json'])
require(embedded == {k: v for k, v in manifest.items() if k != 'archive'}, 'embedded provenance mismatch')
for member in manifest['files']:
    value = raw[member['path']]
    require(len(value) == member['bytes'] and digest(value) == member['sha256'], f'member digest mismatch: {member["path"]}')

def obj(name):
    return json.loads(raw[name])

def command_directory(prefix, path):
    return prefix + 'commands/' + path.split('/commands/', 1)[1].rsplit('/', 1)[0]

audit = obj('derived/audit.json')
summary = {'schema': 'completed-handoff-offline-verification-v1', 'archive_sha256': manifest['archive']['sha256'], 'verified_members': len(manifest['files']), 'roles': {}, 'no_product_execution': True}
common = None
for role, (head, expect_pass, expect_fail) in EXPECTED.items():
    prefix = f'raw/{role}/'
    result = obj(prefix + 'result.json')
    declaration = obj(prefix + 'declaration.json')
    require(result['toolchain']['rustc_version'].startswith('rustc 1.100.0 ') and result['toolchain']['cargo_version'].startswith('cargo 1.100.0 '), f'{role}: toolchain version')
    initial, final = obj(prefix + 'source-initial.json'), obj(prefix + 'source-final.json')
    require(result['requested_ref'] == result['source']['head'] == initial['head'] == final['head'] == head, f'{role}: product SHA')
    require(initial['tracked_files'] == final['tracked_files'], f'{role}: source changed')
    declared_common = {s['id']: s['input']['sha256'] for s in declaration['shared_oracles']}
    reported_common = {k: v for k, v in audit['roles'][role]['common_hashes'].items() if k != 'handoff'}
    require(declared_common == reported_common, f'{role}: common-source digest receipt differs')
    if common is None:
        common = audit['roles'][role]['common_hashes']
    require(audit['roles'][role]['common_hashes'] == common, f'{role}: common-source identity differs')
    features = {}
    for flavor in ('full', 'reduced', 'union'):
        build = obj(prefix + f'builds/{flavor}/manifest.json')
        before = obj(prefix + f'builds/{flavor}/source-before.json')
        after = obj(prefix + f'builds/{flavor}/source-after.json')
        require(before['tracked_files'] == after['tracked_files'] == initial['tracked_files'], f'{role}/{flavor}: source maps')
        require(before['head'] == after['head'] == head and build['worktree'] == result['source']['path'], f'{role}/{flavor}: source identity/path')
        require(build['complete'] and build['sources_unchanged'], f'{role}/{flavor}: build incomplete')
        require(build['profile'] == {'name': 'dev', 'opt_level': 0, 'debug': 0, 'lto': 'off', 'codegen_units': 128, 'jobs': 2, 'incremental': False, 'debug_assertions': True, 'overflow_checks': True}, f'{role}/{flavor}: recorded build profile')
        actual = {}
        for line in raw[prefix + f'builds/{flavor}/cargo.jsonl'].splitlines():
            try:
                event = json.loads(line)
            except ValueError:
                continue
            target = event.get('target', {}).get('name')
            if event.get('reason') != 'compiler-artifact' or target not in ('nazo_state', 'nazo_state_server') or event['profile']['test']:
                continue
            observation = {'features': sorted(event['features']), 'profile': event['profile'], 'filenames': event['filenames']}
            require(target not in actual or actual[target] == observation, f'{role}/{flavor}: conflicting artifact')
            actual[target] = observation
        require(set(actual) == {'nazo_state', 'nazo_state_server'}, f'{role}/{flavor}: missing actual artifacts')
        wanted_core = CORE_REDUCED if flavor == 'reduced' else CORE_FULL
        wanted_service = SERVICE_FULL if flavor == 'full' else SERVICE_REDUCED
        require(actual['nazo_state']['features'] == wanted_core, f'{role}/{flavor}: core features')
        require(actual['nazo_state_server']['features'] == wanted_service, f'{role}/{flavor}: service features')
        for target, artifact in actual.items():
            profile = artifact['profile']
            require(profile['opt_level'] == '0' and profile['debuginfo'] == 0 and profile['debug_assertions'] and profile['overflow_checks'], f'{role}/{flavor}: profile')
            chosen = build['chosen_target_artifacts'][target]
            require(sorted(chosen['features']) == artifact['features'] and chosen['profile'] == profile, f'{role}/{flavor}: manifest differs from Cargo')
        features[flavor] = {target: artifact['features'] for target, artifact in actual.items()}
    totals = [0, 0]
    suites, scope_observations = [], []
    for stage in result['shared_oracles']:
        directory = command_directory(prefix, stage['result']['path'])
        stdout, stderr = raw[directory + '/stdout'].decode(), raw[directory + '/stderr'].decode()
        cr = obj(directory + '/result.json')
        parsed = SUMMARY.findall(stdout)
        require(len(parsed) == 1, f'{role}: summary count')
        status, passed, failed, ignored, measured, filtered = parsed[0]
        passed, failed, ignored, measured, filtered = map(int, (passed, failed, ignored, measured, filtered))
        require(passed + failed == COUNTS[stage['oracle_id']] == len(stage['tests']), f'{role}: suite count')
        require(ignored == measured == filtered == 0, f'{role}: skipped/filtered tests')
        require(cr['returncode'] == stage['returncode'] == (101 if failed else 0), f'{role}: exit status')
        failed_names = sorted(set(re.findall(r"thread '([^']+)'[^\n]*panicked at", stderr + stdout)) & set(stage['tests']))
        require(len(failed_names) == failed, f'{role}: failure-name count')
        totals[0] += passed
        totals[1] += failed
        suites.append({'oracle': stage['oracle_id'], 'flavor': stage['flavor'], 'passed': passed, 'failed': failed, 'failed_names': failed_names})
        if stage['oracle_id'] == 'admission-002':
            for line in stdout.splitlines():
                start = line.find('{"case":')
                if start >= 0:
                    observation = json.loads(line[start:])
                    scope_observations.append({'flavor': stage['flavor'], **{k: v for k, v in observation.items() if not k.endswith('_hex')}})
    require(totals == [expect_pass, expect_fail], f'{role}: total mismatch')
    require({(s['oracle'], s['flavor']) for s in suites} == {(oracle, flavor) for oracle in COUNTS for flavor in ('reduced', 'union')}, f'{role}: incomplete combinations')
    require(scope_observations == audit['roles'][role]['scope_observations'], f'{role}: scope observation mismatch')
    if role == 'scope_fix':
        require(len(scope_observations) == 24, 'scope fix observations incomplete')
        for observation in scope_observations:
            allowed = observation['case'] == 'deleted'
            require(observation['admitted'] == observation['source_changed'] == allowed, 'scope fix admission mismatch')
            require(observation['source_metadata_same'] and observation['physical_ft_same'], 'scope fix metadata mismatch')
    phase_count, checkpoints, reopens, commands = 0, 0, 0, 0
    for mode in ('write', 'sync'):
        saved, first_snapshots, phase_pids = {}, {}, []
        for phase in ('seed', 'reduced', 'verify'):
            events = [json.loads(line) for line in raw[prefix + f'handoff/{mode}/evidence/{phase}.jsonl'].splitlines()]
            require([e['sequence'] for e in events] == list(range(len(events))), f'{role}/{mode}/{phase}: sequence')
            require(len({e['pid'] for e in events}) == 1, 'phase process identity')
            phase_pids.append(events[0]['pid'])
            require(all(e.get('verified', True) for e in events), 'failed observation')
            command_events = [e for e in events if e['event'] == 'command']
            require(all(e['comparison'] == 'exact bytes' and e['response_hex'] == e['expected_response_hex'] for e in command_events), 'reply bytes mismatch')
            commands += len(command_events)
            for kind in ('phase_ack', 'done', 'checkpoint-complete'):
                require(sum(e['event'] == kind for e in events) == 1, f'missing {kind}')
            require(events[-1]['event'] == 'done' and events[-1]['store_closed'], 'unclean phase ending')
            ack = next(e for e in events if e['event'] == 'phase_ack')
            require(ack['checkpoint_complete'], 'checkpoint ack missing')
            stage = next(s for s in result['phases'] if s['mode'] == mode and s['phase'] == phase)
            require(stage['passed'] and stage['protocol']['passed'], 'phase failure')
            cr = obj(command_directory(prefix, stage['result']['path']) + '/result.json')
            require(cr['returncode'] == 0, 'phase exit')
            require(stage['protocol']['commands'] == len(command_events) and stage['protocol']['events'] == len(events), 'phase accounting')
            snapshots = [e for e in events if e['event'] == 'snapshot']
            saved[phase] = obj(prefix + f'handoff/{mode}/evidence/{phase}.manifest.json')
            first_snapshots[phase] = snapshots[0]['rows']
            require(snapshots[-1]['rows'] == saved[phase]['rows'], 'checkpoint snapshot differs from manifest')
            require(ack['deadline_unix_ms'] == saved[phase]['deadline_unix_ms'], 'deadline ack')
            require(len(saved[phase]['rows']) == 12 and sum(row['search_metadata'] for row in saved[phase]['rows']) == 7, 'row accounting')
            phase_count += 1
            checkpoints += 1
        require(len(set(phase_pids)) == 3, 'reused process in chain')
        require(saved['seed']['rows'] == first_snapshots['reduced'], 'first reduced raw reopen differs')
        require(saved['reduced']['rows'] == first_snapshots['verify'], 'first full raw reopen differs')
        require(len({v['deadline_unix_ms'] for v in saved.values()}) == 1, 'deadline changed across handoff')
        before = {row['key_hex']: row for row in saved['seed']['rows']}
        after = {row['key_hex']: row for row in saved['reduced']['rows']}
        require(before.keys() == after.keys(), 'key set changed in reduced phase')
        expected_after = json.loads(json.dumps(before))
        expected_after['653a683a7a']['no_evict'] = True
        expected_after['653a6a3a7a']['no_evict'] = True
        expected_after['653a6f7264696e617279']['value_hex'] = b'ordinary-reduced'.hex()
        require(after == expected_after, 'reduced phase changed undeclared bytes or metadata')
        reopens += 2
    require((phase_count, checkpoints, reopens, commands) == (6, 6, 4, 172), f'{role}: handoff totals')
    summary['roles'][role] = {'head': head, 'tree': result['source']['tree'], 'passed': totals[0], 'failed': totals[1], 'suites': suites, 'phases': phase_count, 'checkpoints': checkpoints, 'reopen_transitions': reopens, 'exact_command_observations': commands, 'scope_observations': len(scope_observations), 'features': features}

summary['limits'] = ['Completed-run evidence only, no performance result.', 'Clean checkpoint/process handoff, no crash/power-loss claim.', 'RESP2 Embedded/native handoff, not TCP/cross-node/union handoff.', 'Original fixture-source digest receipt is retained, but fixture source and executable bytes are not embedded in this addendum.']
print(json.dumps(summary, ensure_ascii=False, indent=2))
