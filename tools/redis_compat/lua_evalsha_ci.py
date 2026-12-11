"""Serial optimized public gates and frozen A/A-before-A/B identity study."""
from contextlib import contextmanager
import hashlib
import json
import os
from pathlib import Path
import selectors
import socket
import subprocess
import sys
import time

from lua_evalsha_gate import require, validate_recovery, validate_journal


def verify_build(rows, protocol):
    result = {}
    for name, expected in protocol['required_actual_features'].items():
        matches = [row for row in rows if row['target']['name'] == name.replace('-', '_')
            and row['target']['kind'] == ['lib'] and not row['profile']['test']
            and str(row['profile']['opt_level']) == '3']
        require(len(matches) == 1, 'runtime artifact missing/ambiguous for ' + name)
        require(sorted(matches[0]['features']) == sorted(expected), 'actual full capabilities differ for ' + name)
        result[name] = {'features': matches[0]['features'], 'profile': matches[0]['profile']}
    return result


def runtime_libraries(rows, protocol, sha):
    """Capture bytes before oracle compilation, then compare the actual inputs."""
    result = {}
    for name in protocol['required_actual_features']:
        selected = [Path(filename) for row in rows
            if row['target']['name'] == name.replace('-', '_') and row['target']['kind'] == ['lib']
            and not row['profile']['test'] and str(row['profile']['opt_level']) == '3'
            for filename in row['filenames'] if filename.endswith('.rlib')]
        require(len(selected) == 1, 'runtime rlib identity is missing/ambiguous for ' + name)
        filename = selected[0]
        result[name] = {'path': str(filename), 'sha256': sha(filename), 'bytes': filename.stat().st_size}
    return result


def verify_oracle_runtime(rows, protocol, sha, product_runtime, product_libraries, receipt=None):
    actual_runtime = verify_build(rows, protocol)
    actual_libraries = runtime_libraries(rows, protocol, sha)
    if receipt is not None:
        Path(receipt).write_text(json.dumps({'measured_features_profiles': product_runtime,
            'oracle_features_profiles': actual_runtime, 'measured_libraries': product_libraries,
            'oracle_libraries': actual_libraries, 'features_profiles_match': actual_runtime == product_runtime,
            'rlib_paths_bytes_hashes_match': actual_libraries == product_libraries}, indent=2, sort_keys=True) + '\n')
    require(actual_runtime == product_runtime, "optimized oracle runtime features/profiles differ from its measured product")
    require(actual_libraries == product_libraries, "optimized oracle runtime rlib paths/bytes/hashes differ from its measured product")
    return actual_runtime, actual_libraries


def exact_oracle_output(text, name, listed_count):
    require(len([line for line in text.splitlines() if line.strip() == f'test {name} ... ok']) == 1,
        'exact cached-script test not executed once')
    import re
    summaries = re.findall(r'^test result: ok\. 1 passed; 0 failed; 0 ignored; 0 measured; (\d+) filtered out; finished in ', text, re.M)
    require(summaries == [str(listed_count - 1)], 'wrong exact cached-script result summary')
    named = re.findall(r'^test ([^\r\n]+) \.\.\. (ok|FAILED|ignored)$', text, re.M)
    require(named == [(name, 'ok')], 'unexpected/duplicate named test result')


