#!/usr/bin/env python3
"""Fresh-artifact correctness gates. No performance measurements or ref writes."""
from pathlib import Path
import hashlib
import json
import os
import re
import signal
import subprocess
import sys
import time

ROOT = Path('/workspace/scratch/9b095fa4a08b')
OUT = ROOT / 'ts-native-bbf-gates'
SOURCE = OUT / 'source'
TARGET = ROOT / 'activity-r2-gates/target'
LABEL = sys.argv[1]
assert LABEL in ('full-red', 'full-green', 'timeseries-green', 'disabled-lua-green')
RESUME_TCP = '--resume-tcp' in sys.argv[2:]
MODE = LABEL.split('-')[0]
RED = LABEL.endswith('-red')
FEATURE_ARGS = [] if MODE == 'full' else ['--no-default-features', '--features', 'timeseries' if MODE == 'timeseries' else 'lua']
FEATURES = ['cluster', 'default', 'json', 'lua', 'probabilistic', 'replication', 'search', 'sentinel', 'timeseries', 'vector'] if MODE == 'full' else ['timeseries' if MODE == 'timeseries' else 'lua']
env = os.environ.copy()
env.update(json.loads((ROOT / 'toolchain/environment.json').read_text()))
env['PATH'] = str(ROOT / 'toolchain/cargo/bin') + ':' + env['PATH']
variables = {
    'CARGO_TARGET_DIR': str(TARGET), 'CARGO_INCREMENTAL': '0', 'CARGO_BUILD_JOBS': '1',
    'CARGO_PROFILE_DEV_CODEGEN_UNITS': '256', 'CARGO_PROFILE_DEV_DEBUG': '0',
    'CARGO_PROFILE_DEV_LTO': 'off', 'CARGO_PROFILE_DEV_OPT_LEVEL': '0',
    'CARGO_TERM_COLOR': 'never',
}
env.update(variables)
env.pop('RUSTFLAGS', None)
env.pop('CARGO_ENCODED_RUSTFLAGS', None)

def pin(path):
    with path.open('rb') as stream:
        return {'bytes': path.stat().st_size, 'sha256': hashlib.file_digest(stream, 'sha256').hexdigest()}

manifest = json.loads((OUT / 'formatted-source.json').read_text())
files = sorted(set(manifest['after']) | {
    'Cargo.toml', 'Cargo.lock', 'crates/nazo-state-server/Cargo.toml',
    'crates/nazo-state-server/build.rs', 'crates/nazo-state-server/src/lib.rs',
    'crates/nazo-state-server/src/main.rs', 'crates/nazo-state-server/src/cluster.rs',
    'crates/nazo-state-server/tests/tcp.rs', 'crates/nazo-state-server/tests/embedded_commands.rs',
})
fence_cases = [
    'cluster::pending_tests::failed_configuration_publication_fences_committed_keyspace',
    'cluster::pending_tests::shared_configuration_prepare_failure_fences_routing',
    'cluster::pending_tests::shared_configuration_rename_failure_fences_routing',
]
record = {
    'label': LABEL, 'base': 'bbf4bf8bc3e8bc0b1d346f44b79352cefddc9c68',
    'head': subprocess.check_output(['git', 'rev-parse', 'HEAD'], cwd=SOURCE, text=True).strip(),
    'native_fence_production_fix': not RED, 'expected_features': FEATURES,
    'environment': variables, 'sources_before': {p: pin(SOURCE / p) for p in files},
    'builds': [], 'gates': [], 'complete': False,
}
receipt = OUT / f'{LABEL}.json'
if RESUME_TCP:
    previous = json.loads(receipt.read_text())
    assert not previous['complete'] and not RED
    assert previous['sources_before'] == record['sources_before'], 'source changed before resume'
    assert previous['expected_features'] == FEATURES
    previous.setdefault('retained_failures', []).append(previous.pop('failure', 'incomplete prior attempt'))
    record = previous

def checkpoint():
    receipt.write_text(json.dumps(record, indent=2, sort_keys=True) + '\n')

