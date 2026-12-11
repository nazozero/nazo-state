#!/usr/bin/env python3
"""Independent cache source/ELF/public-output/lifecycle reader; never run products."""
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

from completion import EvidenceDirectory, bulk, codegen, executable, file_sha, normal_server

TOOL_HEAD = '8296a96a765ca69299c813faebf34803cc509bbe'
PROTOCOL_SHA = 'b233b4a923d263b7ea4cd76dfae865511a322bb02fb7e9cf2129d95b3ae97641'
PROTOCOL_CANONICAL_SHA = '8214cb5551c39f599a509ff8abdbb11defad5a13ac0396c9b6cb8a5fe4b4db76'
PAIR = {
    'parent': ('4d6bb451020e2b528fca8f189ef9521b7769dbc0', 'd8fa67b5f8f42cc9724851ee09dbcce9b0e649d9',
        'c390072ffdecf14382b3b8bde7f8c5929cbe1e28', 'b5755f96bc7ca87b29f6e121a2355d0f93a4c672'),
    'candidate': ('8124bbfc6b86cfdf2805830d7426dea6e433e506', '8746b910ac032acfaf72ecd4b95f4317de016997',
        'f53b5e707364a9604fe66acdcb6dd2fc0e25a54f', '9d4d40be421fa3c10705ab7db3695261b7939500'),
}


def panels_for(manifest, has_aa, has_ab):
    state = manifest.get('status')
    gate = manifest.get('cache_aa_gate', {}).get('ab_allowed')
    if state == 'complete' and has_aa and has_ab and gate is True and manifest.get('cache_ab_started') is True and manifest.get('panel_order') == ['cache-aa', 'cache-ab']:
        return ['AA', 'AB']
    if state == 'inconclusive' and has_aa and not has_ab and gate is False and manifest.get('cache_ab_started') is False and manifest.get('panel_order') == ['cache-aa']:
        return ['AA']
    raise ValueError('manifest status, AA gate, AB admission and actual panel presence disagree')


def cargo_rows(data):
    artifacts, terminal, last, other = [], [], None, []
    for line_number, line in enumerate(data.splitlines(), 1):
        if line.lstrip().startswith(b'{'):
            item = last = json.loads(line)
            if item.get('reason') == 'compiler-artifact':
                artifacts.append(item)
            elif item.get('reason') == 'build-finished':
                terminal.append(item)
        elif line.strip() and not re.fullmatch(rb'\[[A-Za-z0-9_-]+ v?[0-9][^\]\r\n]*\](?: .*)?', line):
            other.append(line_number)
    if other or len(terminal) != 1 or terminal[0].get('success') is not True or last is not terminal[0]:
        raise ValueError('raw Cargo output is not one successful terminal build')
    return artifacts


def flag(command, name):
    if command.count(name) != 1:
        raise ValueError('missing or duplicate actual command option: ' + name)
    return command[command.index(name) + 1]


def profile_ok(profile):
    return (str(profile['opt_level']) == '3' and profile['debuginfo'] == 0
        and profile['debug_assertions'] is False and profile['overflow_checks'] is False)


def codegen_ok(flags):
    return (flags.get('opt-level') == '3' and flags.get('lto', 'off') == 'off'
        and flags.get('codegen-units') == '128' and flags.get('debuginfo', '0') == '0')


