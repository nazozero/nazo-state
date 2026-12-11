#!/usr/bin/env python3
"""Independent bounded raw-evidence audit; never builds or executes product ELFs."""
import argparse
from datetime import datetime, timezone
import hashlib
import json
import os
from pathlib import Path
import re
import shlex
import shutil
import subprocess

CANDIDATE = 'c75287c813c0bd89055128c993192cf76de910c5'
TREE = '51d8cd635cafd775f97609b33b158a21bdb2473c'
BASELINE = 'f7ca67585c30881278bb97f2153fb146707bac0a'
SHUTDOWN = 'crates/nazo-state-server/src/shutdown.rs'
RESOURCE = 'crates/nazo-state-server/src/script/work/resource_tests.rs'
STOP = 'script::work::resource_tests::stopped_lifecycle_rejects_first_dispatch_without_starting_a_worker'
RECOVERY = 'script::work::resource_tests::failed_shutdown_save_restores_admission_for_the_first_lua_dispatch'
TESTS = [
    'script::work::resource_tests::default_and_empty_script_administration_leave_owner_resources_uninitialized',
    'script::work::resource_tests::registering_an_unused_source_starts_nothing_and_drop_releases_its_only_lease',
    'script::work::resource_tests::cold_start_failure_returns_resources_then_same_registration_retries_once',
    'script::library::resource_tests::untouched_catalog_observation_and_reset_do_not_create_config_or_random',
    'script::library::resource_tests::existing_config_callbacks_observe_reset_without_replacing_config_or_random',
    'script::library::resource_tests::eval_function_and_flush_share_one_random_sequence_per_runtime',
    STOP, RECOVERY,
    'script::work::tests::panicking_worker_disconnects_before_releasing_its_claim',
    'script::work::tests::failed_claimed_dispatch_releases_waiters_and_permits_without_fake_completions',
    'script::work::tests::failed_dispatch_keeps_reactor_connections_alive',
]
FEATURES = {'cluster', 'default', 'json', 'lua', 'probabilistic', 'replication', 'search', 'sentinel', 'timeseries', 'vector'}
LIBRARIES = {
    'nazo_state': {'fixed-clock', 'json', 'key-watch', 'persistence', 'probabilistic', 'replication', 'search', 'timeseries', 'vector'},
    'omnilua': {'coroutine', 'debug'}, 'lua_stdlib': {'coroutine', 'debug'}, 'nazo_lua_libraries': set(),
}
MARKER = 'D_LUA_STOPPED_COLD_START_FENCE: a stopped runtime accepted its first dispatch'
CHECK = b'        if self.stopped() {\n            return Err(io::ErrorKind::NotConnected.into());\n        }\n'
EXPECTED_OBSERVATIONS = {
    STOP: ('on-demand-stopped-observation', {
        'actual_step_claimed': True, 'shutdown_stopped_before_dispatch': True,
        'closed_record_before_dispatch': True, 'dispatch_rejected': True,
        'spawn_attempts': 0, 'lua_views_entered': 0, 'lua_views_exited': 0,
        'shutdown_views_entered': 1, 'shutdown_views_exited': 1,
        'socket_eof': True, 'permit_returned': True, 'busy_released': True,
        'sender_uninitialized': True, 'completion_empty': True, 'source_dropped': 1, 'waiters_released': True,
    }),
    RECOVERY: ('on-demand-shutdown-failure-observation', {
        'config_accepted': True, 'failure_reply_verified': True,
        'save_target_remained_directory': True, 'temporary_file_removed': True,
        'shutdown_stopped': False, 'shutdown_views_entered': 1, 'shutdown_views_exited': 1,
        'lua_views_entered': 1, 'lua_views_exited': 1, 'spawn_attempts': 1,
        'lua_reply_verified': True, 'socket_eof': True, 'permit_returned': True,
        'busy_released': True, 'source_dropped': 1, 'waiters_released': True,
    }),
}


def sha(path):
    h = hashlib.sha256()
    with path.open('rb') as stream:
        for block in iter(lambda: stream.read(1024 * 1024), b''):
            h.update(block)
    return h.hexdigest()