def run_owned(command, stem, timeout):
    begin = time.monotonic()
    stdout_path = OUT / f'{stem}.stdout.log'
    stderr_path = OUT / f'{stem}.stderr.log'
    with stdout_path.open('w') as stdout, stderr_path.open('w') as stderr:
        child = subprocess.Popen(command, cwd=SOURCE, env=env, stdout=stdout, stderr=stderr,
                                 start_new_session=True)
        timed_out = False
        try:
            code = child.wait(timeout=timeout)
        except subprocess.TimeoutExpired:
            timed_out = True
            os.killpg(child.pid, signal.SIGKILL)
            code = child.wait()
    return {'command': command, 'exit_code': code, 'timed_out': timed_out,
            'process_group': child.pid, 'elapsed_seconds': time.monotonic() - begin,
            'stdout_file': str(stdout_path), 'stderr_file': str(stderr_path),
            'stdout': pin(stdout_path), 'stderr': pin(stderr_path)}

def build(kind):
    # Do not infer machine-code identity from source hashes or Cargo's exit code.
    # Touch the affected crate root and build script before every arm/profile.
    refreshed = ['crates/nazo-state-server/build.rs', 'crates/nazo-state-server/src/lib.rs']
    if kind == 'tcp':
        refreshed += ['crates/nazo-state-server/src/main.rs', 'crates/nazo-state-server/tests/tcp.rs',
                      'crates/nazo-state-server/tests/embedded_commands.rs']
    for name in refreshed:
        os.utime(SOURCE / name, None)
    command = ['cargo', '+1.100.0', 'test', '--locked', '-p', 'nazo-state-server', *FEATURE_ARGS]
    command += ['--lib'] if kind == 'lib' else ['--test', 'tcp', '--test', 'embedded_commands']
    command += ['--no-run', '--message-format=json', '-vv']
    prior_attempts = sum(item['kind'] == kind for item in record['builds'])
    suffix = f'.attempt-{prior_attempts + 1}' if prior_attempts else ''
    outcome = run_owned(command, f'{LABEL}.build-{kind}{suffix}', 900)
    outcome.update(kind=kind, forced_source_mtimes=refreshed)
    record['builds'].append(outcome)
    checkpoint()
    assert outcome['exit_code'] == 0 and not outcome['timed_out'], f'{kind} compiler failed'
    messages = []
    for line in Path(outcome['stdout_file']).read_text().splitlines():
        try:
            messages.append(json.loads(line))
        except ValueError:
            pass
    assert any(x.get('reason') == 'build-finished' and x.get('success') for x in messages)
    artifacts = [x for x in messages if x.get('reason') == 'compiler-artifact'
                 and x.get('executable') and x.get('package_id', '').endswith('#nazo-state-server@0.1.0')]
    # Cargo package-id formatting also permits a path-only fragment.
    if not artifacts:
        artifacts = [x for x in messages if x.get('reason') == 'compiler-artifact' and x.get('executable')
                     and '/crates/nazo-state-server/' in x.get('target', {}).get('src_path', '')]
    wanted = {'nazo_state_server'} if kind == 'lib' else {'tcp', 'embedded_commands', 'nazo-state-server'}
    got = {}
    raw_commands = Path(outcome['stderr_file']).read_text().splitlines()
    for target in wanted:
        matches = [x for x in artifacts if x['target']['name'] == target]
        assert len(matches) == 1, (target, [x['target']['name'] for x in artifacts])
        item = matches[0]
        assert item['fresh'] is False, f'cached executable for {target}'
        assert sorted(item['features']) == FEATURES, (target, item['features'])
        assert item['target']['src_path'].startswith(str(SOURCE) + '/'), item['target']['src_path']
        crate_name = target.replace('-', '_')
        commands = [line for line in raw_commands
                    if 'Running `' in line and f'--crate-name {crate_name} ' in line
                    and (('--test' in line) if target != 'nazo-state-server' else ('--crate-type bin' in line or 'src/main.rs' in line))]
        assert commands, f'no actual rustc command for {target}'
        executable = Path(item['executable'])
        with executable.open('rb') as stream:
            assert stream.read(4) == b'\x7fELF'
        got[target] = {'artifact': item, 'actual_rustc_commands': commands,
                       'executable': str(executable), 'elf': pin(executable)}
    outcome['executables'] = got
    checkpoint()
    print(LABEL, kind, 'actual fresh artifacts', ','.join(sorted(got)), flush=True)
    return got