def bind_output(evidence, folder, expected, wanted_binary, check, label):
    command = json.loads(evidence.read(folder + '/command.json'))
    check(type(command.get('exit_code')) is int and command['exit_code'] == 0 and not command.get('timed_out') and 'error' not in command,
        label + ': actual command did not complete successfully')
    check(executable(command['command']) == wanted_binary, label + ': actual ELF path differs')
    identities = {}
    for name in ('driver.stdout', 'driver.stderr'):
        path = evidence.path(folder + '/' + name)
        identities[name] = {'bytes': path.stat().st_size, 'sha256': file_sha(path)}
        check(command.get(name) == identities[name], label + ': raw command stream hash/bytes differ: ' + name)
    path = evidence.path(folder + '/driver.stdout')
    if path.stat().st_size > 64 * 1024**2:
        raise ValueError('one raw driver JSON exceeds the bounded evidence reader size')
    with path.open() as stream:
        actual = json.load(stream)
    check(actual == expected, label + ': runs.jsonl result differs from actual driver.stdout JSON')
    check(actual.get('status') == 'ok', label + ': actual Rust output is partial or failed')
    return command['command'], {'command_sha256': file_sha(evidence.path(folder + '/command.json')), **identities}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--evidence', type=Path, required=True)
    parser.add_argument('--repository', type=Path, required=True)
    parser.add_argument('--output', type=Path, required=True)
    parser.add_argument('--provenance', type=Path, required=True)
    args = parser.parse_args()
    args.output.mkdir(parents=True, exist_ok=True)
    started, checks, findings, metrics = datetime.now(timezone.utc).isoformat(), 0, [], {}

    def check(ok, description):
        nonlocal checks
        checks += 1
        if not ok:
            findings.append(description)

    def git(*arguments):
        return subprocess.check_output(['git', *arguments], cwd=args.repository, stderr=subprocess.DEVNULL)

    try:
        with EvidenceDirectory(args.evidence) as evidence:
            read = evidence.read
            manifest = json.loads(read('manifest.json'))
            protocol_raw = read('common/cache_protocol.json')
            protocol = json.loads(protocol_raw)
            provenance = json.loads(args.provenance.read_text())
            check(provenance.get('status') == 'verified' and provenance.get('run_id') == 48822051283
                and provenance.get('artifact_id') == 16550469184 and provenance.get('head_sha') == TOOL_HEAD
                and provenance.get('archive_bytes') == 147954394
                and provenance.get('archive_sha256') == '88cb4354d19060352ec12dee69d09eb595194b166c62ca5b3561fb5d15cea6b6',
                'the original cache ZIP/provenance differs from the frozen source run')
            check(hashlib.sha256(protocol_raw).hexdigest() == PROTOCOL_SHA
                and hashlib.sha256(json.dumps(protocol, sort_keys=True, separators=(',', ':')).encode()).hexdigest() == PROTOCOL_CANONICAL_SHA,
                'the frozen original cache protocol differs')
            check(manifest.get('cache_protocol') == protocol, 'manifest protocol differs from its original common file')
            check(manifest.get('frozen_binaries_unchanged') is True, 'original retained executable guard did not pass')
            check('release: 1.100.0\n' in manifest.get('rustc', '') and manifest.get('cargo', '').startswith('cargo 1.100.0 '), 'recorded toolchain differs from the frozen actual builder')
            metrics.update(manifest_sha256=file_sha(evidence.path('manifest.json')), protocol_sha256=PROTOCOL_SHA,
                protocol_canonical_sha256=PROTOCOL_CANONICAL_SHA, artifact_provenance=provenance,
                observation_status=manifest.get('status'), source_pair=PAIR, producer_tool_head=TOOL_HEAD)
            panels = panels_for(manifest, evidence.path('cache-aa/metadata.json').is_file(),
                evidence.path('cache-ab').exists() or evidence.path('cache-ab-analysis.json').exists())
            metrics['panels_observed'] = panels
            metrics['candidate_AB_executed'] = 'AB' in panels
            commands = {item['name']: item for item in manifest['commands']}
            check(len(commands) == len(manifest['commands']), 'duplicate manifest command receipt')
            audit_head = git('rev-parse', 'HEAD').decode().strip()
            source_files = {}
            for name in ('cache_source.py', 'completion.py', 'fetch_cache_artifact.py', 'fetch_artifact.py'):
                path = Path(__file__).with_name(name).resolve()
                relative = path.relative_to(args.repository.resolve()).as_posix()
                blob = git('show', audit_head + ':' + relative)
                check(hashlib.sha256(blob).hexdigest() == file_sha(path), 'executing independent audit source differs from native Git: ' + name)
                source_files[relative] = {'bytes': len(blob), 'sha256': file_sha(path)}
            metrics['audit_source'] = {'commit': audit_head, 'tree': git('rev-parse', 'HEAD^{tree}').decode().strip(), 'files': source_files}
            builder = git('show', TOOL_HEAD + ':tools/redis_compat/lua_remote_ci.py')
            check(hashlib.sha256(builder).hexdigest() == manifest['builder_sha256'], 'original builder differs from the actual run head')
            generated = {}
            for node in ast.parse(builder).body:
                if isinstance(node, ast.Assign) and len(node.targets) == 1 and isinstance(node.targets[0], ast.Name) and node.targets[0].id in ('RUSTC_WRAPPER', 'STARTUP_SOURCE', 'RUNNER_ADAPTER'):
                    generated[node.targets[0].id] = ast.literal_eval(node.value).encode()
            generated_names = {'rustc-wrapper.py': 'RUSTC_WRAPPER', 'lua_startup_probe.rs': 'STARTUP_SOURCE', 'runner_adapter.py': 'RUNNER_ADAPTER'}
            for name, wanted in manifest['common_files'].items():
                blob = read('common/' + name)
                check(hashlib.sha256(blob).hexdigest() == wanted, 'retained common file hash differs: ' + name)
                if name in generated_names:
                    native = generated[generated_names[name]]
                else:
                    relative = ('crates/nazo-state-server/examples/' if name.endswith('.rs') else 'tools/redis_compat/') + name
                    native = git('show', TOOL_HEAD + ':' + relative)
                check(blob == native, 'retained common file differs from native Git at the original run head: ' + name)
            metrics['native_common_files_verified'] = len(manifest['common_files'])
            differences = git('diff', '--name-only', PAIR['parent'][0], PAIR['candidate'][0]).decode().splitlines()
            check(set(differences) == set(protocol['production_files'] + protocol['allowed_metadata_paths']), 'tested pair changes another production or metadata path')
            check(git('diff', PAIR['parent'][0], PAIR['candidate'][0]) == read('candidate.diff'), 'retained candidate diff differs from native Git')
            headers = git('cat-file', '-p', PAIR['candidate'][0]).split(b'\n\n', 1)[0].splitlines()
            check([line[7:].decode() for line in headers if line.startswith(b'parent ')] == [PAIR['parent'][0]], 'candidate is not a direct child of the common test parent')
            allowed_common = set(protocol['common_test_sources']) | {'docs/convergence/lua-script-cache-contract.md', 'docs/convergence/source-manifest.json'}
            identities, oracles, elfs = {}, [], []
            for role, (commit, tree, product, product_tree) in PAIR.items():
                identity = identities[role] = json.loads(read(role + '/identity.json'))
                check(identity['commit'] == commit and identity['tree'] == tree and git('rev-parse', commit + '^{tree}').decode().strip() == tree, role + ': actual tested source/tree differs')
                check(git('rev-parse', product + '^{tree}').decode().strip() == product_tree, role + ': original product tree differs')
                check(set(git('diff', '--name-only', product, commit).decode().splitlines()) <= allowed_common, role + ': common oracle tree changed production')
                check(identity['sources_unchanged'] is True and identity['profile_environment'] == protocol['profile'], role + ': source or profile guard differs')
                for path, wanted in protocol['common_test_sources'].items():
                    blob = git('show', commit + ':' + path)
                    check(len(blob) == wanted['bytes'] and hashlib.sha256(blob).hexdigest() == wanted['sha256'], role + ': shared public source differs: ' + path)
                actual_argv = [json.loads(line)['argv'] for line in read(role + '/rustc-invocations.jsonl').splitlines() if line.strip()]
                for target, recorded in identity['actual_codegen'].items():
                    flags, _ = codegen(recorded['argv'])
                    check(recorded['argv'] in actual_argv and codegen_ok(flags), role + ': actual O3/off/CGU128/debug0 codegen differs: ' + target)
                builds = {}
                for kind in ('cargo-build', 'cache-oracle-build'):
                    raw = read(role + '/' + kind + '.stdout')
                    command = commands[role + '/' + kind]
                    check(command['exit_code'] == 0 and hashlib.sha256(raw).hexdigest() == command['stdout_sha256'], role + ': actual build output differs: ' + kind)
                    builds[kind] = cargo_rows(raw)
                    for package, features in protocol['required_actual_features'].items():
                        found = [item for item in builds[kind] if item['target']['name'] == package.replace('-', '_') and item['target']['kind'] == ['lib']]
                        check(len(found) == 1 and sorted(found[0]['features']) == sorted(features) and profile_ok(found[0]['profile']), role + ': raw runtime profile/features differ: ' + kind + '/' + package)
                gate = identity['cache_oracles']
                check(len(gate['executed']) == 2 and gate['runtime_libraries_match_measured_product'] is True, role + ': public oracle runtime binding absent')
                for package, measured in identity['runtime_libraries'].items():
                    observed = gate['runtime_libraries'][package]
                    check(all(measured[key] == observed[key] for key in ('path', 'bytes', 'sha256')), role + ': reported test/measurement runtime library identity differs: ' + package)
                for entry in gate['executed']:
                    target, name = entry['target'], protocol['common_oracles'][entry['target']]
                    raw = read(role + '/cache-' + target + '.stdout')
                    text = raw.decode()
                    command = commands[role + '/cache-' + target]
                    check(entry['name'] == name and entry['listed'].count(name) == 1
                        and command['exit_code'] == 0 and command['command'] == [entry['artifact']['executable'], name, '--exact', '--test-threads=1', '--nocapture', '--color', 'never'], role + ': actual public exact invocation differs: ' + target)
                    check(hashlib.sha256(raw).hexdigest() == entry['stdout_sha256'] == command['stdout_sha256'], role + ': actual exact stdout hash differs: ' + target)
                    check(re.findall(r'^running (\d+) tests?$', text, re.M) == ['1']
                        and re.findall(r'^test (.+?) \.\.\. (ok|FAILED|ignored)$', text, re.M) == [(name, 'ok')]
                        and len(re.findall(r'^test result: ok\. 1 passed; 0 failed; 0 ignored;', text, re.M)) == 1, role + ': actual named public exact did not pass once: ' + target)
                    check(entry['artifact'] in builds['cache-oracle-build'] and entry['codegen']['argv'] in actual_argv, role + ': exact artifact/compiler invocation missing from raw records')
                    flags, features = codegen(entry['codegen']['argv'])
                    check(codegen_ok(flags) and features == sorted(protocol['required_actual_features']['nazo-state-server']), role + ': exact actual profile/features differ')
                    oracles.append({'role': role, 'target': target, 'exact': name, 'finished': command['finished'], 'stdout_sha256': hashlib.sha256(raw).hexdigest(),
                        'reported_ELF_sha256': entry['sha256'], 'artifact_executable': entry['artifact']['executable'], 'actual_codegen': flags, 'actual_features': features})
                for kind in ('driver', 'startup'):
                    command = commands[role + '/link-' + kind]
                    flags, _ = codegen(command['command'])
                    check(command['exit_code'] == 0 and codegen_ok(flags), role + ': common driver link profile differs: ' + kind)
                for name, sha in identity['common_driver_sources'].items():
                    check(hashlib.sha256(read('common/' + name)).hexdigest() == sha, role + ': common child driver bytes differ: ' + name)
                for kind in ('server', 'driver', 'startup'):
                    path = evidence.path(role + '/' + kind)
                    wanted = identity['executables'][kind]
                    record = {'role': role, 'kind': kind, 'bytes': path.stat().st_size, 'sha256': file_sha(path)}
                    with path.open('rb') as stream:
                        check(stream.read(4) == b'\x7fELF', role + '/' + kind + ': retained body is not ELF')
                    check(record['bytes'] == wanted['bytes'] and record['sha256'] == wanted['sha256'], role + '/' + kind + ': retained ELF bytes differ')
                    elfs.append(record)
            check(identities['parent']['common_driver_sources'] == identities['candidate']['common_driver_sources'], 'the complete driver sources differ across product arms')
            check(max(datetime.fromisoformat(item['finished']) for item in oracles) <= datetime.fromisoformat(commands['cache-aa-panel']['started']), 'measurement began before both arms completed their actual public gates')
            if 'AB' in panels:
                check(datetime.fromisoformat(commands['cache-aa-analysis']['finished']) <= datetime.fromisoformat(commands['cache-ab-panel']['started']), 'AB started before the actual AA analysis finished')
            metrics.update(raw_public_oracles=oracles, retained_ELFs=elfs)
            metrics['invocations_and_lifecycle'] = audit_cells(evidence, identities, protocol, panels, commands, check, args.output)
            metrics['rlib_bodies_retained'] = sum(1 for path in args.evidence.rglob('*.rlib') if path.is_file())
            metrics['rlib_bodies_rehashed'] = 0
            retained_oracle_paths = set()
            for item in oracles:
                bodies = [path for path in args.evidence.rglob(Path(item['artifact_executable']).name) if path.is_file()]
                item['ELF_body_retained'] = bool(bodies)
                if bodies:
                    check(any(file_sha(path) == item['reported_ELF_sha256'] for path in bodies), 'retained public-oracle ELF differs: ' + item['role'] + '/' + item['target'])
                    retained_oracle_paths.update(str(path) for path in bodies)
            metrics['oracle_ELF_bodies_retained'] = len(retained_oracle_paths)
    except Exception as error:
        findings.append('independent source reader stopped: ' + repr(error))
    receipt = {'schema': 'pr158.independent-cache-source-audit.v1', 'status': 'verified' if not findings else 'failed',
        'started_utc': started, 'finished_utc': datetime.now(timezone.utc).isoformat(), 'checks': checks, 'findings': findings,
        'auditor_sha256': file_sha(Path(__file__)), 'metrics': metrics,
        'runner': {k: os.environ.get(k) for k in ['GITHUB_RUN_ID', 'GITHUB_RUN_ATTEMPT', 'GITHUB_SHA', 'RUNNER_OS', 'RUNNER_ARCH']},
        'scope': 'Original evidence parsing/source and ELF hashing only; no product build, product execution, metric recomputation, or producer validator import.',
        'limits': ['Verified means the recorded result is faithfully checked; an inconclusive AA result does not establish a performance improvement.',
            'Retained server/driver/startup ELF bytes are rehashed. If public-oracle ELF or rlib bodies are absent, their recorded digests are not independent body verification.',
            'Normal acknowledged native-store close/reopen is checked. This is not a crash or power-loss experiment.',
            'The main cache TCP durable cells own and reopen their servers; the older completion study has a different boundary.',
            'Phase clocks, histograms, CPU accounting, frozen plans and AA numeric admission are independently checked by the separate metrics reader.',
            'Original b73 compile-failure evidence remains separate; this audit reads only the corrected frozen 8296 run.']}
    (args.output / 'receipt.json').write_text(json.dumps(receipt, indent=2, sort_keys=True) + '\n')
    lines = ['# Independent cache source and lifecycle audit', '', 'Status: ' + receipt['status'], '',
        f'Checks: {checks}; findings: {len(findings)}.', '', 'Observed producer status: ' + str(metrics.get('observation_status')), '',
        '## Actual invocation and close/reopen counts', '', '```json', json.dumps(metrics.get('invocations_and_lifecycle'), indent=2), '```', '', '## Boundaries', '']
    lines.extend('- ' + value for value in receipt['limits'])
    if findings:
        lines += ['', '## Findings', ''] + ['- ' + value for value in findings]
    (args.output / 'REPORT.md').write_text('\n'.join(lines) + '\n')
    print(json.dumps({'status': receipt['status'], 'checks': checks, 'findings': findings[:15], 'observation_status': metrics.get('observation_status'), 'panels': metrics.get('panels_observed')}))
    return 0 if not findings else 1


