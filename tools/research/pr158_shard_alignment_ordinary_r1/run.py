#!/usr/bin/env python3
"""Ordinary shard-alignment gates with separate fresh targets and a layout-first pair.

The outer process owns one bounded child process group through unchanged owned.py.
The child starts no sessions/groups. It records actual commands, source identity,
Cargo producer freshness, exact libtest names/results and a lossless ELF archive.
Only normal state transitions are selected. No performance or complete service acceptance.
"""
import argparse
import gzip
import hashlib
import json
import os
from pathlib import Path
import re
import shlex
import shutil
import subprocess
import sys
import time

import cargo_messages
import owned

HERE = Path(__file__).resolve().parent
FROZEN = json.loads((HERE / 'frozen.json').read_text())


def require(value, message):
    if not value:
        raise ValueError(message)


def pin(path):
    with Path(path).open('rb') as source:
        return {'bytes': Path(path).stat().st_size,
                'sha256': hashlib.file_digest(source, 'sha256').hexdigest()}


def libtest_results(text):
    results = re.findall(r'^test ([^\s]+) \.\.\. (ok|FAILED|ignored)(?:[^\n]*)$', text, re.M)
    summaries = re.findall(r'^test result: (ok|FAILED)\. (\d+) passed; (\d+) failed; (\d+) ignored; (\d+) measured; (\d+) filtered out;', text, re.M)
    require(len(summaries) == 1, 'missing/ambiguous actual libtest summary')
    state, *counts = summaries[0]
    return results, dict(zip(['passed', 'failed', 'ignored', 'measured', 'filtered'], map(int, counts)), state=state)


