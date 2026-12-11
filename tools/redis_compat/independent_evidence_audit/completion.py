#!/usr/bin/env python3
"""Independent completion source, ELF, invocation and lifecycle audit; no metrics."""
import argparse
import ast
from collections import Counter
from datetime import datetime, timezone
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess

TOOL_HEAD = '9a43a86c39b691f3a05aa5b045ea42990ca7da20'
EXPECTED = {
    'parent': ('e87a0011000a51d958f6ed5e1c817c24e2a9faba', 'cfcf69bb1b6d30200ec33f9b8e11e880e1bd67bf'),
    'candidate': ('d5d228eece661e71526b4154a62ac390d3458260', '158a4ff5f953822dd5df6d0c9a37b31086a3e5fc'),
}


class EvidenceDirectory:
    def __init__(self, root):
        self.root = root.resolve()

    def __enter__(self):
        return self

    def __exit__(self, *args):
        return False

    def path(self, name):
        result = (self.root / name).resolve()
        if not result.is_relative_to(self.root):
            raise ValueError('evidence path escaped its immutable input directory')
        return result

    def read(self, name):
        path = self.path(name)
        if path.stat().st_size > 4 * 1024**2:
            raise ValueError('metadata read exceeds its bounded size')
        return path.read_bytes()

    def rows(self, name):
        with self.path(name).open('rb') as stream:
            while True:
                line = stream.readline(16 * 1024**2 + 1)
                if not line:
                    break
                if len(line) > 16 * 1024**2:
                    raise ValueError('one evidence row exceeds the audit bound')
                yield json.loads(line)


def file_sha(path):
    digest = hashlib.sha256()
    with path.open('rb') as stream:
        for block in iter(lambda: stream.read(1024 * 1024), b''):
            digest.update(block)
    return digest.hexdigest()


def executable(argv):
    if not isinstance(argv, list) or not argv:
        raise ValueError('missing actual process command')
    if argv[0] == 'taskset':
        if len(argv) < 4 or argv[1] != '-c':
            raise ValueError('unexpected taskset command shape')
        return argv[3]
    return argv[0]


def bulk(data):
    return b'$' + str(len(data)).encode() + b'\r\n' + data + b'\r\n'


def normal_server(server, wanted):
    return (executable(server.get('command')) == wanted and server.get('status') == 'closed'
        and server.get('normal_shutdown') is True and server.get('shutdown_eof') is True
        and server.get('shutdown_reply_hex') == '' and type(server.get('exit_code')) is int and server['exit_code'] == 0
        and server.get('exit_before_shutdown') is None and server.get('ping_reply_hex') == b'+PONG\r\n'.hex()
        and server.get('shutdown_request_hex') == b'*2\r\n$8\r\nSHUTDOWN\r\n$3\r\nNOW\r\n'.hex())


