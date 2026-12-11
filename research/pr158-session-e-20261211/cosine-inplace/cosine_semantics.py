#!/usr/bin/env python3
"""One isolated O3 Search semantic gate for the exact cosine product commit.

No retries and no performance measurements. Preserve raw output on failure.
The successful receipt is a prerequisite of the separate performance job.
"""
import argparse
import datetime
import hashlib
import json
import os
from pathlib import Path
import re
import shlex
import signal
import subprocess
import time
import traceback

COMMIT = '8aa3052c902ba23257fcc59b21bb217742c8c6cc'
TREE = '5da5ff82ad607e01e3f4b5200bdfd93af3a2825f'
TARGET = 'x86_64-unknown-linux-gnu'
FEATURES = sorted(('fixed-clock', 'json', 'key-watch', 'persistence',
                   'probabilistic', 'search', 'timeseries', 'vector'))
PROFILE = dict(opt_level=3, lto='off', debug=0, codegen_units=128, jobs=2)
REQUIRED = ['native::search::' + name for name in (
    'cosine_query_tests::flat_query_norm_matches_original_distance_bits_for_every_precision',
    'cosine_query_tests::flat_query_norm_preserves_large_dimension_accumulation_and_other_metrics',
    'cosine_query_tests::flat_cosine_preparation_reuses_query_allocation_once',
    'cosine_query_tests::flat_cosine_document_order_matches_old_metric_through_updates',
    'cosine_query_tests::flat_cosine_nonfinite_hash_rows_keep_full_result_bits',
    'cosine_query_tests::flat_cosine_empty_paths_keep_blob_validation_and_deadlines',
    'vector_selection_tests::flat_vector_prefix_matches_full_sort_with_filters_and_ranges',
    'vector_selection_tests::flat_vector_selection_retains_nonfinite_total_order_and_key_ties',
    'vector_selection_tests::flat_json_selection_uses_document_minima_through_updates_and_reinsertion',
    'vector_selection_tests::zero_vector_prefix_keeps_blob_validation_and_deadline_errors',
    'vector_selection_tests::graph_vector_prefix_matches_old_candidates_after_filter_growth_and_ranges',
)]
CARGO_REASONS = {'compiler-artifact', 'compiler-message', 'build-script-executed', 'build-finished'}


def require(value, message):
    if not value:
        raise RuntimeError(message)


def receipt(path):
    path = Path(path)
    with path.open('rb') as stream:
        digest = hashlib.file_digest(stream, 'sha256').hexdigest()
    return dict(path=str(path), bytes=path.stat().st_size, sha256=digest)


def split_stdout(raw):
    """Retain mixed build-script stdout without treating it as invalid JSON."""
    records, cargo, other = [], [], []
    for line in raw.splitlines(keepends=True):
        try:
            row = json.loads(line)
        except (ValueError, UnicodeDecodeError):
            row = None
        if isinstance(row, dict) and row.get('reason') in CARGO_REASONS:
            records.append(row)
            cargo.append(line)
        else:
            other.append(line)
    start = next((i for i, line in enumerate(other)
                  if re.fullmatch(rb'running \d+ tests?\s*', line)), len(other))
    return records, b''.join(cargo), b''.join(other[:start]), b''.join(other[start:])


def libtest_observations(raw):
    text = raw.decode('utf-8', errors='replace')
    starts = re.findall(r'^running (\d+) tests?\s*$', text, re.MULTILINE)
    rows = re.findall(r'^test (\S+)(?: - should panic)? \.\.\. (ok|FAILED|ignored)(?:, [^\n]*)?\s*$',
                      text, re.MULTILINE)
    require(len({name for name, _ in rows}) == len(rows), 'Duplicate libtest outcome names')
    summaries = re.findall(
        r'^test result: (ok|FAILED)\. (\d+) passed; (\d+) failed; (\d+) ignored; '
        r'(\d+) measured; (\d+) filtered out; finished in ([^\n]+)$', text, re.MULTILINE)
    summary = None
    if len(summaries) == 1:
        status, passed, failed, ignored, measured, filtered, elapsed = summaries[0]
        summary = dict(status=status, passed=int(passed), failed=int(failed), ignored=int(ignored),
                       measured=int(measured), filtered_out=int(filtered), elapsed=elapsed)
    return dict(running_counts=[int(x) for x in starts], outcomes=dict(rows),
                summary_count=len(summaries), summary=summary,
                required_ok=[name for name in REQUIRED if dict(rows).get(name) == 'ok'])