def prepare_cell(args, role):
    config = args.config
    cell_name = role + '-' + config
    source_spec, contract = FROZEN['roles'][role], FROZEN['configs'][config]
    repo = getattr(args, role + '_repo')
    target, out = args.target / role, args.output / role
    out.mkdir()
    state = {'schema': 'pr158-shard-alignment-ordinary-cell/v1', 'cell': cell_name, 'role': role,
             'config': config, 'complete': False, 'failure': None, 'commands': [],
             'source': str(repo), 'target': str(target), 'target_created': False,
             'performance_executions': 0, 'normal_profile_build': False,
             'frozen': pin(HERE / 'frozen.json'), 'helper': pin(Path(__file__)),
             'owned_helper': pin(HERE / 'owned.py'), 'tests': [], 'host_affinity': sorted(os.sched_getaffinity(0))}
    def save():
        owned.save(out / 'cell.json', state)
    def run(name, argv):
        stdout_path, stderr_path = out / (name + '.stdout.log'), out / (name + '.stderr.log')
        row = {'name': name, 'argv': [str(a) for a in argv], 'cwd': str(repo), 'started_unix': time.time(),
               'exit_code': None, 'waited': False, 'new_session': False}
        state['commands'].append(row)
        save()
        print(json.dumps({'cell': cell_name, 'stage': name, 'started': True}), flush=True)
        # No per-stage detached groups: the unchanged outer supervisor enforces
        # the total deadline and signals this entire unreaped owned group.
        with stdout_path.open('xb') as stdout, stderr_path.open('xb') as stderr:
            process = subprocess.Popen(row['argv'], cwd=repo, env=env, stdout=stdout, stderr=stderr)
            row['pid'] = process.pid
            save()
            row['exit_code'] = process.wait()
            row['waited'] = True
        row['ended_unix'] = time.time()
        row['stdout'], row['stderr'] = pin(stdout_path), pin(stderr_path)
        save()
        require(row['exit_code'] == 0, (name, row['exit_code'], 'zero exit required'))
        return stdout_path.read_text(), row
    def source_snapshot(label):
        head, _ = run(label + '-head', ['git', 'rev-parse', 'HEAD'])
        require(head.strip() == source_spec['checkout_head'], 'immutable base HEAD changed')
        tree, _ = run(label + '-tree', ['git', 'write-tree'])
        require(tree.strip() == source_spec['index_tree'], 'source index tree mismatch')
        dirty, _ = run(label + '-unstaged', ['git', 'diff', '--name-only'])
        extra, _ = run(label + '-untracked', ['git', 'ls-files', '--others', '--exclude-standard'])
        require(not dirty and not extra, 'unexpected source file after fixed patches')
        names, _ = run(label + '-changed', ['git', 'diff', '--cached', '--name-only', FROZEN['base']])
        require(sorted(names.splitlines()) == sorted(source_spec['changed_files']), 'unexpected staged changes')
        files = {}
        for name, expected in source_spec['changed_files'].items():
            actual = pin(repo / name)
            body = (repo / name).read_bytes()
            actual['git_blob'] = hashlib.sha1(b'blob ' + str(len(body)).encode() + b'\0' + body).hexdigest()
            require(actual == {k: expected[k] for k in actual}, ('source file mismatch', name))
            files[name] = actual
        manifest, _ = run(label + '-manifest', [sys.executable, 'tools/source_manifest.py', 'check'])
        checked = json.loads(manifest)
        require(checked['passed'] and checked['files'] == source_spec['manifest_files'] and not checked['failures'], 'whole source manifest mismatch')
        return {'head': head.strip(), 'index_tree': tree.strip(), 'files': files, 'whole_manifest': checked,
                'root_lock': pin(repo / 'Cargo.lock'), 'root_manifest': pin(repo / 'Cargo.toml')}

    env = os.environ.copy()
    removed = []
    for name in list(env):
        if name.startswith(('CARGO_PROFILE_', 'CARGO_TARGET_', 'CARGO_BUILD_')) or name in {
            'RUSTFLAGS', 'CARGO_ENCODED_RUSTFLAGS', 'RUSTC_WRAPPER', 'RUSTC_WORKSPACE_WRAPPER',
            'RUSTC', 'RUSTDOC', 'CARGO', 'RUSTUP_TOOLCHAIN', 'LD_PRELOAD', 'RUST_TEST_THREADS', 'GITHUB_OUTPUT',
        }:
            removed.append(name)
            del env[name]
    settings = {'CARGO_TARGET_DIR': str(target), 'CARGO_INCREMENTAL': '0', 'CARGO_BUILD_JOBS': '1',
                'CARGO_PROFILE_DEV_DEBUG': '0', 'CARGO_PROFILE_TEST_DEBUG': '0',
                'CARGO_PROFILE_DEV_DEBUG_ASSERTIONS': 'true', 'CARGO_PROFILE_TEST_DEBUG_ASSERTIONS': 'true',
                'CARGO_PROFILE_DEV_OVERFLOW_CHECKS': 'true', 'CARGO_PROFILE_TEST_OVERFLOW_CHECKS': 'true',
                'CARGO_TERM_COLOR': 'never', 'RUST_BACKTRACE': '1', 'RUSTC_WRAPPER': '', 'RUSTC_WORKSPACE_WRAPPER': ''}
    env.update(settings)
    state['environment'] = {'set': settings, 'removed_names': sorted(removed)}
    save()
    prepared = False
    try:
        require(not target.exists(), 'target must not preexist; no shared target cache')
        target.mkdir(parents=True)
        state['target_created'] = True
        state['target_was_absent'] = True
        owned.save(target / 'pr158-owned-target.json', {'cell': cell_name, 'frozen_sha256': state['frozen']['sha256']})
        for name, expected in FROZEN['frozen_files'].items():
            require(pin(HERE / name) == expected, ('helper input mismatch', name))
        initial_head, _ = run('initial-head', ['git', 'rev-parse', 'HEAD'])
        initial_tree, _ = run('initial-tree', ['git', 'rev-parse', 'HEAD^{tree}'])
        initial_status, _ = run('initial-status', ['git', 'status', '--porcelain=v1', '--untracked-files=all'])
        require(initial_head.strip() == source_spec['checkout_head'] and initial_tree.strip() == source_spec['checkout_tree'] and not initial_status, 'source checkout must be the exact clean immutable base')
        parent, _ = run('initial-parent', ['git', 'show', '-s', '--format=%P', 'HEAD'])
        require(parent.strip() == FROZEN['base_parent'], 'immutable base parent mismatch')
        require(pin(repo / FROZEN['manifest_path']) == source_spec['checkout_manifest'], 'committed manifest body mismatch')
        initial_manifest, _ = run('initial-manifest', [sys.executable, 'tools/source_manifest.py', 'check'])
        require(json.loads(initial_manifest)['passed'], 'base manifest is not valid')
        manifest = json.loads((repo / FROZEN['manifest_path']).read_text())
        for number, patch in enumerate(source_spec['patches']):
            run(f'patch-{number:02d}-check', ['git', 'apply', '--index', '--check', str(HERE / patch)])
            run(f'patch-{number:02d}-apply', ['git', 'apply', '--index', str(HERE / patch)])
        for name, expected in source_spec['changed_files'].items():
            if name != FROZEN['manifest_path']:
                require(pin(repo / name) == {k: expected[k] for k in ('bytes', 'sha256')}, ('patched source mismatch', name))
                manifest['files'][name] = {k: expected[k] for k in ('bytes', 'sha256')}
        (repo / FROZEN['manifest_path']).write_text(json.dumps(manifest, indent=2, sort_keys=True) + '\n')
        run('manifest-stage', ['git', 'add', '--', FROZEN['manifest_path']])
        run('source-diff', ['git', 'diff', '--cached', '--binary', '--full-index', '--no-color', '--no-ext-diff', '--no-textconv', FROZEN['base']])
        state['source_before'] = source_snapshot('source-before')
        prepared = True
        save()
        version, _ = run('rust-version', ['rustc', '+' + FROZEN['toolchain'], '-Vv'])
        require(re.search(r'^release: ' + re.escape(FROZEN['toolchain']) + r'$', version, re.M), 'unexpected rustc release')
        require(re.search(r'^host: ' + re.escape(FROZEN['host']) + r'$', version, re.M), 'unexpected rustc host')
        cargo_version, _ = run('cargo-version', ['cargo', '+' + FROZEN['toolchain'], '-Vv'])
        require(re.search(r'^release: ' + re.escape(FROZEN['toolchain']) + r'$', cargo_version, re.M), 'unexpected cargo release')
        require(re.search(r'^host: ' + re.escape(FROZEN['host']) + r'$', cargo_version, re.M), 'unexpected cargo host')
        run('fetch', ['cargo', '+' + FROZEN['toolchain'], 'fetch', '--locked', '--target', FROZEN['host'], '--manifest-path', str(repo / 'Cargo.toml')])
        feature_args = ['--no-default-features', '--features', ','.join(contract['requested_features'])]
        metadata, _ = run('metadata', ['cargo', '+' + FROZEN['toolchain'], 'metadata', '--locked', '--offline', '--format-version', '1',
                                     '--no-deps', '--filter-platform', FROZEN['host'], '--manifest-path', str(repo / 'Cargo.toml'), *feature_args])
        graph = json.loads(metadata)
        state['local_source_manifests'] = {p['id']: pin(Path(p['manifest_path'])) for p in graph['packages'] if p['source'] is None}
        # --no-deps metadata is source inventory only. The actual selected
        # dependency/feature/profile contract below is from compiler artifacts.
        state['metadata_scope'] = 'No-deps workspace inventory; actual selected producers verified from fresh locked Cargo output.'
        build_stdout, _ = run('build', ['cargo', '+' + FROZEN['toolchain'], 'test', '--locked', '--offline', '-p', 'nazo-state', '--lib',
                                      *feature_args, '--no-run', '--message-format=json', '-vv'])
        messages, annotations = cargo_messages.parse_cargo_output(build_stdout)
        owned.save(out / 'cargo-records.json', messages)
        owned.save(out / 'build-script-output.json', annotations)
        require(any(m.get('reason') == 'build-finished' and m.get('success') is True for m in messages), 'no successful Cargo build-finished')
        artifacts = [m for m in messages if m.get('reason') == 'compiler-artifact']
        require(artifacts and all(m['fresh'] is False for m in artifacts), 'fresh target produced stale/reused Cargo artifacts')
        primary = [m for m in artifacts if m['target']['name'] == 'nazo_state' and m.get('executable') and m['profile']['test']]
        require(len(primary) == 1, 'ambiguous root libtest producer')
        primary = primary[0]
        require(primary['features'] == sorted(contract['expected_features']), ('actual root feature mismatch', primary['features']))
        require(primary['profile']['opt_level'] == '0' and primary['profile']['debuginfo'] == 0 and primary['profile']['debug_assertions']
                and primary['profile']['overflow_checks'], 'not the declared O0 checked semantic profile')
        state['artifact'] = primary
        state['all_compiler_artifacts_fresh'] = True
        state['compiler_artifact_count'] = len(artifacts)
        local = [m for m in artifacts if Path(m['target']['src_path']).is_relative_to(repo)]
        require(local and all(m['fresh'] is False for m in local), 'no actual fresh first-party producer')
        require(all(Path(m['target']['src_path']).is_relative_to(repo) for m in artifacts if m['package_id'].startswith('path+')), 'unfrozen local producer outside source')
        state['first_party_artifacts'] = local
        state['first_party_artifact_bodies'] = [{'package': m['package_id'], 'kind': m['target']['kind'],
             'files': {Path(name).name: pin(Path(name)) for name in m['filenames']}} for m in local]
        state['dependency_contract'] = sorted([
            {'package': m['package_id'].replace(str(repo), '${SOURCE}'), 'target': m['target']['name'],
             'kind': m['target']['kind'], 'crate_types': m['target']['crate_types'],
             'features': m['features'], 'profile': m['profile']}
            for m in artifacts if m is not primary], key=lambda m: (m['package'], m['target'], m['kind']))
        rustc = []
        for line in (out / 'build.stderr.log').read_text().splitlines():
            if 'Running `' not in line or '--crate-name ' not in line:
                continue
            command_text = line.split('Running `', 1)[1].removesuffix('`')
            if not re.search(r'(?<!\S)--crate-name\s+nazo_state(?=\s|$)', command_text):
                continue
            tokens = shlex.split(command_text)
            name = tokens[tokens.index('--crate-name') + 1]
            if name != 'nazo_state':
                continue
            features = sorted(tokens[i+1][9:-1] for i, token in enumerate(tokens[:-1]) if token == '--cfg' and tokens[i+1].startswith('feature="') and tokens[i+1].endswith('"'))
            codes = [tokens[i+1] for i, token in enumerate(tokens[:-1]) if token == '-C']
            rustc.append({'raw': line, 'argv_tokens': tokens, 'features': features, 'codegen': codes, 'test': '--test' in tokens})
        actual_test = [r for r in rustc if r['test']]
        require(len(actual_test) == 1 and actual_test[0]['features'] == sorted(contract['expected_features']), 'actual fresh rustc feature invocation mismatch')
        for option in actual_test[0]['codegen']:
            require(not option.startswith('opt-level=') or option == 'opt-level=0', 'non-O0 rustc command')
            require(option not in ('debug-assertions=off', 'overflow-checks=off'), 'disabled checks')
        state['actual_core_rustc'] = rustc
        executable = Path(primary['executable'])
        require(executable.is_relative_to(target) and executable.is_file(), 'executable outside owned target')
        with executable.open('rb') as raw:
            require(raw.read(4) == b'\x7fELF', 'not an actual ELF')
        state['elf'] = {'path': str(executable), **pin(executable)}
        # Retain the actual successful build even if a following test fails.
        archive = out / 'test.elf.gz'
        with executable.open('rb') as incoming, archive.open('xb') as output:
            with gzip.GzipFile(filename='', mode='wb', fileobj=output, compresslevel=1, mtime=0) as compressed:
                shutil.copyfileobj(incoming, compressed, length=1024*1024)
        h, size = hashlib.sha256(), 0
        with gzip.open(archive, 'rb') as incoming:
            while chunk := incoming.read(1024*1024):
                h.update(chunk)
                size += len(chunk)
        require({'bytes': size, 'sha256': h.hexdigest()} == {k: state['elf'][k] for k in ('bytes', 'sha256')}, 'ELF gzip roundtrip differs')
        state['elf_archive'] = {'file': archive.name, **pin(archive), 'roundtrip_verified': True}
        save()
        listed_text, _ = run('list', [str(executable), '--list'])
        listed = sorted(line[:-6] for line in listed_text.splitlines() if line.endswith(': test'))
        require(len(listed) == len(set(listed)) and listed, 'invalid libtest inventory')
        state['listed_names'] = listed
        require(set(contract['required_exact']) <= set(listed), 'required ordinary test missing')
        context = {'state': state, 'save': save, 'run': run, 'snapshot': source_snapshot,
                   'out': out, 'executable': executable, 'contract': contract}
        layout = run_tests(context, 'test-layout', FROZEN['layout_tests'])
        for prefix, field in [('SHARD_LAYOUT', 'shard_layout'), ('ACCOUNTING_LAYOUT', 'accounting_layout')]:
            observed = re.findall(r'^' + prefix + r' (\{[^\n]+\})$', layout, re.M)
            require(len(observed) == 1, 'missing or ambiguous actual ' + prefix)
            state[field] = json.loads(observed[0])
        observed, accounting = state['shard_layout'], state['accounting_layout']
        require(sorted(observed) == sorted(FROZEN['layout_fields']), 'unexpected shard layout fields')
        require(all(type(observed[key]) is int and observed[key] > 0 for key in FROZEN['layout_size_fields']), 'invalid absolute size/alignment')
        require(all(type(observed[key]) is int and observed[key] >= 0 for key in FROZEN['layout_offset_fields']), 'invalid field offset')
        require(all(type(observed[key]) is bool and observed[key] == value for key, value in contract['layout_flags'].items()), 'layout capability flags differ')
        require(all(observed[key] == value for key, value in FROZEN['fixed_owner_alignment'].items()), 'owner alignment changed')
        require(sorted(accounting) == sorted(FROZEN['accounting_fields'])
                and all(type(value) is int and value > 0 for value in accounting.values()), 'invalid original accounting layout')
        require(all(observed[key] == accounting[key] for key in FROZEN['shared_layout_fields']), 'layout records disagree')
        require(observed['four_shards_owned'] == observed['one_shard_owned'] + 3 * observed['shard']
                and accounting['many_shards_owned'] == observed['one_shard_owned'] + 1023 * observed['shard'], 'owned base does not follow actual shard stride')
        state['source_after_layout'] = source_snapshot('layout-source')
        require(state['source_after_layout'] == state['source_before'], 'source changed before layout comparison')
        state['phase'] = 'layout-ready'
        return context
    except BaseException as error:
        state['failure'] = {'type': type(error).__name__, 'message': str(error)}
        if prepared:
            try:
                state['source_after_failure'] = source_snapshot('failure-source')
            except BaseException as source_error:
                state['source_failure'] = repr(source_error)
        raise
    finally:
        save()