def run_oracles(*, role, protocol, source, out, toolchain, features, build_env, run, rows_from, verify_codegen, sha, product_runtime, product_libraries):
    spec = protocol['correctness_gate']
    public = source / 'crates/nazo-state-server/tests/lua_runtime.rs'
    require(sha(public) == spec['test_source_sha256'], 'common public test bytes differ')
    built = run(role + '/identity-oracle-build', [str(toolchain / 'cargo'), 'test', '--locked', '--release',
        '--features', features, '-p', 'nazo-state-server', '--test', spec['target'], '--no-run',
        '--message-format=json-render-diagnostics'], source, build_env)
    rows = rows_from(built)
    actual_runtime, actual_libraries = verify_oracle_runtime(rows, protocol, sha, product_runtime, product_libraries,
        out / role / 'identity-oracle-runtime-comparison.json')
    matches = [row for row in rows if row['target']['name'] == spec['target']
        and row['target']['kind'] == ['test'] and row['profile']['test'] and row.get('executable')]
    require(len(matches) == 1, 'one actual optimized oracle executable required')
    artifact = matches[0]
    require(str(artifact['profile']['opt_level']) == '3'
        and sorted(artifact['features']) == sorted(protocol['required_actual_features']['nazo-state-server']),
        'oracle artifact capabilities/profile differ from product')
    invocations = [json.loads(line) for line in (out / role / 'rustc-invocations.jsonl').read_text().splitlines()]
    codegen = verify_codegen(artifact, invocations)
    runtime_codegen = {}
    for name in protocol['required_actual_features']:
        selected = [(row, Path(filename)) for row in rows
            if row['target']['name'] == name.replace('-', '_') and row['target']['kind'] == ['lib']
            and not row['profile']['test'] and str(row['profile']['opt_level']) == '3'
            for filename in row['filenames'] if filename.endswith('.rlib')]
        require(len(selected) == 1, 'optimized oracle runtime rlib identity is ambiguous')
        row, filename = selected[0]
        runtime_codegen[name] = {'actual_codegen': verify_codegen(row, invocations, filename),
            'sha256': sha(filename), 'bytes': filename.stat().st_size}
    binary = Path(artifact['executable']); fingerprint = sha(binary)
    listing = run(role + '/identity-oracle-list', [binary, '--list', '--format', 'terse'], source, build_env, timeout=120)
    names = [line.removesuffix(': test') for line in listing.read_text().splitlines() if line.endswith(': test')]
    require(len(names) == len(set(names)) == spec['expected_tests']
        and set(spec['tests']) <= set(names) and ': benchmark' not in listing.read_text(), 'wrong public oracle list')
    executed = []
    for index, name in enumerate(spec['tests']):
        stdout = run(role + f'/identity-oracle-{index}', [binary, name, '--exact', '--test-threads=1',
            '--nocapture', '--color', 'never'], source, build_env, timeout=240)
        exact_oracle_output(stdout.read_text(), name, len(names))
        require(sha(binary) == fingerprint, 'oracle ELF changed during execution')
        executed.append({'name': name, 'stdout_sha256': sha(stdout), 'passed': True})
    return {'artifact': artifact, 'actual_codegen': codegen, 'runtime_features_profiles': actual_runtime,
        'runtime_libraries': actual_libraries, 'runtime_libraries_match_measured_product': True,
        'runtime_codegen': runtime_codegen, 'elf_sha256': fingerprint,
        'elf_bytes': binary.stat().st_size, 'listed': names, 'executed': executed}


def read_ready_line(stream, folder, receipt, timeout_seconds=20):
    deadline = time.monotonic() + timeout_seconds
    captured = bytearray()
    target = folder / 'server.stdout'
    target.write_bytes(b'')
    with selectors.DefaultSelector() as readiness:
        readiness.register(stream, selectors.EVENT_READ)
        while b'\n' not in captured:
            remaining = deadline - time.monotonic()
            require(remaining > 0 and bool(readiness.select(remaining)),
                'owned recovery server missed readiness deadline; partial bytes retained')
            part = os.read(stream.fileno(), 4096)
            require(part, 'owned recovery server closed before complete readiness line')
            captured.extend(part)
            target.write_bytes(captured)
            receipt['readiness_received_bytes'] = len(captured)
            require(len(captured) <= 65536, 'readiness output exceeded retained bound')
    return bytes(captured).split(b'\n', 1)[0] + b'\n'