def audit_invocations_and_lifecycle(archive, identities, commands, check):
    summary = {}
    for comparison in ('AA', 'AB'):
        stem = 'completion-' + comparison.lower()
        main_metadata = json.loads(archive.read(stem + '-main/metadata.json'))
        extra_metadata = json.loads(archive.read(stem + '-extra/metadata.json'))
        peer = 'parent' if comparison == 'AA' else 'candidate'
        check(main_metadata['parent_identity'] == identities['parent'] and main_metadata['peer_identity'] == identities[peer], comparison + ': main identities are not the exact frozen objects')
        check(extra_metadata['identities']['parent'] == identities['parent'] and extra_metadata['identities']['peer'] == identities[peer], comparison + ': concurrent identities are not the exact frozen objects')
        outer = commands[stem + '-main']['command']
        for option, role, kind in [('--parent-driver', 'parent', 'driver'), ('--candidate-driver', peer, 'driver'),
                                  ('--parent-server', 'parent', 'server'), ('--candidate-server', peer, 'server')]:
            check(outer.count(option) == 1 and outer[outer.index(option) + 1] == identities[role]['executables'][kind]['path'], comparison + ': actual runner executable option differs: ' + option)
        counts, cells, combinations = Counter(), set(), Counter()
        for row in archive.rows(stem + '-main/runs.jsonl'):
            check(row['role'] in ('parent', 'peer'), comparison + ': main row has an unknown role')
            role = 'parent' if comparison == 'AA' or row['role'] == 'parent' else 'candidate'
            wanted = identities[role]['executables']
            label = comparison + '/main/' + str(row['cell'])
            check(row['cell'] not in cells, label + ': duplicate cell')
            cells.add(row['cell'])
            check(executable(row['command']) == wanted['driver']['path'], label + ': actual driver differs')
            check(row['exit_code'] == 0 and row['result']['status'] == 'ok', label + ': driver did not finish successfully')
            result = row['result']
            check(all(result[key] == row[key] for key in ('path', 'mode', 'workload')) and result['label'] == row['role'], label + ': result is assigned to another case/arm')
            check(result['all_replies_verified'] is True and result['final_state_verified'] is True, label + ': public replies or final state were not checked')
            counts['rows'] += 1
            counts['driver_commands_verified'] += 1
            combinations[(row['path'], row['mode'], row['workload'], row['role'])] += 1
            if row['path'] == 'tcp':
                check(executable(row['server_command']) == wanted['server']['path'], label + ': actual server differs')
                check(result['reopen_verified'] is None and result['native_reopen_value_verified'] is None
                      and result['reopen_scope'] == 'not performed for Memory or externally owned TCP server', label + ': main TCP reopen boundary differs')
                counts['tcp_server_commands_verified'] += 1
                if row['mode'] != 'memory':
                    counts['tcp_durable_cells_without_reopen'] += 1
            else:
                check(row['server_command'] is None, label + ': embedded cell reports a server process')
                check(result['native_final_value_verified'] is None or result['native_final_value_verified'] is True, label + ': native final state disagrees')
                if row['mode'] != 'memory':
                    check(result['reopen_verified'] is True and (result['native_reopen_value_verified'] is None or result['native_reopen_value_verified'] is True), label + ': embedded durable close/reopen did not verify its effectful state')
                    counts['embedded_durable_reopen_verified'] += 1
        expected_main = {(path, mode, work, role) for path in ('embedded', 'tcp') for mode in ('memory', 'write', 'sync')
            for work in ('get', 'eval_const', 'evalsha_loop', 'fcall_const', 'fcall_calls') for role in ('parent', 'peer')}
        check(cells == set(range(360)) and set(combinations) == expected_main and set(combinations.values()) == {6}, comparison + ': main structural coverage is not 30 cases x 6 pairs')
        summary[comparison] = {'main': dict(counts), 'identities_exact': {'parent': identities['parent']['commit'], 'peer': identities[peer]['commit']}}
        counts, cells, combinations = Counter(), set(), Counter()
        for row in archive.rows(stem + '-extra/concurrent.jsonl'):
            check(row['role'] in ('parent', 'peer'), comparison + ': concurrent row has an unknown role')
            role = 'parent' if comparison == 'AA' or row['role'] == 'parent' else 'candidate'
            wanted = identities[role]['executables']
            label = comparison + '/concurrent/' + str(row['cell'])
            directory = stem + '-extra/concurrent-' + format(row['cell'], '04d')
            raw_command = json.loads(archive.read(directory + '/command.json'))
            raw_server = json.loads(archive.read(directory + '/server/server.json'))
            check(row['cell'] not in cells, label + ': duplicate cell')
            cells.add(row['cell'])
            check(executable(raw_command['command']) == wanted['driver']['path'] and raw_command['exit_code'] == 0, label + ': raw concurrent driver differs/failed')
            check(raw_server == row['server'] and normal_server(raw_server, wanted['server']['path']), label + ': original owned server lacks actual normal close/EOF/exit0')
            result = row['result']
            check(result['status'] == 'ok' and result['mode'] == row['mode'] and result['protocol'] == row['protocol'] and result['label'] == row['role'], label + ': concurrent result identity differs')
            check(all(result.get(k) is True for k in ['final_state_verified', 'ordinary_final_value_verified', 'lua_final_value_verified', 'quit_replies_verified']), label + ': concurrent ACK/final/QUIT assertions did not pass')
            counts['rows'] += 1
            counts['driver_commands_verified'] += 1
            counts['normal_server_closes_verified'] += 1
            combinations[(row['mode'], row['protocol'], row['role'])] += 1
            if row['mode'] == 'memory':
                check(row['reopen'] is None, label + ': Memory unexpectedly claims durable reopen')
            else:
                reopened = row['reopen']
                raw_reopened = json.loads(archive.read(directory + '/reopen/server.json'))
                check(reopened['verified'] is True and raw_reopened == reopened['server']
                      and normal_server(raw_reopened, wanted['server']['path']), label + ': reopened owned server lacks actual normal close/EOF/exit0')
                check(reopened['lua_reply_hex'] == bulk(str(result['lua_final_value']).encode()).hex()
                      and reopened['ordinary_reply_hex'] == bulk(bytes.fromhex(result['ordinary_value_hex'])).hex(), label + ': recovered public bytes disagree with acknowledged terminal state')
                counts['durable_reopens_verified'] += 1
                counts['reopened_server_closes_verified'] += 1
        expected_concurrent = {(mode, protocol, role) for mode in ('memory', 'write', 'sync') for protocol in ('RESP2', 'RESP3') for role in ('parent', 'peer')}
        check(cells == set(range(72)) and set(combinations) == expected_concurrent and set(combinations.values()) == {6}, comparison + ': concurrent structural coverage is not 6 cases x 6 pairs')
        summary[comparison]['concurrent'] = dict(counts)
    return summary


