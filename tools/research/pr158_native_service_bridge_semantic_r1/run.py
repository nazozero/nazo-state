#!/usr/bin/env python3
"""Frozen incremental Native service bridge semantic gates, with fresh targets.

The outer process owns one bounded child process group through unchanged owned.py.
The child starts no sessions/groups. It records actual commands, source identity,
Cargo producer freshness, exact libtest names/results and a lossless ELF archive.
No normal service or performance acceptance is performed here.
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


def worker(args):
    spec = FROZEN['cells'][args.cell]
    role, config = spec['role'], spec['config']
    source_spec, contract = FROZEN['roles'][role], FROZEN['configs'][config]
    repo, target, out = args.repo, args.target, args.output
    state = {'schema': 'pr158-native-service-bridge-semantic-cell/v1', 'cell': args.cell, 'role': role,
             'config': config, 'complete': False, 'failure': None, 'commands': [],
             'source': str(repo), 'target': str(target), 'target_created': False,
             'performance_executions': 0, 'normal_profile_build': False,
             'frozen': pin(HERE / 'frozen.json'), 'helper': pin(Path(__file__)),
             'owned_helper': pin(HERE / 'owned.py'), 'tests': [], 'host_affinity': sorted(os.sched_getaffinity(0))}
    def save():
        owned.save(out / 'cell.json', state)
    def run(name, argv, expected=(0,)):
        stdout_path, stderr_path = out / (name + '.stdout.log'), out / (name + '.stderr.log')
        row = {'name': name, 'argv': [str(a) for a in argv], 'cwd': str(repo), 'started_unix': time.time(),
               'exit_code': None, 'waited': False, 'new_session': False}
        state['commands'].append(row)
        save()
        print(json.dumps({'cell': args.cell, 'stage': name, 'started': True}), flush=True)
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
        require(row['exit_code'] in expected, (name, row['exit_code'], expected))
        return stdout_path.read_text(), row
    def source_snapshot(label):
        head, _ = run(label + '-head', ['git', 'rev-parse', 'HEAD'])
        require(head.strip() == source_spec['checkout_head'], 'frozen source HEAD changed')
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
        owned.save(target / 'pr158-owned-target.json', {'cell': args.cell, 'frozen_sha256': state['frozen']['sha256']})
        for name, expected in FROZEN['frozen_files'].items():
            require(pin(HERE / name) == expected, ('helper input mismatch', name))
        initial_head, _ = run('initial-head', ['git', 'rev-parse', 'HEAD'])
        initial_tree, _ = run('initial-tree', ['git', 'rev-parse', 'HEAD^{tree}'])
        initial_status, _ = run('initial-status', ['git', 'status', '--porcelain=v1', '--untracked-files=all'])
        require(initial_head.strip() == source_spec['checkout_head'] and initial_tree.strip() == source_spec['checkout_tree'] and not initial_status, 'source checkout must be the exact clean frozen leaf')
        parent, _ = run('initial-parent', ['git', 'show', '-s', '--format=%P', 'HEAD'])
        require(parent.strip() == FROZEN['base'], 'frozen leaf must have only Native candidate 3213 as parent')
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
        run('source-diff', ['git', 'diff', '--cached', '--binary', FROZEN['base']])
        state['source_before'] = source_snapshot('source-before')
        prepared = True
        save()
        version, _ = run('rust-version', ['rustc', '+' + FROZEN['toolchain'], '-Vv'])
        require(re.search(r'^release: ' + re.escape(FROZEN['toolchain']) + r'$', version, re.M), 'unexpected rustc release')
        require(re.search(r'^host: ' + re.escape(FROZEN['host']) + r'$', version, re.M), 'unexpected rustc host')
        run('cargo-version', ['cargo', '+' + FROZEN['toolchain'], '-Vv'])
        run('fetch', ['cargo', '+' + FROZEN['toolchain'], 'fetch', '--locked', '--target', FROZEN['host'], '--manifest-path', str(repo / 'Cargo.toml')])
        feature_args = contract['feature_args']
        metadata, _ = run('metadata', ['cargo', '+' + FROZEN['toolchain'], 'metadata', '--locked', '--offline', '--format-version', '1',
                                     '--no-deps', '--filter-platform', FROZEN['host'], '--manifest-path', str(repo / 'Cargo.toml')])
        graph = json.loads(metadata)
        state['local_source_manifests'] = {p['id']: pin(Path(p['manifest_path'])) for p in graph['packages'] if p['source'] is None}
        # --no-deps metadata is source inventory only. The actual selected
        # dependency/feature/profile contract below is from compiler artifacts.
        state['metadata_scope'] = 'No-deps workspace inventory; actual selected producers verified from fresh locked Cargo output.'
        build_stdout, _ = run('build', ['cargo', '+' + FROZEN['toolchain'], 'test', '--locked', '--offline', '-p', 'nazo-state-server', '--lib',
                                      *feature_args, '--no-run', '--message-format=json', '-vv'])
        messages, annotations = cargo_messages.parse_cargo_output(build_stdout)
        owned.save(out / 'cargo-records.json', messages)
        owned.save(out / 'build-script-output.json', annotations)
        require(any(m.get('reason') == 'build-finished' and m.get('success') is True for m in messages), 'no successful Cargo build-finished')
        artifacts = [m for m in messages if m.get('reason') == 'compiler-artifact']
        require(artifacts and all(m['fresh'] is False for m in artifacts), 'fresh target produced stale/reused Cargo artifacts')
        primary = [m for m in artifacts if m['target']['name'] == 'nazo_state_server' and m.get('executable') and m['profile']['test']]
        require(len(primary) == 1, 'ambiguous root libtest producer')
        primary = primary[0]
        require(primary['features'] == sorted(contract['expected_features']), ('actual root feature mismatch', primary['features']))
        require(primary['profile']['opt_level'] == '0' and primary['profile']['debuginfo'] == 0 and primary['profile']['debug_assertions']
                and primary['profile']['overflow_checks'], 'not the declared O0 checked semantic profile')
        require(Path(primary['target']['src_path']).resolve() == (repo / 'crates/nazo-state-server/src/lib.rs').resolve(), 'unfrozen server producer source')
        core = [m for m in artifacts if m['target']['name'] == 'nazo_state' and 'lib' in m['target']['kind'] and not m['profile']['test']]
        require(len(core) == 1, 'ambiguous actual core dependency producer')
        core = core[0]
        require(core['features'] == sorted(contract['expected_core_features']), 'actual core feature union mismatch')
        require(Path(core['target']['src_path']).resolve() == (repo / 'src/lib.rs').resolve(), 'unfrozen core producer source')
        require(core['profile']['opt_level'] == '0' and core['profile']['debuginfo'] == 0 and core['profile']['debug_assertions'] and core['profile']['overflow_checks'], 'wrong core semantic profile')
        state['artifact'] = primary
        state['core_dependency_artifact'] = core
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
            if 'Running ' + chr(96) not in line or '--crate-name ' not in line:
                continue
            tokens = shlex.split(line.split('Running ' + chr(96), 1)[1].removesuffix(chr(96)))
            name = tokens[tokens.index('--crate-name') + 1]
            if name not in ('nazo_state', 'nazo_state_server'):
                continue
            features = sorted(tokens[i+1][9:-1] for i, token in enumerate(tokens[:-1]) if token == '--cfg' and tokens[i+1].startswith('feature="') and tokens[i+1].endswith('"'))
            codes = [tokens[i+1] for i, token in enumerate(tokens[:-1]) if token == '-C']
            rustc.append({'name': name, 'raw': line, 'argv_tokens': tokens, 'features': features, 'codegen': codes, 'test': '--test' in tokens})
        actual_test = [r for r in rustc if r['name'] == 'nazo_state_server' and r['test']]
        actual_core = [r for r in rustc if r['name'] == 'nazo_state' and not r['test']]
        require(len(actual_test) == 1 and actual_test[0]['features'] == sorted(contract['expected_features']), 'actual fresh server rustc feature mismatch')
        require(len(actual_core) == 1 and actual_core[0]['features'] == sorted(contract['expected_core_features']), 'actual fresh core rustc feature mismatch')
        for invocation in actual_test + actual_core:
            for option in invocation['codegen']:
                require(not option.startswith('opt-level=') or option == 'opt-level=0', 'non-O0 rustc command')
                require(option not in ('debug-assertions=off', 'overflow-checks=off'), 'disabled checks')
        state['actual_first_party_rustc'] = rustc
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
        bridge = sorted(name for name in listed if name.startswith('memory::tests::service_put_') or name == FROZEN['new_primary_test'])
        require(bridge == sorted(contract['bridge_exact']), 'unexpected service bridge oracle inventory')
        require(set(contract['required_exact']) <= set(listed), 'required exact oracle missing')
        save()
        if spec.get('negative'):
            tests = [[v['name']] for v in FROZEN['negative_controls'][role]['oracles']]
        else:
            selected = set(contract['required_exact'])
            for prefix in contract['prefixes']:
                matched = {name for name in listed if name.startswith(prefix)}
                require(matched, ('empty test prefix', prefix))
                selected |= matched
            tests = [sorted(selected)]
        for number, names in enumerate(tests):
            expected_exit = 101 if spec.get('negative') else 0
            text, row = run(f'test-{number:02d}', [str(executable), *names, '--exact', '--test-threads=1', '--show-output'], (expected_exit,))
            parsed, summary = libtest_results(text)
            want_status = 'FAILED' if spec.get('negative') else 'ok'
            require(sorted(parsed) == sorted((name, want_status) for name in names), 'actual exact test names/status mismatch')
            require(summary['passed'] == (0 if spec.get('negative') else len(names)) and summary['failed'] == (len(names) if spec.get('negative') else 0)
                    and summary['ignored'] == summary['measured'] == 0, 'unexpected actual libtest counts')
            entry = {'stage': row['name'], 'names': names, 'exit_code': row['exit_code'], 'actual_results': parsed, 'summary': summary}
            if spec.get('negative'):
                oracle = next(v for v in FROZEN['negative_controls'][role]['oracles'] if v['name'] == names[0])
                panic_text = text + '\n' + (out / (row['name'] + '.stderr.log')).read_text()
                panics = [{'file': m[0], 'line': int(m[1]), 'column': int(m[2]), 'message': m[3]}
                          for m in re.findall(r'panicked at ([^\n]+?):(\d+):(\d+):\n([^\n]*)', panic_text)]
                hits = [p for p in panics if oracle['panic_contains'] in p['message'] and any(p['file'].endswith(site['file']) and p['line'] == site['line'] for site in oracle['assertion_sites'])]
                require(hits, 'negative test failed outside the required assertion sites; not accepted as sensitivity')
                entry['assertion_panics'] = panics
                entry['required_assertion_hits'] = hits
            state['tests'].append(entry)
            save()
        require(pin(executable) == {k: state['elf'][k] for k in ('bytes', 'sha256')}, 'executed ELF body changed')
        state['source_after'] = source_snapshot('source-after')
        require(state['source_after'] == state['source_before'], 'source identity changed during gate')
        state['complete'] = True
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



def prepare_safe_upload(output, upload, execution):
    """Runs only after the outer supervision/cleanup finally has finished.

    Unconfirmed quiescence permits no child-output inventory or reads. Only
    execution.json is exclusively written by the supervisor and safe to copy.
    """
    require(not upload.exists(), 'safe upload directory must not preexist')
    quiescent = execution.get('runner', {}).get('quiescent') is True
    if quiescent:
        # No writer remains in the owned group; all raw outputs are stable.
        require(not any(p.is_symlink() for p in output.rglob('*')), 'unexpected raw-output symlink')
        shutil.copytree(output, upload)
        included = sorted(p for p in upload.rglob('*') if p.is_file())
    else:
        # Do not enumerate output, inspect target markers, or open any child log.
        upload.mkdir()
        destination = upload / 'execution.json'
        shutil.copyfile(output / 'execution.json', destination)
        included = [destination]
    manifest = {'schema': 'pr158-native-service-bridge-safe-upload/v1', 'cell': execution['cell'],
                'quiescent': quiescent, 'scope': 'full' if quiescent else 'execution-only',
                'source_outputs_enumerated': quiescent, 'manifest_excludes_itself': True,
                'files': [{'path': str(p.relative_to(upload)), **pin(p)} for p in included]}
    owned.save(upload / 'upload-manifest.json', manifest)
    # A failed preflight or killed supervisor cannot expose a stale directory
    # to the workflow: only this completed handoff publishes the upload path.
    github_output = os.environ.get('GITHUB_OUTPUT')
    if github_output:
        require('\n' not in str(upload) and '\r' not in str(upload), 'invalid upload path')
        with Path(github_output).open('a') as stream:
            stream.write('safe_evidence=true\nsafe_evidence_path=' + str(upload) + '\n')


def main():
    require(sys.flags.optimize == 0, 'Python assertions must not be optimized away')
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--repo', type=Path, required=True)
    parser.add_argument('--target', type=Path, required=True)
    parser.add_argument('--output', type=Path, required=True)
    parser.add_argument('--cell', choices=sorted(FROZEN['cells']), required=True)
    parser.add_argument('--deadline-seconds', type=int, default=2400)
    parser.add_argument('--child', action='store_true')
    args = parser.parse_args()
    args.repo, args.target, args.output = [getattr(args, n).resolve() for n in ('repo', 'target', 'output')]
    require(1 <= args.deadline_seconds <= 2700, 'invalid total deadline')
    require(args.repo.is_dir(), 'source missing')
    require(not args.target.is_relative_to(args.repo) and not args.output.is_relative_to(args.repo)
            and not args.output.is_relative_to(args.target) and not args.target.is_relative_to(args.output), 'source/target/output must be disjoint')
    if args.child:
        worker(args)
        return
    upload = args.output.with_name(args.output.name + '.upload')
    require(not args.output.exists() and not args.target.exists() and not upload.exists(), 'fresh output, target and safe upload directory required')
    require(upload != args.target and not upload.is_relative_to(args.target) and not upload.is_relative_to(args.repo), 'safe upload must be separate from source and target')
    args.output.mkdir(parents=True)
    execution = {'schema': 'pr158-native-service-bridge-semantic-owned/v1', 'cell': args.cell, 'complete': False, 'failure': None,
                 'performance_accepted': False, 'frozen': pin(HERE / 'frozen.json'), 'runner_source': pin(Path(__file__)),
                 'owned_source': pin(HERE / 'owned.py'), 'target_cleanup': None}
    def checkpoint():
        owned.save(args.output / 'execution.json', execution)
    checkpoint()
    failure = None
    try:
        owned.run_owned([sys.executable, str(Path(__file__).resolve()), '--repo', str(args.repo), '--target', str(args.target),
                         '--output', str(args.output), '--cell', args.cell, '--deadline-seconds', str(args.deadline_seconds), '--child'],
                        args.repo, args.output, checkpoint, execution, time.monotonic() + args.deadline_seconds)
        cell = json.loads((args.output / 'cell.json').read_text())
        require(cell['complete'] and cell['failure'] is None, 'child did not establish semantic gates')
        execution['complete'] = True
    except BaseException as error:
        execution['failure'] = {'type': type(error).__name__, 'message': str(error)}
        failure = error
    finally:
        # Only the path created by this worker, after its entire owned group
        # is confirmed absent, is eligible for removal. Never remove a cache.
        marker = args.target / 'pr158-owned-target.json'
        try:
            if execution.get('runner', {}).get('quiescent') and marker.is_file():
                marker_body = json.loads(marker.read_text())
                require(marker_body == {'cell': args.cell, 'frozen_sha256': execution['frozen']['sha256']}, 'target ownership marker mismatch')
                shutil.rmtree(args.target)
                execution['target_cleanup'] = {'owned': True, 'removed': not args.target.exists(), 'after_quiescence': True}
            if execution['complete']:
                require(execution['target_cleanup'] and execution['target_cleanup']['removed'], 'successful cell did not clean its owned target')
        except BaseException as cleanup_error:
            execution['complete'] = False
            execution['cleanup_failure'] = repr(cleanup_error)
            if failure is None:
                failure = cleanup_error
        checkpoint()
    # This is deliberately outside the outer finally. A failed or interrupted
    # owner still creates only the evidence safe for its proved quiescence.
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