def run_tests(context, stage, names):
    state, run, save = [context[key] for key in ('state', 'run', 'save')]
    text, command = run(stage, [str(context['executable']), *names, '--exact', '--test-threads=1', '--show-output'])
    parsed, summary = libtest_results(text)
    require(sorted(parsed) == sorted((name, 'ok') for name in names), 'actual ordinary test names/status mismatch')
    require(summary['state'] == 'ok' and summary['passed'] == len(names)
            and summary['failed'] == summary['ignored'] == summary['measured'] == 0,
            'unexpected ordinary test counts')
    state['tests'].append({'stage': stage, 'names': names, 'exit_code': command['exit_code'],
                           'actual_results': parsed, 'summary': summary})
    save()
    return text


def finish_cell(context):
    state, save = context['state'], context['save']
    try:
        names = sorted(set(context['contract']['required_exact']) - set(FROZEN['layout_tests']))
        require(len(names) == 7, 'ordinary remainder must contain exactly seven tests')
        run_tests(context, 'test-ordinary', names)
        require(pin(context['executable']) == {k: state['elf'][k] for k in ('bytes', 'sha256')}, 'executed ELF body changed')
        state['source_after'] = context['snapshot']('source-after')
        require(state['source_after'] == state['source_before'], 'source changed during ordinary gates')
        state['phase'] = 'complete'
        state['complete'] = True
    except BaseException as error:
        state['failure'] = {'type': type(error).__name__, 'message': str(error)}
        raise
    finally:
        save()