def codegen(argv):
    flags, features = {}, []
    for index, item in enumerate(argv):
        setting = argv[index + 1] if item == '-C' else item[2:] if item.startswith('-C') else None
        if setting is not None:
            name, _, value = setting.partition('=')
            flags[name] = value
        if item == '--cfg' and argv[index + 1].startswith('feature="'):
            features.append(argv[index + 1][9:-1])
    return flags, sorted(features)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--evidence', type=Path, required=True)
    parser.add_argument('--repository', type=Path, required=True)
    parser.add_argument('--provenance', type=Path, required=True)
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    checks, failures, oracles, common = 0, [], [], []
    started = datetime.now(timezone.utc).isoformat()

    def check(ok, description):
        nonlocal checks
        checks += 1
        if not ok:
            failures.append(description)

    with EvidenceDirectory(args.evidence) as archive:
        def read(name):
            return archive.read(name)

        manifest = json.loads(read('manifest.json'))
        protocol = json.loads(read('common/completion_protocol.json'))
        provenance = json.loads(args.provenance.read_text())
        check(provenance.get('status') == 'verified' and provenance.get('run_id') == 48813408572
              and provenance.get('artifact_id') == 16546492237 and provenance.get('head_sha') == TOOL_HEAD
              and provenance.get('archive_bytes') == 145248349
              and provenance.get('archive_sha256') == 'c787f2c6f8242def7c989f707ffb0065a8bcb6cc46b0a98612cc95a8d285c59c', 'original artifact provenance differs')
        check(manifest['status'] == 'complete', 'workflow did not complete')
        audit_head = subprocess.check_output(['git', 'rev-parse', 'HEAD'], cwd=args.repository, text=True).strip()
        audit_tree = subprocess.check_output(['git', 'rev-parse', 'HEAD^{tree}'], cwd=args.repository, text=True).strip()
        audit_path = Path(__file__).resolve().relative_to(args.repository.resolve()).as_posix()
        audit_blob = subprocess.check_output(['git', 'show', audit_head + ':' + audit_path], cwd=args.repository)
        check(hashlib.sha256(audit_blob).hexdigest() == file_sha(Path(__file__)), 'executing completion auditor differs from its native Git commit')
        commands = {row['name']: row for row in manifest['commands']}
        builder = subprocess.check_output(['git', 'show', TOOL_HEAD + ':tools/redis_compat/lua_remote_ci.py'], cwd=args.repository)
        check(hashlib.sha256(builder).hexdigest() == manifest['builder_sha256'], 'original producer builder differs from the actual frozen run head')
        generated = {}
        for node in ast.parse(builder).body:
            if isinstance(node, ast.Assign) and len(node.targets) == 1 and isinstance(node.targets[0], ast.Name) and node.targets[0].id in ('RUSTC_WRAPPER', 'STARTUP_SOURCE', 'RUNNER_ADAPTER'):
                generated[node.targets[0].id] = ast.literal_eval(node.value).encode()
        generated_names = {'rustc-wrapper.py': 'RUSTC_WRAPPER', 'lua_startup_probe.rs': 'STARTUP_SOURCE', 'runner_adapter.py': 'RUNNER_ADAPTER'}
        for name, wanted in manifest['common_files'].items():
            data = read('common/' + name)
            actual = hashlib.sha256(data).hexdigest()
            check(actual == wanted, 'common source/tool hash differs: ' + name)
            if name in generated_names:
                native = generated[generated_names[name]]
            else:
                source = ('crates/nazo-state-server/examples/' if name.endswith('.rs') else 'tools/redis_compat/') + name
                native = subprocess.check_output(['git', 'show', TOOL_HEAD + ':' + source], cwd=args.repository)
            check(native == data, 'common source/tool differs from native Git at the original run head: ' + name)
            common.append({'path': name, 'sha256': actual})
        difference = read('candidate.diff')
        check(hashlib.sha256(difference).hexdigest() == manifest['candidate_diff_sha256'], 'retained product diff hash differs')
        native_diff = subprocess.check_output(['git', 'diff', EXPECTED['parent'][0], EXPECTED['candidate'][0]], cwd=args.repository)
        check(difference == native_diff, 'retained diff differs from native frozen Git objects')
        native_names = subprocess.check_output(['git', 'diff', '--name-only', EXPECTED['parent'][0], EXPECTED['candidate'][0]], cwd=args.repository, text=True).splitlines()
        check(sorted(native_names) == sorted(protocol['production_files']), 'frozen product delta changes another file')
        identities = {}
        for role, (commit, tree) in EXPECTED.items():
            identity = identities[role] = json.loads(read(role + '/identity.json'))
            check(identity['commit'] == commit and identity['tree'] == tree, role + ': frozen identity differs')
            native_tree = subprocess.check_output(['git', 'rev-parse', commit + '^{tree}'], cwd=args.repository, text=True).strip()
            check(native_tree == tree, role + ': native Git tree differs')
            check(identity['sources_unchanged'] is True, role + ': producer source guard did not pass')
            check(identity['profile_environment'] == protocol['profile'], role + ': profile environment differs')
            for path, expected in protocol['common_test_sources'].items():
                data = subprocess.check_output(['git', 'show', commit + ':' + path], cwd=args.repository)
                check(len(data) == expected['bytes'] and hashlib.sha256(data).hexdigest() == expected['sha256'], role + ': shared public source differs: ' + path)
            records = [json.loads(line) for line in read(role + '/rustc-invocations.jsonl').splitlines() if line.strip()]
            recorded_argv = [row['argv'] for row in records]
            for target, record in identity['actual_codegen'].items():
                flags, _ = codegen(record['argv'])
                check(record['argv'] in recorded_argv, role + ': actual rustc argv not in raw wrapper log: ' + target)
                check(flags.get('opt-level') == '3' and flags.get('lto', 'off') == 'off'
                      and flags.get('codegen-units') == '128' and flags.get('debuginfo', '0') == '0',
                      role + ': actual O3/LTO-off/CGU128/debug0 differs: ' + target)
            artifacts = []
            terminal = []
            for line in read(role + '/completion-oracle-build.stdout').splitlines():
                if line.lstrip().startswith(b'{'):
                    row = json.loads(line)
                    if row.get('reason') == 'compiler-artifact':
                        artifacts.append(row)
                    elif row.get('reason') == 'build-finished':
                        terminal.append(row)
            check(len(terminal) == 1 and terminal[0].get('success') is True, role + ': oracle build did not finish successfully')
            for package, features in protocol['required_actual_features'].items():
                name = package.replace('-', '_')
                found = [row for row in artifacts if row['target']['name'] == name and row['target']['kind'] == ['lib']]
                check(len(found) == 1 and sorted(found[0]['features']) == sorted(features), role + ': actual runtime feature closure differs: ' + package)
                if found:
                    p = found[0]['profile']
                    check(str(p['opt_level']) == '3' and p['debuginfo'] == 0
                          and not p['debug_assertions'] and not p['overflow_checks'], role + ': actual runtime profile differs: ' + package)
            gate = identity['completion_oracles']
            check(len(gate['executed']) == 2 and gate['runtime_libraries_match_measured_product'] is True, role + ': common oracle runtime gate absent')
            for package, measured in identity['runtime_libraries'].items():
                observed = gate['runtime_libraries'][package]
                check(all(measured[key] == observed[key] for key in ('path', 'bytes', 'sha256')), role + ': oracle and measured rlib identity differs: ' + package)
            for entry in gate['executed']:
                target = entry['target']
                name = protocol['common_oracles'][target]
                raw = read(role + '/completion-' + target + '.stdout')
                output = raw.decode()
                command = commands[role + '/completion-' + target]
                check(entry['name'] == name and entry['listed'].count(name) == 1, role + ': wrong or absent exact: ' + target)
                check(command['exit_code'] == 0 and command['command'][1:] == [name, '--exact', '--test-threads=1', '--nocapture', '--color', 'never'], role + ': exact invocation differs: ' + target)
                check(hashlib.sha256(raw).hexdigest() == entry['stdout_sha256'] == command['stdout_sha256'], role + ': raw exact output SHA differs: ' + target)
                check(re.findall(r'^running (\d+) tests?$', output, re.M) == ['1'], role + ': exact did not run once: ' + target)
                check(re.findall(r'^test (.+?) \.\.\. (ok|FAILED|ignored)$', output, re.M) == [(name, 'ok')], role + ': named exact did not pass: ' + target)
                check(len(re.findall(r'^test result: ok\. 1 passed; 0 failed; 0 ignored;', output, re.M)) == 1, role + ': passing summary absent: ' + target)
                check(entry['artifact'] in artifacts, role + ': exact compiler artifact absent from raw Cargo JSON: ' + target)
                check(entry['codegen']['argv'] in recorded_argv, role + ': exact compiler argv absent from raw wrapper log: ' + target)
                flags, features = codegen(entry['codegen']['argv'])
                check(features == sorted(protocol['required_actual_features']['nazo-state-server']), role + ': exact cfg feature set differs: ' + target)
                check(flags.get('opt-level') == '3' and flags.get('lto', 'off') == 'off'
                      and flags.get('codegen-units') == '128' and flags.get('debuginfo', '0') == '0', role + ': exact actual compiler profile differs: ' + target)
                oracles.append({'role': role, 'target': target, 'exact': name, 'actual_exit_code': command['exit_code'],
                    'stdout_sha256': hashlib.sha256(raw).hexdigest(), 'reported_ELF_sha256': entry['sha256'],
                    'profile': entry['artifact']['profile'], 'actual_features': features, 'actual_codegen': flags,
                    'ELF_body_retained': False})
            for target in ('driver', 'startup'):
                row = commands[role + '/link-' + target]
                flags, _ = codegen(row['command'])
                check(row['exit_code'] == 0 and flags.get('opt-level') == '3'
                      and flags.get('lto', 'off') == 'off' and flags.get('codegen-units') == '128', role + ': common executable link profile differs: ' + target)
        check(identities['parent']['driver_source_sha256'] == identities['candidate']['driver_source_sha256'], 'the common driver source differs across arms')
        elfs = []
        for role, identity in identities.items():
            for kind in ('server', 'driver', 'startup'):
                path = archive.path(role + '/' + kind)
                expected = identity['executables'][kind]
                actual = {'role': role, 'kind': kind, 'bytes': path.stat().st_size, 'sha256': file_sha(path)}
                with path.open('rb') as stream:
                    check(stream.read(4) == b'\x7fELF', role + '/' + kind + ': retained body is not ELF')
                check(actual['bytes'] == expected['bytes'] and actual['sha256'] == expected['sha256'], role + '/' + kind + ': retained ELF bytes differ from the measured identity')
                elfs.append(actual)
        invocations = audit_invocations_and_lifecycle(archive, identities, commands, check)

    result = {'schema': 'pr158.independent-completion-source-profile-audit.v1',
        'status': 'verified' if not failures else 'failed', 'started_utc': started, 'audited_utc': datetime.now(timezone.utc).isoformat(),
        'auditor_sha256': file_sha(Path(__file__)), 'artifact_provenance_sha256': file_sha(args.provenance),
        'audit_runner': {key: os.environ.get(key) for key in ['GITHUB_RUN_ID', 'GITHUB_RUN_ATTEMPT', 'GITHUB_SHA', 'RUNNER_OS', 'RUNNER_ARCH']},
        'artifact_provenance': provenance, 'producer_tool_head': TOOL_HEAD,
        'audit_source': {'commit': audit_head, 'tree': audit_tree, 'path': audit_path, 'bytes': len(audit_blob)},
        'checks': checks, 'failures': failures, 'source_pair': EXPECTED,
        'common_files': common, 'raw_public_oracles': oracles, 'retained_ELFs': elfs,
        'invocations_and_lifecycle': invocations,
        'limits': ['No performance metrics or histograms are recomputed here.',
                   'Four actual public oracle names and successful outputs are verified; their ELF bodies and rlib bodies were not retained in this artifact.',
                   'Raw source semantic scope is inherited from the prior independent e87/d5 audit after rechecking all common source hashes.',
                   'Main TCP performance cells do not reopen, including Write/Sync cells; main embedded durable cells and the separate concurrent TCP cells check normal reopen.',
                   'Main TCP rows do not retain an owned-server close journal. Their successful driver/runner exits are not relabelled as independently observed server EOF/exit0.',
                   'The public TCP oracle checks recovered FCALL; the public embedded oracle checks recovered data but does not invoke FCALL after reopen.',
                   'Normal acknowledged close/reopen is not a crash/power-loss experiment; raw durable-store directories are not retained.',
                   'No internal pending-count instrumentation exists in this performance artifact, so it does not itself observe pending > 1.']}
    args.output.mkdir(parents=True, exist_ok=True)
    (args.output / 'receipt.json').write_text(json.dumps(result, indent=2, sort_keys=True) + '\n')
    report = ['# Independent completion source and lifecycle audit', '',
        'Status: ' + result['status'] + '.', '',
        f'Checks: {checks}; findings: {len(failures)}; raw named public oracle executions: {len(oracles)}; retained ELF bodies rehashed: {len(elfs)}.', '',
        'AA main and concurrent rows bind both process commands to the same original parent server and driver identities. AB rows bind each role to its frozen server and driver.', '',
        '## Actual lifecycle counts', '', '```json', json.dumps(invocations, indent=2), '```', '', '## Boundaries', '']
    report += ['- ' + text for text in result['limits']]
    if failures:
        report += ['', '## Findings', ''] + ['- ' + text for text in failures]
    (args.output / 'REPORT.md').write_text('\n'.join(report) + '\n')
    print(json.dumps({'status': result['status'], 'checks': checks, 'failures': failures[:20], 'raw_public_oracles': len(oracles), 'common_files': len(common), 'retained_ELFs': len(elfs)}))
    return 0 if not failures else 1


if __name__ == '__main__':
    raise SystemExit(main())