def codegen(words):
    flags, features = {}, []
    for index, word in enumerate(words):
        setting = words[index + 1] if word == '-C' else word[2:] if word.startswith('-C') else None
        if setting is not None:
            key, _, value = setting.partition('=')
            flags[key] = value
        elif word == '--cfg' and words[index + 1].startswith('feature="'):
            features.append(words[index + 1][9:-1])
    return flags, features


def libtest(text, name, good):
    expected = 'ok' if good else 'FAILED'
    matches = re.findall(r'^test (.+?) \.\.\. (ok|FAILED|ignored)\s*$', text, re.M)
    counts = re.findall(r'^running (\d+) tests?\s*$', text, re.M)
    final = re.findall(r'^test result: (.+)$', text, re.M)
    prefix = 'ok. 1 passed; 0 failed; 0 ignored;' if good else 'FAILED. 0 passed; 1 failed; 0 ignored;'
    return matches == [(name, expected)] and counts == ['1'] and len(final) == 1 and final[0].startswith(prefix)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--evidence', type=Path, required=True)
    parser.add_argument('--repository', type=Path, required=True)
    parser.add_argument('--output', type=Path, required=True)
    parser.add_argument('--candidate', default=CANDIDATE)
    parser.add_argument('--tree', default=TREE)
    parser.add_argument('--provenance', type=Path, required=True)
    args = parser.parse_args()
    evidence, out = args.evidence.resolve(), args.output.resolve()
    out.mkdir(parents=True, exist_ok=True)
    findings, metrics = [], {'candidate': args.candidate, 'tree': args.tree}
    checks = 0
    started = datetime.now(timezone.utc).isoformat()

    def check(condition, label):
        nonlocal checks
        checks += 1
        if not condition:
            findings.append(label)
        return condition

    def read(name):
        path = (evidence / name).resolve()
        if not path.is_relative_to(evidence):
            raise ValueError('artifact path escaped evidence root')
        return path

    def git_bytes(path):
        return subprocess.check_output(['git', 'show', args.candidate + ':' + path],
            cwd=args.repository, stderr=subprocess.DEVNULL)

    try:
        provenance = json.loads(args.provenance.read_text())
        check(args.candidate == CANDIDATE and args.tree == TREE, 'the frozen successful candidate differs')
        check(provenance.get('status') == 'verified' and provenance.get('run_id') == 48827854234
              and provenance.get('artifact_id') == 16548156600
              and provenance.get('head_sha') == CANDIDATE
              and provenance.get('archive_bytes') == 121956212
              and provenance.get('archive_sha256') == 'bf18f0e8935b0bfa19b1223f16fc963e04b2e1848bbccfea9c5464bf914c2515',
              'the original artifact download is not bound to the frozen successful run')
        metrics['artifact_provenance'] = provenance
        ancestor = subprocess.run(['git', 'merge-base', '--is-ancestor', BASELINE, CANDIDATE], cwd=args.repository)
        check(ancestor.returncode == 0, 'the frozen common parent is not an ancestor of the candidate')
        metrics['common_parent'] = BASELINE
        audit_head = subprocess.check_output(['git', 'rev-parse', 'HEAD'], cwd=args.repository, text=True).strip()
        audit_tree = subprocess.check_output(['git', 'rev-parse', 'HEAD^{tree}'], cwd=args.repository, text=True).strip()
        audit_path = Path(__file__).resolve().relative_to(args.repository.resolve()).as_posix()
        audit_blob = subprocess.check_output(['git', 'show', audit_head + ':' + audit_path], cwd=args.repository)
        check(hashlib.sha256(audit_blob).hexdigest() == sha(Path(__file__)), 'executing independent auditor differs from its native Git commit')
        metrics['audit_source'] = {'commit': audit_head, 'tree': audit_tree, 'path': audit_path, 'bytes': len(audit_blob)}
        receipt = json.loads(read('receipt.json').read_text())
        metrics['producer_status'] = receipt.get('status')
        metrics['producer_error'] = receipt.get('error')
        check(receipt.get('status') == 'complete', 'producer did not complete the declared gate')
        check(receipt.get('source_sha') == args.candidate and receipt.get('source_tree') == args.tree, 'candidate SHA/tree differ')
        check(receipt.get('exacts') == TESTS, 'declared exact list differs from the independent eleven-case contract')
        inventory = json.loads(read('evidence-sha256.json').read_text())
        actual_files = {str(path.relative_to(evidence)) for path in evidence.rglob('*') if path.is_file() and path.name != 'evidence-sha256.json'}
        check(set(inventory) == actual_files, 'evidence hash inventory omits or adds a file')
        for name, identity in inventory.items():
            path = read(name)
            check(path.is_file() and path.stat().st_size == identity['bytes'] and sha(path) == identity['sha256'], 'raw evidence hash mismatch: ' + name)
        metrics['verified_evidence_files'] = len(inventory)

        commands = receipt.get('commands', [])
        names = [row['name'] for row in commands]
        check(len(set(names)) == len(names), 'duplicate command name')
        by_name = {row['name']: row for row in commands}
        for row in commands:
            for stream in ('stdout', 'stderr'):
                check(sha(read(row[stream])) == row[stream + '_sha256'], 'command stream hash mismatch: ' + row['name'] + '/' + stream)
            expected_exit = 101 if row['name'] == 'negative-exact' else 0
            check(row.get('exit_code') == expected_exit and row.get('timed_out') is False,
                  'unexpected command failure/timeout: ' + row['name'])
        for name in ('source-clean', 'source-clean-restored'):
            check(name in by_name and read(by_name[name]['stdout']).read_text().strip() == '', 'Git clean evidence absent: ' + name)
        for name in ('source-manifest-before', 'source-manifest-restored', 'source-manifest-after'):
            check(name in by_name and by_name[name]['exit_code'] == 0, 'source manifest check absent: ' + name)
            if name in by_name:
                manifest_check = json.loads(read(by_name[name]['stdout']).read_text())
                check(manifest_check.get('passed') is True and manifest_check.get('failures') == [], 'actual source manifest output did not pass: ' + name)
        check('release: 1.100.0\n' in read('rustc-version.stdout').read_text(), 'rustc version differs')
        check(read('cargo-version.stdout').read_text().startswith('cargo 1.100.0 '), 'cargo version differs')

        compile_errors = {}
        for prefix in ('normal', 'without-stopped-check'):
            path = read(prefix + '-build.stdout')
            if not path.exists():
                continue
            errors = []
            with path.open() as stream:
                for line in stream:
                    if not line.lstrip().startswith('{'):
                        continue
                    row = json.loads(line)
                    diagnostic = row.get('message', {}) if row.get('reason') == 'compiler-message' else {}
                    if diagnostic.get('level') == 'error':
                        errors.append({'code': (diagnostic.get('code') or {}).get('code'),
                            'message': diagnostic.get('message'),
                            'primary_spans': [{'file': span.get('file_name'), 'line': span.get('line_start'),
                                'label': span.get('label')} for span in diagnostic.get('spans', []) if span.get('is_primary')]})
            compile_errors[prefix] = errors
        metrics['actual_compiler_errors'] = compile_errors
        metrics['actual_positive_commands'] = len([row for row in commands if re.fullmatch(r'positive-\d+', row['name'])])
        metrics['actual_negative_commands'] = len([row for row in commands if row['name'] == 'negative-exact'])
        (out / 'compiler-diagnostics.json').write_text(json.dumps(compile_errors, indent=2, sort_keys=True) + '\n')
        if 'normal_binary' not in receipt:
            raise ValueError('actual product compilation did not produce a normal test ELF; no unexecuted gates count as passed')

        builds = {}
        for prefix, field in [('normal', 'normal_binary'), ('without-stopped-check', 'negative_binary')]:
            if field not in receipt:
                check(False, 'actual retained binary missing: ' + prefix)
                continue
            artifact_rows, terminal = [], []
            last = None
            malformed = []
            json_count = verbose_count = 0
            with read(prefix + '-build.stdout').open() as stream:
                for index, line in enumerate(stream, 1):
                    line = line.rstrip('\r\n')
                    if line.lstrip().startswith('{'):
                        row = json.loads(line)
                        json_count += 1
                        last = row
                        if row.get('reason') == 'compiler-artifact':
                            artifact_rows.append(row)
                        if row.get('reason') == 'build-finished':
                            terminal.append(row)
                    elif re.fullmatch(r'\[[A-Za-z0-9_-]+ v?[0-9][^\]\r\n]*\](?: .*)?', line):
                        verbose_count += 1
                    elif line.strip():
                        malformed.append(index)
            check(not malformed, 'unrecognized raw Cargo stdout lines: ' + prefix)
            check(len(terminal) == 1 and terminal[0].get('success') is True and last is terminal[0], 'nonterminal or unsuccessful build: ' + prefix)
            units = [row for row in artifact_rows if row['target']['name'] == 'nazo_state_server'
                and row['target']['kind'] == ['lib'] and row['profile']['test'] and row.get('executable')]
            check(len(units) == 1, 'actual unit-test executable is ambiguous: ' + prefix)
            unit = units[0]
            check(set(unit['features']) == FEATURES and len(unit['features']) == len(FEATURES), 'server feature closure differs: ' + prefix)
            for row in [unit] + [row for row in artifact_rows if row['target']['name'] in LIBRARIES and row['target']['kind'] == ['lib']]:
                profile = row['profile']
                check(str(profile['opt_level']) == '3' and profile['debuginfo'] == 1
                      and profile['debug_assertions'] is False and profile['overflow_checks'] is False,
                      'actual profile differs: ' + prefix + '/' + row['target']['name'])
            libraries = {}
            for package, features in LIBRARIES.items():
                rows = [row for row in artifact_rows if row['target']['name'] == package and row['target']['kind'] == ['lib']]
                check(len(rows) == 1 and set(rows[0]['features']) == features, 'runtime features differ: ' + prefix + '/' + package)
                libraries[package] = rows[0]
            compiler = []
            runtime_commands = {package: [] for package in LIBRARIES}
            with read(prefix + '-build.stderr').open() as stream:
                for line in stream:
                    if 'Running `' in line and '--crate-name ' in line:
                        words = shlex.split(line.split('Running `', 1)[1].rsplit('`', 1)[0])
                        crate = words[words.index('--crate-name') + 1]
                        if crate == 'nazo_state_server' and '--test' in words:
                            compiler.append(words)
                        if crate in runtime_commands:
                            runtime_commands[crate].append(words)
            check(len(compiler) == 1, 'actual test rustc invocation absent/duplicate: ' + prefix)
            words = compiler[0]
            flags, features = codegen(words)
            check(all(flags.get(key) == value for key, value in {'opt-level': '3', 'lto': 'thin', 'codegen-units': '1', 'debuginfo': '1'}.items()), 'actual native codegen differs: ' + prefix)
            check(set(features) == FEATURES and len(features) == len(FEATURES), 'actual rustc cfg closure differs: ' + prefix)
            check(words == json.loads(read(prefix + '-rustc-command.json').read_text()), 'retained rustc argv differs: ' + prefix)
            binary = receipt[field]
            check(binary['artifact'] == unit, 'reported test artifact differs from raw Cargo: ' + prefix)
            executable = read(binary['path'])
            with executable.open('rb') as stream:
                check(stream.read(4) == b'\x7fELF', 'retained file is not ELF: ' + prefix)
            check(executable.stat().st_size == binary['bytes'] and sha(executable) == binary['sha256'], 'retained ELF identity differs: ' + prefix)
            listed = [line[:-6] for line in read(prefix + '-list.stdout').read_text().splitlines() if line.endswith(': test')]
            check(all(listed.count(name) == 1 for name in TESTS), 'eleven exacts not listed in retained ELF: ' + prefix)
            list_command = by_name[prefix + '-list']['argv']
            check(list_command[1:] == ['--list'] and Path(list_command[0]).name == binary['path'], 'list command is not bound to the retained ELF: ' + prefix)
            runtime_codegen = {}
            for package, actual_commands in runtime_commands.items():
                if prefix == 'normal':
                    check(len(actual_commands) == 1, 'normal runtime rustc command is absent or duplicated: ' + package)
                    actual_flags, actual_features = codegen(actual_commands[0])
                    check(all(actual_flags.get(k) == v for k, v in {'opt-level': '3', 'codegen-units': '1', 'debuginfo': '1'}.items())
                          and ('linker-plugin-lto' in actual_flags or actual_flags.get('lto') == 'thin')
                          and actual_flags.get('embed-bitcode') != 'no', 'actual native runtime codegen differs: ' + package)
                    check(set(actual_features) == LIBRARIES[package], 'actual runtime rustc feature cfg differs: ' + package)
                    runtime_codegen[package] = actual_flags
                else:
                    check(actual_commands == [], 'the one-file negative recompiled an unchanged runtime library: ' + package)
            builds[prefix] = {'sha256': binary['sha256'], 'bytes': binary['bytes'], 'raw_JSON_messages': json_count,
                'verbose_build_script_lines': verbose_count, 'actual_codegen': flags, 'libraries': libraries,
                'runtime_codegen': runtime_codegen, 'invocation_path': list_command[0]}
        metrics['builds'] = {key: {k: v for k, v in row.items() if k != 'libraries'} for key, row in builds.items()}
        if len(builds) == 2:
            check(builds['normal']['sha256'] != builds['without-stopped-check']['sha256'], 'normal and negative ELF bytes are identical')
            for package in LIBRARIES:
                a, b = (builds[key]['libraries'][package] for key in ('normal', 'without-stopped-check'))
                check(b.get('fresh') is True, 'unchanged runtime library was unexpectedly rebuilt: ' + package)
                check(all(a[k] == b[k] for k in ('package_id', 'features', 'profile', 'filenames')), 'raw Cargo runtime identity differs: ' + package)
            metrics['rlib_limit'] = 'Raw rlibs are not in this artifact. Their producer SHA values are recorded, while Cargo fresh reuse/path/features/profile are independently verified; rlib bytes are not independently rehashed.'

        inputs = json.loads(read('source-inputs.json').read_text())
        metrics['recorded_source_inputs'] = len(inputs)
        git_tree = subprocess.check_output(['git', 'rev-parse', args.candidate + '^{tree}'], cwd=args.repository, text=True).strip()
        check(git_tree == args.tree, 'native Git object tree differs')
        verified_inputs = 0
        with (out / 'git-source-hash.stderr').open('wb') as stderr:
            process = subprocess.Popen(['git', 'cat-file', '--batch'], cwd=args.repository, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=stderr)
            try:
                for path, identity in inputs.items():
                    process.stdin.write((args.candidate + ':' + path + '\n').encode())
                    process.stdin.flush()
                    header = process.stdout.readline().decode().strip().split()
                    if len(header) != 3 or header[1] != 'blob':
                        raise ValueError('native Git blob missing: ' + path)
                    length = int(header[2])
                    remaining, h = length, hashlib.sha256()
                    while remaining:
                        block = process.stdout.read(min(1024 * 1024, remaining))
                        if not block:
                            raise ValueError('truncated native Git blob: ' + path)
                        remaining -= len(block)
                        h.update(block)
                    if process.stdout.read(1) != b'\n':
                        raise ValueError('invalid native Git object delimiter')
                    check(length == identity['bytes'] and h.hexdigest() == identity['sha256'], 'compiled source hash differs from immutable Git: ' + path)
                    verified_inputs += 1
            finally:
                process.stdin.close()
                process.wait(timeout=30)
        metrics['native_Git_verified_inputs'] = verified_inputs

        shutdown = git_bytes(SHUTDOWN)
        check(shutdown.count(CHECK) == 1, 'frozen shutdown STOPPED check is not unique')
        negative = shutdown.replace(CHECK, b'', 1)
        negative_identity = receipt.get('negative_source', {})
        check(negative_identity.get('path') == SHUTDOWN, 'negative touched an unexpected product path')
        check(negative_identity.get('normal') == inputs[SHUTDOWN], 'negative baseline differs from the compiled source snapshot')
        check(negative_identity.get('negative', {}).get('sha256') == hashlib.sha256(negative).hexdigest()
              and negative_identity.get('negative', {}).get('bytes') == len(negative), 'negative source reconstruction differs')
        diff = read('negative-diff.stdout').read_text().splitlines()
        removed = [line[1:] for line in diff if line.startswith('-') and not line.startswith('---')]
        added = [line[1:] for line in diff if line.startswith('+') and not line.startswith('+++')]
        check(removed == CHECK.decode().splitlines() and not added, 'raw negative diff is not the exact 98-byte permission-check deletion')
        check(read('negative-diff-names.stdout').read_text().splitlines() == [SHUTDOWN], 'negative Git path set differs')
        check(all(receipt.get(key) is True for key in ('restored_inputs_match', 'final_inputs_match', 'shutdown_source_restored')), 'producer source restoration did not complete')
        check(receipt.get('source_inputs_match_after_normal_build') is True, 'normal compilation modified a source input')
        metrics['negative_source'] = {'path': SHUTDOWN, 'removed_bytes': len(CHECK), 'normal_sha256': hashlib.sha256(shutdown).hexdigest(), 'negative_sha256': hashlib.sha256(negative).hexdigest()}
        text = git_bytes(RESOURCE).decode()
        assertion = re.search(r'    assert!\(\n\s+dispatched\.is_err\(\),\n\s+"' + re.escape(MARKER) + r'"\n    \);', text)
        check(assertion is not None, 'frozen exact assertion shape changed')
        assertion_lines = set(range(text.count('\n', 0, assertion.start()) + 1, text.count('\n', 0, assertion.end()) + 2))

        negative_row = by_name.get('negative-exact')
        check(negative_row is not None, 'negative exact was not executed')
        if negative_row:
            check(negative_row['argv'] == [builds['without-stopped-check']['invocation_path'], STOP, '--exact', '--test-threads=1', '--show-output'], 'negative invocation is not bound to the retained negative ELF')
            stdout = read(negative_row['stdout']).read_text()
            stderr = read(negative_row['stderr']).read_text()
            transcript = stdout + '\n' + stderr
            check(libtest(stdout, STOP, False), 'negative did not execute exactly one named failure')
            check(transcript.count(MARKER) == 1, 'negative lacks the unique stopped fence marker')
            panics = re.findall(r"thread '([^']+)'(?: \(\d+\))? panicked at ([^\n]+):(\d+):(\d+):", transcript)
            check(len(panics) == 1 and panics[0][0] == STOP and panics[0][1].endswith(RESOURCE)
                  and int(panics[0][2]) in assertion_lines, 'negative panic differs from the frozen dispatch assertion')
            metrics['negative_panic'] = panics

        observations, passed = {}, []
        positive_commands = [row for row in commands if re.fullmatch(r'positive-\d+', row['name'])]
        check(len(positive_commands) == len(TESTS), 'actual positive command count is not eleven')
        if 'negative-exact' in names and 'source-manifest-restored' in names and positive_commands:
            check(names.index('negative-exact') < names.index('source-manifest-restored') < names.index(positive_commands[0]['name']), 'negative, restoration, positive execution order differs')
        for index, test in enumerate(TESTS):
            row = by_name.get('positive-' + str(index))
            if not check(row is not None, 'normal exact never invoked: ' + test):
                continue
            check(row['argv'][1:] == [test, '--exact', '--test-threads=1', '--show-output']
                  and row['argv'][0] == builds['normal']['invocation_path'], 'normal invocation reused the wrong ELF or exact: ' + test)
            stdout = read(row['stdout']).read_text()
            if check(libtest(stdout, test, True), 'normal exact did not pass once: ' + test):
                passed.append(test)
            if test in EXPECTED_OBSERVATIONS:
                prefix, expected = EXPECTED_OBSERVATIONS[test]
                values = re.findall('^' + re.escape(prefix) + r' (.+)$', stdout, re.M)
                if check(len(values) == 1, 'typed resource observation missing or duplicated: ' + test):
                    observed = json.loads(values[0])
                    check(observed == expected and all(type(observed[k]) is type(v) for k, v in expected.items()), 'resource observation differs: ' + test)
                    observations[test] = observed
        metrics['passed_exacts'] = passed
        metrics['actual_observations'] = observations
    except Exception as error:
        findings.append('audit could not complete: ' + repr(error))

    report = {'schema': 'pr158.independent-on-demand-resource-audit.v1', 'status': 'verified' if not findings else 'incomplete_or_failed',
        'started_utc': started, 'audited_utc': datetime.now(timezone.utc).isoformat(), 'scope': 'Independent parsing and source/ELF hashing only; no ELF execution, product build, or imported producer validator.',
        'audit_runner': {key: os.environ.get(key) for key in ['GITHUB_RUN_ID', 'GITHUB_RUN_ATTEMPT', 'GITHUB_SHA', 'RUNNER_OS', 'RUNNER_ARCH']},
        'artifact_provenance_sha256': sha(args.provenance),
        'producer_receipt_sha256': sha(evidence / 'receipt.json'),
        'evidence_inventory_sha256': sha(evidence / 'evidence-sha256.json'),
        'auditor_sha256': sha(Path(__file__).resolve()),
        'checks': checks, 'findings': findings, 'metrics': metrics}
    (out / 'receipt.json').write_text(json.dumps(report, indent=2, sort_keys=True) + '\n')
    shutil.copy2(evidence / 'receipt.json', out / 'producer-receipt.json')
    shutil.copy2(args.provenance, out / 'artifact-provenance.json')
    lines = ['# Independent on-demand resource evidence audit', '', '**Status: ' + report['status'] + '**', '',
             'Candidate: `' + args.candidate + '`; tree: `' + args.tree + '`.', '',
             f'Checks performed: {checks}; findings: {len(findings)}.', '',
             'This audit reads raw evidence and native Git objects. It does not run the product or either retained ELF.', '']
    if findings:
        lines += ['## Findings', ''] + ['- ' + message for message in findings]
        lines += ['', 'Actual positive commands: ' + str(metrics.get('actual_positive_commands', 0))
                  + '; actual negative commands: ' + str(metrics.get('actual_negative_commands', 0)) + '.', '']
        for stage, errors in metrics.get('actual_compiler_errors', {}).items():
            for error in errors:
                lines += ['- Compiler ' + stage + ': `' + str(error['code']) + '` — ' + str(error['message']) + '.']
    else:
        lines += ['## Observed scope', '', '- Eleven named normal exacts passed once each.',
            '- One same-source negative reached the unique stopped-dispatch assertion; only the 98-byte STOPPED permission check was removed.',
            '- Both actual Linux test ELFs and native O3/ThinLTO/debug1/CGU1 compiler identities were retained and independently checked.',
            '- All recorded production/test input byte hashes matched the immutable native Git tree.',
            '- Normal source restoration preceded execution of the preserved normal ELF.',
            '- The stopped-before-dispatch and real failed-SAVE recovery observations matched the independently stated resource contracts.']
    lines += ['', '## Boundaries', '',
        '- No throughput, latency, or memory improvement is established by these correctness tests.',
        '- The check/spawn shared-mutex order is a source argument. The test does not observe every concurrent shutdown interleaving.',
        '- Raw runtime rlibs are not retained by this artifact; their producer hashes are not relabeled as independently recomputed bytes. Cargo identity and fresh reuse are checked separately.', '']
    (out / 'REPORT.md').write_text('\n'.join(lines))
    print(json.dumps({'status': report['status'], 'checks': checks, 'findings': findings[:8],
        'passed_exacts': len(metrics.get('passed_exacts', [])), 'native_Git_verified_inputs': metrics.get('native_Git_verified_inputs')}))
    return 0 if not findings else 1


if __name__ == '__main__':
    raise SystemExit(main())