def require_search_success(observed):
    summary = observed['summary']
    require(observed['summary_count'] == 1 and summary is not None,
            'Exactly one complete libtest summary is required')
    require(summary['status'] == 'ok' and summary['failed'] == 0
            and summary['ignored'] == 0 and summary['measured'] == 0,
            'Search semantic gate requires zero failed, ignored or measured tests')
    outcomes = observed['outcomes']
    require(observed['running_counts'] == [len(outcomes)] and summary['passed'] == len(outcomes)
            and len(outcomes) >= len(REQUIRED), 'Libtest counts and named outcomes differ or are empty')
    require(all(name.startswith('native::search::') and status == 'ok'
                for name, status in outcomes.items()), 'Unexpected test selection or non-ok outcome')
    require(observed['required_ok'] == REQUIRED, 'One of the six cosine or five retained vector-selection tests did not run')
    # Non-Search libtests normally appear as filtered out. They are recorded,
    # never counted as executed and never mislabeled as failed Search tests.


def verbose_commands(stderr):
    text = re.sub(r'\x1b\[[0-9;]*m', '', stderr.decode('utf-8', errors='replace'))
    commands = []
    for line in text.splitlines():
        match = re.fullmatch(r'\s*Running `(.*)`\s*', line)
        if match:
            commands.append((line, shlex.split(match[1])))
    return commands


def compiler_observation(commands, rustc, executable):
    core = [(raw, words) for raw, words in commands
            if '--crate-name' in words
            and words[words.index('--crate-name') + 1] == 'nazo_state' and '--test' in words]
    require(len(core) == 1, 'Expected exactly one actual core libtest rustc invocation')
    raw, words = core[0]
    require(str(rustc) in words, 'Core libtest did not use the resolved exact compiler')
    require('--target' in words and words[words.index('--target') + 1] == TARGET,
            'Core libtest target differs')
    codegen = {}
    for i, word in enumerate(words):
        if word == '-C':
            key, _, value = words[i + 1].partition('=')
            codegen.setdefault(key, []).append(value)
    for key, value in (('opt-level', '3'), ('lto', 'off'), ('codegen-units', '128')):
        require(codegen.get(key) == [value], 'Actual core rustc setting differs: ' + key)
    require(codegen.get('debuginfo', []) in ([], ['0']), 'Unexpected rustc debug information')
    actual_cfg = [words[i + 1][9:-1] for i, word in enumerate(words[:-1])
                  if word == '--cfg' and words[i + 1].startswith('feature="')
                  and words[i + 1].endswith('"')]
    require(sorted(actual_cfg) == FEATURES, 'Actual core rustc feature flags differ')
    executed = [(line, tokens) for line, tokens in commands if str(executable) in tokens]
    require(len(executed) == 1, 'Executed libtest path does not identify the Cargo artifact')
    line, tokens = executed[0]
    require(tokens[tokens.index(str(executable)) + 1:] == ['native::search::', '--test-threads=1'],
            'Actual libtest filter/thread arguments differ')
    return dict(core_rustc=raw, codegen=codegen, features=sorted(actual_cfg), libtest_execution=line)


