#!/usr/bin/env python3
"""Bind small original inspection evidence to all retained compiler-output bodies."""
import argparse
from datetime import datetime, timezone
import hashlib
import json
from pathlib import Path, PurePosixPath
import subprocess

from demand_source import SOURCE_PAIR, file_identity, require

SOURCE_HEAD = '7e98d1d499cf23cafb4a4dce5ac444403b744f27'
INSPECTION_HEAD = '29b69a7a861e9f5fc8074344740829c8634491b2'
BODY_PREFIX = 'demand-performance-evidence/'
OLD_OUTPUT = '/home/runner/work/_temp/' + BODY_PREFIX
EXPECTED_LIBRARIES = {'nazo-state-server', 'nazo-state', 'omnilua', 'lua-stdlib', 'nazo-lua-libraries'}
EXACTS = {
    'lua_runtime': 'cache_contract::public_cache_contract_is_shared_by_embedded_connections_and_native_storage',
    'tcp': 'protocol::script_cache_contract::public_cache_contract_is_shared_by_tcp_and_native_storage',
}


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('--inspection', type=Path, required=True)
    p.add_argument('--repository', type=Path, required=True)
    p.add_argument('--output', type=Path, required=True)
    a = p.parse_args()
    base = a.inspection / 'demand-failure-inspection'
    evidence = base / 'unpacked/demand-performance-evidence'
    a.output.mkdir(exist_ok=True, parents=True)
    findings = []
    checks = 0

    def check(value, message):
        nonlocal checks
        checks += 1
        if not value:
            findings.append(message)

    def load(path):
        return json.loads(Path(path).read_text())

    provenance = load(base / 'provenance.json')
    inspection = load(base / 'inspection-receipt.json')
    gate = load(a.inspection / 'demand-failure-controls/gate.json')
    index_path = base / 'archive-members.jsonl'
    index_rows = [json.loads(line) for line in index_path.read_text().splitlines()]
    index = {row['path']: row for row in index_rows}
    check(len(index) == len(index_rows) == 307, 'member count or unique path inventory differs')
    check(sum(row['bytes'] for row in index_rows) == 2557478695, 'actual expanded bytes differ')
    check(all(row.get('fully_hashed') is True for row in index_rows), 'a member was not completely streamed')
    check(file_identity(index_path) == provenance['member_index'] == inspection['member_index'], 'index raw byte binding differs')
    check(file_identity(base / 'inspection-receipt.json') == provenance['inspection_receipt'], 'inspection receipt binding differs')
    check(provenance['status'] == 'verified' and inspection['status'] == 'inspected'
        and gate['status'] == 'inspected' and not inspection['findings'], 'isolated inspection did not complete')
    check(provenance['run_id'] == 48839008374 and provenance['artifact_id'] == 16555642139
        and provenance['source_conclusion'] == 'failure' and provenance['head_sha'] == SOURCE_HEAD
        and provenance['archive_bytes'] == 545493354
        and provenance['archive_sha256'] == '97b70c83dc6267452716157bbf935b303e826b9f10c95d99dbb2953f2929c365',
        'original failed artifact identity differs')
    check(provenance['audit_run']['GITHUB_SHA'] == INSPECTION_HEAD
        and provenance['audit_run']['GITHUB_RUN_ID'] == '48847522485', 'actual remote inspection identity differs')
    for name in ('source-run.json', 'source-artifact.json'):
        check(file_identity(base / name)['sha256'] == provenance[name + '_sha256'], 'actual API metadata bytes differ: ' + name)
    for filename, expected in inspection['tool_sources'].items():
        native = subprocess.check_output(['git', '-C', str(a.repository), 'show',
            INSPECTION_HEAD + ':tools/redis_compat/independent_evidence_audit/' + filename])
        check({'bytes': len(native), 'sha256': hashlib.sha256(native).hexdigest()} == expected,
            'actual inspection source differs from frozen native Git: ' + filename)

    def indexed(relative, expected=None):
        row = index.get(BODY_PREFIX + relative)
        check(row is not None and row.get('fully_hashed') is True, 'member body missing or incomplete: ' + relative)
        if row is None:
            return None
        actual = {key: row[key] for key in ('bytes', 'sha256')}
        if expected is not None:
            check(actual == {key: expected[key] for key in actual}, 'member body and declaration differ: ' + relative)
        return actual

    manifest = load(evidence / 'manifest.json')
    manifest_id = file_identity(evidence / 'manifest.json')
    indexed('manifest.json', manifest_id)
    check(manifest['status'] == 'partial' and manifest['demand_ab_started'] is False, 'original partial/AB boundary differs')
    commands = {row['name']: row for row in manifest['commands']}
    check(len(commands) == len(manifest['commands']), 'duplicate original command name')
    bound_streams = 0
    for name, command in commands.items():
        for stream in ('stdout', 'stderr'):
            item = command[stream]
            check(item['path'] == OLD_OUTPUT + name + '.' + stream, 'original command stream path differs: ' + name)
            indexed(name + '.' + stream, item)
            bound_streams += 1

    bodies, public = {}, {}
    public_missing = []
    for role, (commit, tree) in SOURCE_PAIR.items():
        identity_path = evidence / role / 'identity.json'
        identity = load(identity_path)
        indexed(role + '/identity.json', file_identity(identity_path))
        check(identity == manifest['builds'][role], 'identity.json differs from manifest copy: ' + role)
        check(identity['commit'] == commit and identity['tree'] == tree, 'frozen product Git identity differs: ' + role)
        native_tree = subprocess.check_output(['git', '-C', str(a.repository), 'rev-parse', commit + '^{tree}'], text=True).strip()
        check(native_tree == tree, 'native Git tree differs: ' + role)
        check(set(identity['executables']) == {'driver', 'server'}, 'unexpected executable body inventory: ' + role)
        role_bodies = {'executables': {}, 'runtime_libraries': {}}
        for kind, expected in identity['executables'].items():
            relative = role + '/' + kind
            check(expected['path'] == OLD_OUTPUT + relative, 'measured executable path differs: ' + relative)
            role_bodies['executables'][kind] = {'path': relative, **indexed(relative, expected),
                'full_byte_hash_method': 'original isolated inspector streamed this exact ZIP member',
                'locally_extracted': False, 'magic_independently_checked': False}
        check(set(identity['runtime_libraries']) == EXPECTED_LIBRARIES, 'retained runtime package inventory differs: ' + role)
        check(set(identity['public_oracles']['runtime_libraries']) == EXPECTED_LIBRARIES, 'public runtime inventory differs: ' + role)
        for package, expected in identity['runtime_libraries'].items():
            relative = role + '/runtime-libraries/' + package + '.rlib'
            check(expected['artifact_path'] == OLD_OUTPUT + relative, 'retained rlib path differs: ' + relative)
            oracle_lib = identity['public_oracles']['runtime_libraries'][package]
            check({key: expected[key] for key in ('path', 'bytes', 'sha256')} == oracle_lib,
                'public oracle recorded runtime body identity differs: ' + role + '/' + package)
            role_bodies['runtime_libraries'][package] = {'path': relative, **indexed(relative, expected),
                'original_compiler_output_path': expected['path'], 'retained_target_path': expected['retained_path'],
                'full_byte_hash_method': 'original isolated inspector streamed this exact ZIP member',
                'locally_extracted': False, 'archive_magic_independently_checked': False}
        bodies[role] = role_bodies
        check(commands[role + '/cargo-build']['exit_code'] == 0
            and commands[role + '/link-driver']['exit_code'] == 0
            and commands[role + '/public-oracle-build']['exit_code'] == 0, 'recorded build/link command failed: ' + role)
        public[role] = []
        executed = identity['public_oracles']['executed']
        check(len(executed) == 2 and {item['target'] for item in executed} == set(EXACTS), 'recorded public exact inventory differs')
        for item in executed:
            target = item['target']; exact = EXACTS[target]
            command = commands[role + '/public-' + target]
            listing = commands[role + '/public-' + target + '-list']
            check(item['name'] == exact and item['passed'] is True and exact in item['listed'], 'recorded public exact differs')
            check(command['exit_code'] == 0 and listing['exit_code'] == 0, 'recorded public exact/list command failed')
            check(command['command'] == [item['artifact']['executable'], exact, '--exact', '--test-threads=1', '--nocapture', '--color', 'never'],
                'recorded actual exact invocation differs')
            raw = indexed(role + '/public-' + target + '.stdout')
            check(raw['sha256'] == item['stdout_sha256'] == command['stdout']['sha256'], 'exact stdout triple-byte binding differs')
            basename = Path(item['artifact']['executable']).name
            actual_body_paths = [name for name in index if PurePosixPath(name).name == basename]
            check(not actual_body_paths, 'public oracle binary unexpectedly retained; update stated scope')
            public[role].append({'target': target, 'name': exact, 'recorded_exit_code': command['exit_code'],
                'actual_stdout_member': role + '/public-' + target + '.stdout', **raw,
                'stdout_content_independently_parsed': False, 'public_test_ELF_body_retained': bool(actual_body_paths),
                'recorded_ELF_sha256': item['sha256']})
            public_missing.extend([role + '/public-' + target + '.stdout', role + '/public-' + target + '-list.stdout'])

    raw_needed = sorted(set(public_missing + [role + '/' + name for role in SOURCE_PAIR for name in (
        'cargo-build.stdout', 'cargo-artifacts.json', 'rustc-invocations.jsonl', 'public-oracle-build.stdout',
        'public-oracle-runtime-comparison.json', 'source-manifest-before.stdout', 'source-manifest-after.stdout')]))
    missing = [{'path': name, **indexed(name)} for name in raw_needed]
    result = {'schema': 'pr158.demand-initial-compiled-body-bindings.v1',
        'status': 'verified-byte-bindings' if not findings else 'failed', 'findings': findings, 'checks': checks,
        'checked_utc': datetime.now(timezone.utc).isoformat(), 'auditor_sha256': file_identity(Path(__file__))['sha256'],
        'source_head': SOURCE_HEAD, 'source_run': 48839008374, 'source_conclusion': 'failure',
        'manifest': manifest_id, 'member_index': file_identity(index_path),
        'original_archive': {key: provenance[key] for key in ('archive_bytes', 'archive_sha256', 'archive_members', 'expanded_bytes')},
        'remote_inspection': provenance['audit_run'], 'bodies': bodies, 'public_gate_record_bindings': public,
        'manifest_command_streams_bound': bound_streams, 'raw_evidence_still_needed_for_full_build_and_public_gate_audit': missing,
        'missing_raw_selected_bytes': sum(item['bytes'] for item in missing),
        'limits': ['Actual body bytes were streamed and hashed by the frozen isolated inspection, not downloaded again locally.',
            'Retained format magic and product execution are not checked here.',
            'Public exact raw stdout/listing and Cargo/rustc raw stream contents remain unread locally; their full original member hashes match declarations.',
            'No full source or public correctness acceptance is inferred from producer identity fields.',
            'Any future measurement must retain the failed original and begin a separately identified complete AA panel; this receipt authorizes no performance conclusion.']}
    (a.output / 'compiled-body-bindings.json').write_text(json.dumps(result, sort_keys=True, indent=2) + '\n')
    print(json.dumps({key: result[key] for key in ('status', 'findings', 'checks', 'manifest_command_streams_bound', 'missing_raw_selected_bytes')}))
    return 0 if not findings else 1


if __name__ == '__main__':
    raise SystemExit(main())