def audit_cells(evidence, identities, protocol, panels, commands, check, output):
    results = {}
    with (output / 'cell-bindings.jsonl').open('w') as bindings:
        for comparison in panels:
            folder = 'cache-' + comparison.lower()
            metadata = json.loads(evidence.read(folder + '/metadata.json'))
            peer = 'parent' if comparison == 'AA' else 'candidate'
            check(metadata['protocol'] == protocol and metadata['comparison'] == comparison, comparison + ': actual panel protocol differs')
            check(metadata['identities'] == {'parent': identities['parent'], 'peer': identities[peer]}, comparison + ': panel identities do not bind both original ELF objects')
            check(commands[folder + '-panel']['exit_code'] == 0, comparison + ': actual panel command failed')
            for option, role in [('--parent-identity', 'parent'), ('--peer-identity', peer)]:
                actual = flag(commands[folder + '-panel']['command'], option)
                check(actual.endswith('/' + role + '/identity.json'), comparison + ': actual panel identity argument differs: ' + option)
            counts, cells = Counter(), set()
            for row in evidence.rows(folder + '/runs.jsonl'):
                label = comparison + '/cell-' + format(row['cell'], '04d')
                cell_dir = folder + '/cell-' + format(row['cell'], '04d')
                check(row['cell'] not in cells and row['role'] in ('parent', 'peer'), label + ': duplicate cell or unknown role')
                cells.add(row['cell'])
                check(row['status'] == 'ok' and 'error' not in row and not row.get('timed_out'), label + ': partial cell cannot pass source verification')
                role = 'parent' if comparison == 'AA' or row['role'] == 'parent' else 'candidate'
                wanted = identities[role]['executables']
                result = row['result']
                argv, binding = bind_output(evidence, cell_dir, result, wanted['driver']['path'], check, label)
                check(all(flag(argv, '--' + name) == str(row[name]) for name in ('path', 'mode', 'workload')) and flag(argv, '--label') == row['role'], label + ': command is assigned to another case/role')
                check(flag(argv, '--shards') == '4' and float(flag(argv, '--seconds')) == protocol['seconds_per_cell']
                    and int(flag(argv, '--min-samples')) == protocol['min_samples_per_cell'] and int(flag(argv, '--warmup-samples')) == protocol['warmup_samples'], label + ': actual public driver configuration differs')
                check(result.get('schema') == 'pr158.lua-cache-bench.v1' and all(result[name] == row[name] for name in ('path', 'mode', 'workload'))
                    and result.get('all_replies_verified') is True and result.get('protocol') == 'RESP2' and result.get('resp') == 2, label + ': raw driver result identity/reply verification differs')
                if result['expected_counter'] is not None:
                    check(result['final_value'] == str(result['expected_counter']), label + ': acknowledged final counter differs')
                else:
                    check(result['final_value'] == protocol['ordinary_value'], label + ': acknowledged ordinary GET value differs')
                counts['actual_driver_outputs_bound'] += 1
                binding.update(comparison=comparison, cell=row['cell'], path=row['path'], mode=row['mode'], workload=row['workload'], role=row['role'], frozen_binary_role=role)
                if row['path'] == 'embedded':
                    check(row['server'] is None and row['reopen'] is None and result['pids']['server'] is None
                        and result['native_final_value_verified'] is True and result['connection_info_commands'] == 0, label + ': embedded native ownership/final verification differs')
                    check(result['reopen_verified'] is (row['mode'] != 'memory'), label + ': embedded normal reopen outcome differs')
                    if row['mode'] != 'memory':
                        counts['embedded_durable_reopens_verified'] += 1
                else:
                    raw_server = json.loads(evidence.read(cell_dir + '/server/server.json'))
                    check(raw_server == row['server'] and normal_server(raw_server, wanted['server']['path'])
                        and 'shutdown_error' not in raw_server and not raw_server.get('forced_kill'), label + ': original TCP server did not close normally')
                    check(flag(argv, '--pid') == str(raw_server['pid']) and result['pids']['server'] == raw_server['pid']
                        and result['connection_info_commands'] == 1 and result['native_final_value_verified'] is False and result['reopen_verified'] is False, label + ': TCP driver PID or outer-reopen ownership differs')
                    counts['tcp_server_commands_and_normal_closes_verified'] += 1
                    binding['server_record_sha256'] = file_sha(evidence.path(cell_dir + '/server/server.json'))
                    if row['mode'] == 'memory':
                        check(row['reopen'] is None, label + ': Memory claims durable reopen')
                    else:
                        recovered = row['reopen']
                        reopen_server = json.loads(evidence.read(cell_dir + '/reopen-server/server.json'))
                        check(recovered['verified'] is True and recovered['server'] == reopen_server and normal_server(reopen_server, wanted['server']['path'])
                            and 'shutdown_error' not in reopen_server and not reopen_server.get('forced_kill'), label + ': reopened TCP server did not close normally')
                        reopen_argv, reopened_binding = bind_output(evidence, cell_dir + '/reopen-driver', recovered['result'], wanted['driver']['path'], check, label + '/reopen')
                        raw = recovered['result']
                        expected = result['expected_counter']
                        check(flag(reopen_argv, '--path') == 'tcp' and flag(reopen_argv, '--mode') == row['mode']
                            and flag(reopen_argv, '--workload') == 'cache_reopen' and flag(reopen_argv, '--pid') == str(reopen_server['pid'])
                            and flag(reopen_argv, '--cache-expected-counter') == str(expected), label + ': actual reopen command differs')
                        check(raw.get('schema') == 'pr158.lua-cache-reopen.v1' and raw['mode'] == row['mode'] and raw['path'] == 'tcp'
                            and raw['expected_counter'] == raw['observed_counter'] == expected and raw['public_get_verified'] is True
                            and raw['reply_hex'] == recovered['reply_hex'] == bulk(str(expected).encode()).hex(), label + ': actual recovered GET bytes differ from acknowledged final state')
                        binding['reopen_driver'] = reopened_binding
                        binding['reopen_server_record_sha256'] = file_sha(evidence.path(cell_dir + '/reopen-server/server.json'))
                        counts['tcp_durable_reopens_verified'] += 1
                bindings.write(json.dumps(binding, sort_keys=True, separators=(',', ':')) + '\n')
            check(cells == set(range(protocol['cells_per_panel'])), comparison + ': actual panel cell IDs are incomplete or contain extras')
            results[comparison] = dict(counts)
    results['cell_bindings_sha256'] = file_sha(output / 'cell-bindings.jsonl')
    return results


if __name__ == '__main__':
    raise SystemExit(main())