def stop_owned(process):
    if process is None or process.poll() is not None:
        return
    try:
        os.killpg(process.pid, signal.SIGTERM)
    except ProcessLookupError:
        return
    try:
        process.wait(timeout=3)
    except subprocess.TimeoutExpired:
        try:
            os.killpg(process.pid, signal.SIGKILL)
        except ProcessLookupError:
            pass
        process.wait(timeout=3)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--repo', required=True, type=Path)
    parser.add_argument('--output', required=True, type=Path)
    args = parser.parse_args()
    repo, output = args.repo.resolve(), args.output.resolve()
    require(not output.is_relative_to(repo), 'Keep evidence and target files outside the product checkout')
    output.mkdir(parents=True, exist_ok=False)
    (output / 'commands').mkdir()
    helper = output / 'cosine_semantics.py'
    helper.write_bytes(Path(__file__).read_bytes())
    result = dict(passed=False, commit=COMMIT, tree=TREE, core_features=FEATURES,
                  profile=PROFILE, test_mode=True, required_tests=REQUIRED, required_tests_ok=[],
                  helper=receipt(helper), started_at_utc=datetime.datetime.now(datetime.timezone.utc).isoformat(),
                  runtime_limit_seconds=1800, retry_policy='none',
                  filtered_out_policy='Record non-Search filtered libtests; do not count them as executed or reject them as ignored Search tests.')
    env = os.environ.copy()
    removed = []
    for name in list(env):
        if name.startswith(('CARGO_PROFILE_', 'CARGO_TARGET_', 'RUST_TEST_')) or name in (
            'RUSTFLAGS', 'CARGO_ENCODED_RUSTFLAGS', 'RUSTC_WRAPPER', 'RUSTC_WORKSPACE_WRAPPER',
            'CARGO_BUILD_TARGET', 'CARGO_BUILD_RUSTFLAGS', 'RUSTC'):
            removed.append(name)
            env.pop(name)
    overrides = dict(RUSTUP_TOOLCHAIN='1.100.0', CARGO_INCREMENTAL='0',
                     CARGO_TARGET_DIR=str(output / 'private-target'), CARGO_BUILD_JOBS='2',
                     CARGO_ENCODED_RUSTFLAGS='', RUSTC_WRAPPER='', RUSTC_WORKSPACE_WRAPPER='',
                     CARGO_TERM_COLOR='never', RUST_BACKTRACE='1')
    env.update(overrides)
    result['removed_environment_names'] = sorted(removed)
    result['environment_overrides'] = overrides
    result['workflow_environment'] = {k: env[k] for k in (
        'GITHUB_SHA', 'GITHUB_REF', 'GITHUB_RUN_ID', 'GITHUB_RUN_ATTEMPT',
        'GITHUB_WORKFLOW', 'RUNNER_OS', 'RUNNER_ARCH') if k in env}
    command_counter = 0

    def capture(label, argv):
        nonlocal command_counter
        command_counter += 1
        stem = output / 'commands' / f'{command_counter:02}-{label}'
        stem.with_suffix('.argv.json').write_text(json.dumps(argv) + '\n')
        with stem.with_suffix('.stdout').open('xb') as stdout, stem.with_suffix('.stderr').open('xb') as stderr:
            completed = subprocess.run(argv, cwd=repo, env=env, stdout=stdout, stderr=stderr, timeout=30)
        require(completed.returncode == 0, 'Metadata command failed: ' + label)
        return stem.with_suffix('.stdout').read_bytes()

    def snapshot(label):
        identity = dict(
            head=capture(label+'-head', ['git', 'rev-parse', 'HEAD']).decode().strip(),
            tree=capture(label+'-tree', ['git', 'rev-parse', 'HEAD^{tree}']).decode().strip(),
            dirty=capture(label+'-status', ['git', 'status', '--porcelain=v1', '--untracked-files=all']).decode())
        names = capture(label+'-tracked', ['git', 'ls-files', '-z']).decode().split('\0')
        identity['files'] = {name: {k: v for k, v in receipt(repo/name).items() if k != 'path'}
                             for name in names if name}
        path = output / (label+'.json')
        path.write_text(json.dumps(identity, indent=2)+'\n')
        result[label] = receipt(path)
        require(identity['head'] == COMMIT and identity['tree'] == TREE and not identity['dirty'],
                'Exact clean product source identity differs: '+label)
        return identity

    process = None
    before = None
    interrupted = False
    finalizing = False

    def handle_signal(number, _frame):
        nonlocal interrupted
        if not interrupted:
            interrupted = True
            if finalizing:
                result['passed'] = False
                result.setdefault('failure', dict(type='Interrupted', message='Signal '+str(number)+' during evidence finalization'))
                return
            raise RuntimeError('Semantic gate interrupted by signal '+str(number))

    for sig in (signal.SIGTERM, signal.SIGINT):
        signal.signal(sig, handle_signal)
    try:
        result['stage'] = 'source-and-toolchain'
        before = snapshot('source-before')
        rustc = Path(capture('rustc-path', ['rustup', 'which', '--toolchain', '1.100.0', 'rustc']).decode().strip())
        cargo = Path(capture('cargo-path', ['rustup', 'which', '--toolchain', '1.100.0', 'cargo']).decode().strip())
        version = capture('rustc-version', [str(rustc), '-Vv']).decode().strip()
        cargo_version = capture('cargo-version', [str(cargo), '-V']).decode().strip()
        require('release: 1.100.0' in version.splitlines() and 'host: '+TARGET in version.splitlines(),
                'Require exact Rust 1.100.0 x86_64 Linux')
        require(cargo_version.startswith('cargo 1.100.0 '), 'Cargo version differs')
        result['toolchain'] = dict(rustc=version, cargo=cargo_version,
                                   rustc_executable=receipt(rustc), cargo_executable=receipt(cargo))
        env['RUSTC'] = str(rustc)
        overrides['RUSTC'] = str(rustc)
        command = [str(cargo), 'test', '-p', 'nazo-state', '--no-default-features', '--features', ','.join(FEATURES),
                   '--lib', '--release', '--locked', '--jobs', '2', '--target', TARGET,
                   '--config', 'profile.release.lto="off"', '--config', 'profile.release.debug=0',
                   '--config', 'profile.release.codegen-units=128', '--config', 'profile.release.opt-level=3',
                   '-vv', '--message-format=json-render-diagnostics', 'native::search::', '--', '--test-threads=1']
        result['command'] = command
        result['stage'] = 'cargo-test'
        started = time.monotonic()
        try:
            with (output/'stdout.raw').open('xb') as stdout, (output/'cargo.stderr').open('xb') as stderr:
                process = subprocess.Popen(command, cwd=repo, env=env, stdout=stdout, stderr=stderr, start_new_session=True)
                result['returncode'] = process.wait(timeout=1800)
        finally:
            stop_owned(process)
            result['elapsed_seconds'] = time.monotonic()-started
            if process is not None:
                result['returncode'] = process.returncode
            if (output/'stdout.raw').exists():
                records, cargo_raw, build_raw, libtest_raw = split_stdout((output/'stdout.raw').read_bytes())
                for name, data in (('cargo.jsonl',cargo_raw),('build.stdout',build_raw),('libtest.stdout',libtest_raw)):
                    (output/name).write_bytes(data)
        result['stage'] = 'inspect-actual-output'
        result['libtest_observations'] = observed = libtest_observations(libtest_raw)
        result['required_tests_ok'] = observed['required_ok']
        result['libtest_summary'] = observed['summary']
        artifacts = [r for r in records if r.get('reason')=='compiler-artifact'
                     and r.get('target',{}).get('name')=='nazo_state' and r['target'].get('kind')==['lib']
                     and r.get('profile',{}).get('test') is True and r.get('executable')]
        result['core_test_artifacts'] = artifacts
        if len(artifacts)==1 and Path(artifacts[0]['executable']).is_file():
            result['libtest_executable'] = receipt(artifacts[0]['executable'])
        require(result['returncode']==0, 'Optimized Search test command failed; preserve exact raw failure')
        finishes=[r for r in records if r.get('reason')=='build-finished']
        require(len(finishes)==1 and finishes[0].get('success') is True, 'Missing unique successful Cargo completion')
        require(len(artifacts)==1, 'Expected exactly one core libtest compiler artifact')
        artifact=artifacts[0]
        require(Path(artifact['target']['src_path']).resolve()==repo/'src/lib.rs', 'Core libtest source path differs')
        require(sorted(artifact['features'])==FEATURES, 'Actual core libtest feature closure differs')
        require(artifact['profile']==dict(opt_level='3',debuginfo=0,debug_assertions=False,
                                          overflow_checks=False,test=True), 'Actual core test profile differs')
        executable=Path(artifact['executable'])
        require(executable.is_relative_to(output/'private-target'), 'Libtest artifact escaped the fresh target directory')
        with executable.open('rb') as stream:
            require(stream.read(4)==b'\x7fELF', 'Actual core libtest artifact is not ELF')
        result['compiler_observation']=compiler_observation(verbose_commands((output/'cargo.stderr').read_bytes()),rustc,executable)
        require_search_success(observed)
        result['passed']=True
    except BaseException as error:
        result['failure']=dict(type=type(error).__name__,message=str(error),traceback=traceback.format_exc())
    finally:
        finalizing = True
        stop_owned(process)
        if before is not None:
            try:
                after=snapshot('source-after')
                require(before==after, 'Product source bytes changed during the semantic gate')
                result['sources_unchanged']=True
            except BaseException as error:
                result['source_after_failure']=dict(type=type(error).__name__,message=str(error),traceback=traceback.format_exc())
                result['passed']=False
        evidence_paths = [*output.glob('*'), *(output/'commands').glob('*')]
        result['available_raw_streams']={str(p.relative_to(output)):receipt(p)
                                       for p in sorted(evidence_paths) if p.is_file() and p.name!='result.json'}
        result['finished_at_utc']=datetime.datetime.now(datetime.timezone.utc).isoformat()
        (output/'result.json').write_text(json.dumps(result,indent=2)+'\n')
    return 0 if result['passed'] else 1


if __name__ == '__main__':
    raise SystemExit(main())