@contextmanager
def recovery_server(binary, data, folder, mode, cpus):
    folder.mkdir(parents=True, exist_ok=False)
    command = ['taskset', '-c', cpus, str(binary), '127.0.0.1:0', '32', str(data), mode]
    receipt = {'command': command, 'status': 'starting', 'normal_shutdown': False}
    process = None
    with (folder / 'server.stderr').open('wb') as errors:
        try:
            process = subprocess.Popen(command, stdout=subprocess.PIPE, stderr=errors, cwd=folder)
            receipt['pid'] = process.pid
            first = read_ready_line(process.stdout, folder, receipt, timeout_seconds=20)
            require(first, 'owned recovery server returned no readiness line')
            port = int(first.decode().strip().rsplit(' ', 1)[-1].rsplit(':', 1)[1])
            with socket.create_connection(('127.0.0.1', port), timeout=5):
                pass
            receipt.update(status='ready', port=port)
            yield process, port
        except BaseException as error:
            receipt.update(status='failed', error=repr(error))
            raise
        finally:
            if process is not None:
                early = process.poll()
                receipt['exit_before_requested_shutdown'] = early
                if early is None:
                    # SIGTERM is not a server lifecycle operation in this
                    # frozen product. Request its public flush-and-stop path.
                    try:
                        require('port' in receipt, 'no owned endpoint for normal shutdown')
                        shutdown_wire = b'*2\r\n$8\r\nSHUTDOWN\r\n$3\r\nNOW\r\n'
                        receipt['shutdown_command_hex'] = shutdown_wire.hex()
                        received = bytearray()
                        receipt['shutdown_reply_hex'] = ''
                        with socket.create_connection(('127.0.0.1', receipt['port']), timeout=10) as shutdown:
                            shutdown.sendall(shutdown_wire)
                            while True:
                                part = shutdown.recv(4096)
                                if not part:
                                    break
                                received.extend(part)
                                receipt['shutdown_reply_hex'] = received.hex()
                                require(len(received) <= 65536, 'unexpected shutdown response growth')
                        receipt['shutdown_reply_hex'] = received.hex()
                        receipt['shutdown_eof'] = True
                    except BaseException as error:
                        receipt['shutdown_error'] = repr(error)
                        process.terminate()
                try:
                    receipt['exit_code'] = process.wait(timeout=10)
                    receipt['normal_shutdown'] = (early is None and receipt['exit_code'] == 0
                        and receipt.get('shutdown_eof') is True and receipt.get('shutdown_reply_hex') == ''
                        and 'shutdown_error' not in receipt)
                except subprocess.TimeoutExpired:
                    receipt['forced_kill'] = True
                    process.kill(); receipt['exit_code'] = process.wait(timeout=10)
                if process.stdout is not None:
                    remainder = process.stdout.read()
                    with (folder / 'server.stdout').open('ab') as stream:
                        stream.write(remainder)
                    process.stdout.close()
            if receipt['normal_shutdown'] and receipt['status'] == 'ready':
                receipt['status'] = 'closed'
            receipt['finished_monotonic_ns'] = time.monotonic_ns()
            (folder / 'server.json').write_text(json.dumps(receipt, indent=2) + '\n')
    require(receipt['normal_shutdown'], 'recovery did not observe a normal owned server close; raw receipt retained')


def run_recovery(*, protocol, manifest, out, work, common, server_cpus, driver_cpus, run, save, check_binaries):
    manifest['evalsha_recovery'] = {'status': 'running', 'flows': []}; save()
    observed = manifest['evalsha_recovery']['flows']
    for role in protocol['recovery']['roles']:
        executable = manifest['builds'][role]['executables']
        for path in protocol['recovery']['paths']:
            for mode in protocol['recovery']['modes']:
                for resp in protocol['recovery']['protocols']:
                    name = f'recovery/{role}-{path}-{mode}-{resp}'
                    data = work / 'recovery-data' / (role + '-' + path + '-' + mode + '-' + resp)
                    require(not data.exists(), 'recovery data reused unexpectedly')
                    command = ['taskset', '-c', driver_cpus if path == 'tcp' else server_cpus,
                        executable['recovery']['path'], '--path', path, '--mode', mode,
                        '--protocol', resp, '--protocol-file', str(common / 'evalsha_protocol.json'), '--label', role]
                    flow = {'role': role, 'path': path, 'mode': mode, 'protocol': resp, 'status': 'running', 'phases': []}
                    observed.append(flow); save(); check_binaries()
                    if path == 'embedded':
                        journal = out / (name + '.journal.jsonl')
                        stdout = run(name, command + ['--data', str(data), '--journal', str(journal)], work, timeout=240)
                        report = json.loads(stdout.read_text())
                        journal_checked = validate_journal(journal, report)
                        checked = validate_recovery(report, protocol, role=role, path=path, mode=mode, resp=resp)
                        flow['phases'].append({'stdout': str(stdout), 'sha256': hashlib.sha256(stdout.read_bytes()).hexdigest(),
                            'journal': journal_checked, **checked})
                    else:
                        for phase in protocol['recovery']['phases']:
                            folder = out / name / phase
                            with recovery_server(executable['server']['path'], data, folder, mode, server_cpus) as (process, port):
                                journal = folder / 'driver.journal.jsonl'
                                stdout = run(name + '/' + phase + '/driver', command + ['--addr', f'127.0.0.1:{port}',
                                    '--pid', str(process.pid), '--phase', phase, '--journal', str(journal)], work, timeout=240)
                                report = json.loads(stdout.read_text())
                                journal_checked = validate_journal(journal, report)
                                checked = validate_recovery(report, protocol, role=role, path=path, mode=mode, resp=resp, phase=phase)
                            # No next phase or passing flow before normal shutdown is proven.
                            flow['phases'].append({'stdout': str(stdout), 'sha256': hashlib.sha256(stdout.read_bytes()).hexdigest(),
                                'journal': journal_checked, **checked})
                            save()
                    check_binaries(); flow['status'] = 'complete'; save()
    require(len(observed) == protocol['recovery']['expected_flows'] == 16 and all(flow['status'] == 'complete' for flow in observed), 'recovery panel incomplete')
    require(sum(len(flow['phases']) for flow in observed) == protocol['recovery']['expected_driver_invocations'] == 32,
        'recovery driver invocation inventory differs')
    manifest['evalsha_recovery']['status'] = 'complete'; save()