def worker(args):
    pair = {'schema': 'pr158-shard-alignment-ordinary-pair/v1', 'config': args.config,
            'complete': False, 'failure': None, 'phase': 'preparing', 'layouts': {},
            'layout_comparison': None, 'performance_executions': 0}
    def save():
        owned.save(args.output / 'pair.json', pair)
    save()
    try:
        require(not args.target.exists(), 'owned target root must not preexist')
        args.target.mkdir(parents=True)
        owned.save(args.target / 'pr158-owned-target.json',
                   {'config': args.config, 'frozen_sha256': pin(HERE / 'frozen.json')['sha256']})
        contexts = {}
        for role in ['common', 'candidate']:
            contexts[role] = prepare_cell(args, role)
            pair['layouts'][role] = contexts[role]['state']['shard_layout']
            save()
        common, candidate = [pair['layouts'][role] for role in ['common', 'candidate']]
        growth = {key: {'common': common[key], 'candidate': candidate[key]}
                  for key in FROZEN['layout_no_growth_fields'] if candidate[key] > common[key]}
        legacy = {key: {role: contexts[role]['state']['accounting_layout'][key] for role in ['common', 'candidate']}
                  for key in FROZEN['legacy_reference_equal_fields']
                  if contexts['candidate']['state']['accounting_layout'][key] != contexts['common']['state']['accounting_layout'][key]}
        pair['layout_comparison'] = {'completed_unix': time.time(), 'growth': growth,
                                     'no_growth': not growth, 'legacy_reference_mismatch': legacy,
                                     'comparison': 'candidate <= common for fixed absolute size fields; original aligned references equal; owner alignments stay 64'}
        pair['phase'] = 'layout-compared'
        save()
        # Both actual layout processes have finished. A larger measured owner stops
        # this pair before any remaining ordinary test process is launched.
        require(not growth, ('absolute layout grew; remaining ordinary tests not run', growth))
        require(not legacy, ('historical aligned reference changed; remaining ordinary tests not run', legacy))
        for role in ['common', 'candidate']:
            finish_cell(contexts[role])
        pair['phase'] = 'complete'
        pair['complete'] = True
    except BaseException as error:
        pair['failure'] = {'type': type(error).__name__, 'message': str(error)}
        raise
    finally:
        save()


