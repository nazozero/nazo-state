#!/usr/bin/env python3
"""Compile and execute only the new cfg(test) real-owner batch oracle in CI."""
import argparse
from datetime import datetime, timezone
import hashlib
import json
import os
from pathlib import Path
import re
import shlex
import shutil
import signal
import subprocess

from source_boundary import BASE

EXACT = 'script::work::owner_tests::pending_count_drains_two_real_completions_after_owner_gap'
FEATURES = ['default', 'probabilistic', 'sentinel', 'timeseries', 'vector']
CORE = ['fixed-clock', 'json', 'key-watch', 'persistence', 'probabilistic', 'search', 'timeseries', 'vector']
PROFILE = {'CARGO_INCREMENTAL': '0', 'CARGO_BUILD_JOBS': '2', 'CARGO_PROFILE_RELEASE_OPT_LEVEL': '3',
    'CARGO_PROFILE_RELEASE_LTO': 'off', 'CARGO_PROFILE_RELEASE_DEBUG': '0', 'CARGO_PROFILE_RELEASE_CODEGEN_UNITS': '128'}


def digest(path):
    h = hashlib.sha256()
    with Path(path).open('rb') as stream:
        for chunk in iter(lambda: stream.read(1024 * 1024), b''):
            h.update(chunk)
    return h.hexdigest()


def save(path, value):
    path.write_text(json.dumps(value, indent=2, sort_keys=True) + '\n')


def codegen(words):
    flags, features = {}, []
    for index, word in enumerate(words):
        value = words[index + 1] if word == '-C' else word[2:] if word.startswith('-C') else None
        if value is not None:
            key, _, setting = value.partition('=')
            flags[key] = setting
        if word == '--cfg' and words[index + 1].startswith('feature="'):
            features.append(words[index + 1][9:-1])
    return flags, sorted(features)


def parse_cargo_output(stdout):
    # Cargo -vv interleaves prefixed build-script output with its JSON messages.
    # Keep the existing completion_count_gate.read_artifacts JSON-object rule,
    # but reject unrecognized non-JSON output and a missing/failed terminal.
    messages = []
    verbose_lines = blank_lines = 0
    for number, line in enumerate(stdout.splitlines(), 1):
        if line.lstrip().startswith('{'):
            messages.append(json.loads(line))
        elif re.fullmatch(r'\[[A-Za-z0-9_-]+ v?[0-9][^\]\r\n]*\](?: .*)?', line):
            verbose_lines += 1
        elif not line.strip():
            blank_lines += 1
        else:
            raise ValueError(f'unrecognized non-JSON Cargo stdout at line {number}')
    finished = [row for row in messages if row.get('reason') == 'build-finished']
    if len(finished) != 1 or finished[0].get('success') is not True or messages[-1] is not finished[0]:
        raise ValueError('Cargo output lacks one successful terminal build-finished message')
    return ([row for row in messages if row.get('reason') == 'compiler-artifact'],
        {'JSON_messages': len(messages), 'prefixed_build_script_lines': verbose_lines,
         'blank_lines': blank_lines, 'build_finished': finished[0]})