def run_study(*, protocol, manifest, out, work, common, lock_path, lock_fd,
              server_cpus, driver_cpus, run, save, check_binaries, aa_gate):
    run_recovery(protocol=protocol, manifest=manifest, out=out, work=work, common=common,
        server_cpus=server_cpus, driver_cpus=driver_cpus, run=run, save=save, check_binaries=check_binaries)
    panels = []; manifest['evalsha_ab_started'] = False; save()
    for name, aa in [('aa', True), ('ab', False)]:
        if not aa:
            require(manifest['evalsha_aa_gate']['ab_allowed'], 'A/B entered without whole A/A permission')
            manifest['evalsha_ab_started'] = True; save()
        check_binaries()
        roles = {'parent': manifest['builds']['parent'], 'peer': manifest['builds']['parent' if aa else 'candidate']}
        panel = out / ('evalsha-' + name)
        command = [sys.executable, str(common / 'runner_adapter.py'), '--runner', str(common / 'lua_research.py'),
            '--startup-output', str(out / ('evalsha-' + name + '-tcp-startup')), '--',
            '--parent-driver', roles['parent']['executables']['driver']['path'],
            '--candidate-driver', roles['peer']['executables']['driver']['path'],
            '--parent-server', roles['parent']['executables']['server']['path'],
            '--candidate-server', roles['peer']['executables']['server']['path'],
            '--parent-identity', str(out / 'parent/identity.json'),
            '--candidate-identity', str(out / ('parent' if aa else 'candidate') / 'identity.json'),
            '--output', str(panel), '--data-root', str(work / 'bench-data' / name),
            '--lock', str(lock_path), '--lock-fd', str(lock_fd), '--blocks', '6', '--seconds', '1.5',
            '--min-samples', '1000', '--warmup-samples', '32', '--paths', 'embedded,tcp', '--modes', 'memory',
            '--workloads', ','.join(protocol['workloads']), '--server-cpus', server_cpus,
            '--driver-cpus', driver_cpus, '--seed', '15804']
        if aa:
            command.append('--aa')
        run('evalsha-' + name + '-panel', command, work); check_binaries(); panels.append(panel)
        analysis = out / ('evalsha-' + name + '-analysis')
        run('evalsha-' + name + '-analysis', [sys.executable, str(common / 'lua_evalsha_analyze.py'),
            str(panel), '--output', str(analysis)], work)
        summary = json.loads((analysis / 'summary.json').read_text())
        require(summary.get('valid') is True, 'invalid source/CPU/histogram evidence')
        if aa:
            decision = aa_gate(summary, protocol)
            manifest['evalsha_aa_gate'] = decision; save()
            if not decision['ab_allowed']:
                return {'status': 'inconclusive', 'panel_order': [p.name for p in panels]}
    run('evalsha-analysis', [sys.executable, str(common / 'lua_evalsha_analyze.py'), *map(str, panels),
        '--output', str(out / 'evalsha-analysis')], work)
    return {'status': 'complete', 'panel_order': [p.name for p in panels]}