def prepare_safe_upload(output, upload, execution):
    """Hand off stable evidence only after the outer supervision finally ends."""
    require(not upload.exists(), 'safe upload directory must not preexist')
    quiescent = execution.get('runner', {}).get('quiescent') is True
    if quiescent:
        require(not any(p.is_symlink() for p in output.rglob('*')), 'unexpected raw-output symlink')
        shutil.copytree(output, upload)
        included = sorted(p for p in upload.rglob('*') if p.is_file())
    else:
        # No child log, target marker, or child-output inventory is read here.
        upload.mkdir()
        destination = upload / 'execution.json'
        shutil.copyfile(output / 'execution.json', destination)
        included = [destination]
    manifest = {'schema': 'pr158-shard-alignment-safe-upload/v1', 'config': execution['config'],
                'quiescent': quiescent, 'scope': 'full' if quiescent else 'execution-only',
                'source_outputs_enumerated': quiescent, 'manifest_excludes_itself': True,
                'files': [{'path': str(p.relative_to(upload)), **pin(p)} for p in included]}
    owned.save(upload / 'upload-manifest.json', manifest)
    github_output = os.environ.get('GITHUB_OUTPUT')
    if github_output:
        require('\n' not in str(upload) and '\r' not in str(upload), 'invalid upload path')
        with Path(github_output).open('a') as stream:
            stream.write('safe_evidence=true\nsafe_evidence_path=' + str(upload) + '\n')