def gate(identity, selector, count, exact=False, negative=False, server=None):
    executable = Path(identity['executable'])
    assert pin(executable) == identity['elf'], 'test ELF changed before execution'
    if server:
        assert pin(Path(server['executable'])) == server['elf'], 'service ELF changed before execution'
    index = len(record['gates'])
    listing = run_owned([str(executable), selector, *(['--exact'] if exact else []), '--list'],
                        f'{LABEL}.gate-{index}.list', 60)
    listed = Path(listing['stdout_file']).read_text()
    names = [line.removesuffix(': test') for line in listed.splitlines() if line.endswith(': test')]
    assert listing['exit_code'] == 0 and len(names) == count and count > 0, (selector, names)
    command = [str(executable), selector, *(['--exact'] if exact else []), '--test-threads=1', '--show-output']
    outcome = run_owned(command, f'{LABEL}.gate-{index}', 240)
    outcome.update(selector=selector, expected_count=count, expected_negative=negative,
                   listing=listing, actual_test_names=names, test_elf=identity['elf'])
    if server:
        outcome['service_elf'] = server['elf']
    record['gates'].append(outcome)
    checkpoint()
    output = Path(outcome['stdout_file']).read_text()
    if negative:
        assert outcome['exit_code'] != 0 and not outcome['timed_out']
        assert f'test result: FAILED. 0 passed; {count} failed; 0 ignored;' in output, output[-2000:]
        assert 'native entry:' in output, 'negative oracle failed before the intended native fence assertion'
    else:
        assert outcome['exit_code'] == 0 and not outcome['timed_out'], output[-3000:]
        assert f'test result: ok. {count} passed; 0 failed; 0 ignored;' in output, output[-2000:]
    assert pin(executable) == identity['elf'], 'test ELF changed after execution'
    if server:
        assert pin(Path(server['executable'])) == server['elf'], 'service ELF changed after execution'
    print(LABEL, selector, count, 'expected failures' if negative else 'passed', flush=True)

checkpoint()
try:
    if MODE != 'disabled' and not RESUME_TCP:
        compiled = build('lib')
        library = compiled['nazo_state_server']
        if MODE == 'full':
            for case in fence_cases:
                gate(library, case, 1, exact=True, negative=RED)
        if not RED:
            gate(library, 'timeseries_cluster::native::tests::', 12 if MODE == 'full' else 11)
            gate(library, 'commands::timeseries::query::native_tests::', 2)
            gate(library, 'transaction::native_shard_tests::', 1)
    if not RED:
        compiled = build('tcp')
        tcp = compiled['tcp']
        server = compiled['nazo-state-server']
        if MODE != 'disabled':
            gate(tcp, 'protocol::timeseries_native::', 3, server=server)
            gate(tcp, 'protocol::timeseries_capability::', 2, server=server)
        else:
            gate(tcp, 'protocol::timeseries_capability::', 3, server=server)
        gate(compiled['embedded_commands'],
             'timeseries_capability_applies_to_embedded_command_and_request_on_every_store',
             1, exact=True)
    record['sources_after'] = {p: pin(SOURCE / p) for p in files}
    assert record['sources_before'] == record['sources_after'], 'source bytes changed during this arm'
    record['complete'] = True
except BaseException as error:
    record['failure'] = repr(error)
    raise
finally:
    checkpoint()
print(json.dumps({'label': LABEL, 'complete': record['complete'],
                  'builds': len(record['builds']), 'gates': len(record['gates'])}), flush=True)