def validate_exact(stdout):
    named = re.findall(r'^test (.+?) \.\.\. (ok|FAILED|ignored)\s*$', stdout, re.MULTILINE)
    running = re.findall(r'^running (\d+) tests?\s*$', stdout, re.MULTILINE)
    summaries = re.findall(r'^test result: (.*)$', stdout, re.MULTILINE)
    if named != [(EXACT, 'ok')] or running != ['1'] or len(summaries) != 1 or not summaries[0].startswith('ok. 1 passed; 0 failed; 0 ignored;'):
        raise ValueError('the single named exact did not execute and pass once')
    lines = re.findall(r'^completion-owner-observation (.+)$', stdout, re.MULTILINE)
    if len(lines) != 1:
        raise ValueError('actual owner observation missing or duplicated')
    trace = json.loads(lines[0])
    by_event = lambda kind: [row for row in trace if row['event'] == kind]
    dispatches = by_event('dispatched')
    if len(trace) != 12 or [x['pending'] for x in dispatches] != [1, 2]:
        raise ValueError('actual dispatch observations differ')
    slots = [x['slot'] for x in dispatches]
    if len(set(slots)) != 2 or min(slots) < 2:
        raise ValueError('two distinct real peer slots were not observed')
    if by_event('taken') != [{'event': 'taken', 'pending': 2, 'slots': slots}]:
        raise ValueError('actual take did not contain both completions')
    if by_event('consumed') != [{'event': 'consumed', 'slot': slot, 'pending': pending} for slot, pending in zip(slots, [1, 0])]:
        raise ValueError('actual consumption did not return 2 -> 1 -> 0')
    if by_event('drained') != [{'event': 'drained', 'pending': 0, 'occupied': sorted(slots), 'free': []}]:
        raise ValueError('actual occupied/free owner state differs')
    if by_event('claim') != [{'event': 'claim', 'attempt': 1, 'busy': False}, {'event': 'claim', 'attempt': 2, 'busy': True}]:
        raise ValueError('the second real claim did not wait behind the first worker')
    if by_event('worker_before') != [{'event': 'worker_before', 'task': task, 'slot': slot} for task, slot in zip([1, 2], slots)]:
        raise ValueError('real worker task observations differ')
    if by_event('published') != [{'event': 'published', 'slot': slot, 'busy': False} for slot in slots]:
        raise ValueError('both real publishes/releases were not observed')
    position = lambda event, **fields: next(index for index, row in enumerate(trace)
        if row['event'] == event and all(row.get(key) == value for key, value in fields.items()))
    claim2 = position('claim', attempt=2)
    taken = position('taken')
    if not (position('dispatched', pending=1) < claim2 and position('worker_before', task=1) < claim2
            < position('published', slot=slots[0]) < position('dispatched', pending=2) < taken
            and position('published', slot=slots[1]) < taken
            < position('consumed', pending=1) < position('consumed', pending=0) < position('drained')):
        raise ValueError('actual owner-gap/publication/consumption chronology differs')
    return trace