def main():
    require(sys.flags.optimize == 0, 'Python optimization must be disabled')
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--common-repo', type=Path, required=True)
    parser.add_argument('--candidate-repo', type=Path, required=True)
    parser.add_argument('--target', type=Path, required=True)
    parser.add_argument('--output', type=Path, required=True)
    parser.add_argument('--config', choices=sorted(FROZEN['configs']), required=True)
    parser.add_argument('--deadline-seconds', type=int, default=4800)
    parser.add_argument('--child', action='store_true')
    args = parser.parse_args()
    paths = ['common_repo', 'candidate_repo', 'target', 'output']
    for name in paths:
        setattr(args, name, getattr(args, name).resolve())
    require(1 <= args.deadline_seconds <= 5100, 'invalid total deadline')
    for index, name in enumerate(paths):
        path = getattr(args, name)
        for other in paths[index + 1:]:
            other_path = getattr(args, other)
            require(not path.is_relative_to(other_path) and not other_path.is_relative_to(path), 'source/target/output paths must be disjoint')
    require(args.common_repo.is_dir() and args.candidate_repo.is_dir(), 'immutable sources missing')
    if args.child:
        worker(args)
        return
    upload = args.output.with_name(args.output.name + '.upload')
    require(not args.output.exists() and not args.target.exists() and not upload.exists(), 'fresh target/output/upload required')
    for name in paths:
        path = getattr(args, name)
        require(not upload.is_relative_to(path) and not path.is_relative_to(upload), 'safe upload path must be disjoint')
    args.output.mkdir(parents=True)
    execution = {'schema': 'pr158-shard-alignment-ordinary-owned/v1', 'config': args.config,
                 'complete': False, 'failure': None, 'performance_accepted': False,
                 'frozen': pin(HERE / 'frozen.json'), 'runner_source': pin(Path(__file__)),
                 'owned_source': pin(HERE / 'owned.py'), 'target_cleanup': None}
    def checkpoint():
        owned.save(args.output / 'execution.json', execution)
    checkpoint()
    failure = None
    try:
        owned.run_owned([sys.executable, str(Path(__file__).resolve()),
                         '--common-repo', str(args.common_repo), '--candidate-repo', str(args.candidate_repo),
                         '--target', str(args.target), '--output', str(args.output), '--config', args.config,
                         '--deadline-seconds', str(args.deadline_seconds), '--child'],
                        args.common_repo, args.output, checkpoint, execution, time.monotonic() + args.deadline_seconds)
        pair = json.loads((args.output / 'pair.json').read_text())
        require(pair['complete'] and pair['failure'] is None and pair['layout_comparison']['no_growth'], 'child did not establish ordinary paired gates')
        execution['complete'] = True
    except BaseException as error:
        execution['failure'] = {'type': type(error).__name__, 'message': str(error)}
        failure = error
    finally:
        marker = args.target / 'pr158-owned-target.json'
        try:
            if execution.get('runner', {}).get('quiescent') and marker.is_file():
                require(json.loads(marker.read_text()) == {'config': args.config, 'frozen_sha256': execution['frozen']['sha256']}, 'target root ownership mismatch')
                # This fresh root contains exactly this pair's two fresh targets.
                # It is never eligible for removal while the owned group lives.
                shutil.rmtree(args.target)
                execution['target_cleanup'] = {'owned': True, 'removed': not args.target.exists(), 'after_quiescence': True}
            if execution['complete']:
                require(execution['target_cleanup'] and execution['target_cleanup']['removed'], 'successful pair did not clean its owned targets')
        except BaseException as cleanup_error:
            execution['complete'] = False
            execution['cleanup_failure'] = repr(cleanup_error)
            if failure is None:
                failure = cleanup_error
        checkpoint()
    # The workflow can only upload a directory published after this finally.
    try:
        prepare_safe_upload(args.output, upload, execution)
    except BaseException as upload_error:
        execution['complete'] = False
        execution['upload_failure'] = repr(upload_error)
        checkpoint()
        if failure is None:
            failure = upload_error
    if failure is not None:
        raise failure


if __name__ == '__main__':
    main()