def run(args):
    source, out, target = args.repository.resolve(), args.output.resolve(), args.target.resolve()
    out.mkdir(parents=True, exist_ok=True)
    if out.is_relative_to(source) or target.is_relative_to(source) or target.exists():
        raise ValueError('output and fresh target must be outside the checkout')
    environment = os.environ.copy()
    environment.update(PROFILE, CARGO_TARGET_DIR=str(target), CARGO_TERM_COLOR='never')
    receipt = {'schema': 'pr158.completion-owner-exact.v1', 'status': 'running', 'base': BASE, 'exact': EXACT,
        'scope': 'New cfg(test) unit-test ELF, not an original e87/d5 performance ELF; one batch2 case only.',
        'profile_environment': PROFILE, 'commands': []}

    def command(name, argv, timeout=120):
        row = {'name': name, 'argv': [str(x) for x in argv], 'started': datetime.now(timezone.utc).isoformat()}
        receipt['commands'].append(row)
        for suffix in ('stdout', 'stderr'):
            row[suffix] = name + '.' + suffix
        with (out / row['stdout']).open('wb') as stdout, (out / row['stderr']).open('wb') as stderr:
            process = subprocess.Popen(row['argv'], cwd=source, env=environment, stdout=stdout, stderr=stderr, start_new_session=True)
            try:
                row['exit_code'] = process.wait(timeout=timeout)
                row['timed_out'] = False
            except subprocess.TimeoutExpired:
                row['timed_out'] = True
                os.killpg(process.pid, signal.SIGTERM)
                try:
                    process.wait(timeout=5)
                except subprocess.TimeoutExpired:
                    os.killpg(process.pid, signal.SIGKILL)
                    process.wait(timeout=5)
                row['exit_code'] = process.returncode
        row['finished'] = datetime.now(timezone.utc).isoformat()
        for suffix in ('stdout', 'stderr'):
            row[suffix + '_sha256'] = digest(out / row[suffix])
        save(out / 'receipt.json', receipt)
        if row['exit_code'] or row['timed_out']:
            raise RuntimeError('command failed: ' + name)
        return (out / row['stdout']).read_text()

    try:
        receipt['source_sha'] = command('source-sha', ['git', 'rev-parse', 'HEAD']).strip()
        receipt['source_tree'] = command('source-tree', ['git', 'rev-parse', 'HEAD^{tree}']).strip()
        command('source-diff', ['git', 'diff', '--binary', BASE, 'HEAD'])
        command('source-manifest-before', ['python3', 'tools/source_manifest.py', 'check'])
        command('source-boundary', ['python3', 'tools/redis_compat/completion_owner_gate/source_boundary.py', '--repository', str(source), '--output', str(out / 'source-boundary.json')])
        receipt['rustc'] = command('rustc-version', ['rustc', '-vV'])
        receipt['cargo'] = command('cargo-version', ['cargo', '-V'])
        receipt['sources'] = {name: {'bytes': (source / name).stat().st_size, 'sha256': digest(source / name)} for name in (
            'Cargo.lock', 'Cargo.toml', 'crates/nazo-state-server/Cargo.toml', 'crates/nazo-state-server/src/reactor.rs',
            'crates/nazo-state-server/src/script/work.rs', 'crates/nazo-state-server/src/script/owner_tests.rs')}
        build = command('build', ['cargo', 'test', '-p', 'nazo-state-server', '--lib', '--release', '--locked',
            '--features', 'sentinel,vector,timeseries,probabilistic', '--no-run', '--message-format=json', '-vv'], timeout=1800)
        artifacts, receipt['Cargo_stdout_classification'] = parse_cargo_output(build)
        save(out / 'cargo-artifacts.json', artifacts)
        found = [row for row in artifacts if row['target']['name'] == 'nazo_state_server' and row['target']['kind'] == ['lib'] and row['profile']['test'] and row.get('executable')]
        if len(found) != 1 or sorted(found[0]['features']) != FEATURES:
            raise ValueError('actual unit-test artifact/features differ')
        artifact = found[0]
        profile = artifact['profile']
        if str(profile['opt_level']) != '3' or profile['debuginfo'] != 0 or profile['debug_assertions'] or profile['overflow_checks']:
            raise ValueError('actual optimized test profile differs')
        for name, features in [('nazo_state', CORE), ('omnilua', ['coroutine', 'debug']), ('lua_stdlib', ['coroutine', 'debug'])]:
            libs = [row for row in artifacts if row['target']['name'] == name and row['target']['kind'] == ['lib']]
            if len(libs) != 1 or sorted(libs[0]['features']) != features or str(libs[0]['profile']['opt_level']) != '3':
                raise ValueError('actual full runtime dependency differs: ' + name)
        commands = []
        for line in (out / 'build.stderr').read_text().splitlines():
            if 'Running `' in line and '--crate-name nazo_state_server ' in line:
                words = shlex.split(line.split('Running `', 1)[1].rsplit('`', 1)[0])
                if '--test' in words:
                    commands.append(words)
        if len(commands) != 1:
            raise ValueError('actual rustc test command missing or ambiguous')
        flags, features = codegen(commands[0])
        if features != FEATURES or any(flags.get(k, default) != expected for k, default, expected in (
                ('opt-level', None, '3'), ('codegen-units', None, '128'), ('lto', 'off', 'off'), ('debuginfo', '0', '0'))):
            raise ValueError('actual compiler flags/features differ')
        save(out / 'actual-rustc-test-command.json', commands[0])
        binary = Path(artifact['executable'])
        binary.resolve().relative_to(target)
        with binary.open('rb') as stream:
            if stream.read(4) != b'\x7fELF':
                raise ValueError('the retained executable is not an actual Linux ELF')
        retained = out / 'owner-oracle.elf'
        shutil.copy2(binary, retained)
        if digest(binary) != digest(retained):
            raise ValueError('retained ELF identity differs')
        receipt['test_binary'] = {'bytes': retained.stat().st_size, 'sha256': digest(retained), 'path': retained.name}
        receipt['artifact'] = artifact
        listing = command('list', [str(retained), '--list'])
        names = [line[:-6] for line in listing.splitlines() if line.endswith(': test')]
        if names.count(EXACT) != 1:
            raise ValueError('the exact test is absent or duplicated in the actual binary')
        receipt['listed_tests'] = len(names)
        stdout = command('exact', [str(retained), EXACT, '--exact', '--test-threads=1', '--show-output'], timeout=120)
        receipt['actual_owner_observations'] = validate_exact(stdout)
        if digest(retained) != receipt['test_binary']['sha256']:
            raise ValueError('test ELF changed during execution')
        command('source-manifest-after', ['python3', 'tools/source_manifest.py', 'check'])
        receipt['status'] = 'complete'
    except Exception as error:
        receipt.update(status='failed', error=repr(error))
    finally:
        save(out / 'receipt.json', receipt)
        save(out / 'evidence-sha256.json', {str(p.relative_to(out)): {'bytes': p.stat().st_size, 'sha256': digest(p)}
            for p in sorted(out.rglob('*')) if p.is_file() and p.name != 'evidence-sha256.json'})
    print(json.dumps({'status': receipt['status'], 'source_sha': receipt.get('source_sha'), 'error': receipt.get('error')}))
    return 0 if receipt['status'] == 'complete' else 1


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('--repository', type=Path, required=True)
    p.add_argument('--output', type=Path, required=True)
    p.add_argument('--target', type=Path, required=True)
    return run(p.parse_args())


if __name__ == '__main__':
    raise SystemExit(main())
