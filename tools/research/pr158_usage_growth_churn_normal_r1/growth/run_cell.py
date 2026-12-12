#!/usr/bin/env python3
"""One bounded fixed-work Memory cell, using the frozen ordinary process adapters.

This is not a panel scheduler. The caller supplies an independently reviewed
normal-build binding and handles the original three-block p0/c0/p1 rotation.
"""
import argparse
import contextlib
import gzip
import hashlib
import importlib.util
import json
import math
import os
from pathlib import Path
import re
import resource
import subprocess
import sys
import time

import owned

HERE = Path(__file__).resolve().parent
sys.dont_write_bytecode = True
ORIGINAL_RUN_SHA256 = '47353f98fddb3335b6b968111ab6a198772384f19a33133f3782be4b2b3a8820'
RUSAGE_FIELDS = ['ru_utime', 'ru_stime', 'ru_maxrss', 'ru_minflt', 'ru_majflt',
                 'ru_inblock', 'ru_oublock', 'ru_nvcsw', 'ru_nivcsw']


def sha(path):
    with Path(path).open('rb') as stream:
        return hashlib.file_digest(stream, 'sha256').hexdigest()


def save(path, value):
    owned.save(Path(path), value)


def rusage():
    value = resource.getrusage(resource.RUSAGE_CHILDREN)
    return {field: getattr(value, field) for field in RUSAGE_FIELDS}


def rusage_cpu_ns(before, after):
    return round(((after['ru_utime'] - before['ru_utime'])
                  + (after['ru_stime'] - before['ru_stime'])) * 1_000_000_000)


class TraceReader:
    """Preserve the exact line consumed by the unchanged selector reader."""
    def __init__(self, source, retained):
        self.source, self.retained = source, retained
        self.last_received_ns = None

    def fileno(self):
        return self.source.fileno()

    def readline(self):
        line = self.source.readline()
        self.last_received_ns = time.monotonic_ns()
        self.retained.write(line)
        self.retained.flush()
        return line

    def close(self):
        self.source.close()


def snapshot(pid, label, output):
    started = time.monotonic_ns()
    # Same Linux process CPU clock as the original sample(); retain and parse
    # each memory source once so the reported numbers match the saved body.
    result = {'cpu_ns': time.clock_gettime_ns((~pid << 3) | 2)}
    raw = {}
    for name in ['status', 'smaps_rollup', 'smaps']:
        body = Path(f'/proc/{pid}/{name}').read_bytes()
        destination = output / (label + '.' + name + '.gz')
        with destination.open('xb') as stream:
            with gzip.GzipFile(filename='', mode='wb', fileobj=stream, compresslevel=1, mtime=0) as compressed:
                compressed.write(body)
        raw[name] = {'file': destination.name, 'bytes': len(body), 'sha256': hashlib.sha256(body).hexdigest()}
        if name == 'status':
            for line in body.decode().splitlines():
                if line.startswith(('VmRSS:', 'VmHWM:')):
                    result[{'VmRSS': 'rss_kib', 'VmHWM': 'peak_rss_kib'}[line.split(':')[0]]] = int(line.split()[1])
        elif name == 'smaps_rollup':
            result['rollup_kib'] = {match[1]: int(match[2])
                                    for line in body.decode().splitlines()
                                    if (match := re.fullmatch(r'([A-Za-z_]+):\s+(\d+) kB', line))}
            result['pss_kib'] = result['rollup_kib']['Pss']
        elif name == 'smaps':
            file_mapping_rss, anonymous = 0, 0
            file_mapping = False
            for line in body.decode().splitlines():
                match = re.match(r'^[0-9a-f]+-[0-9a-f]+\s+\S+\s+[0-9a-f]+\s+\S+\s+(\d+)(?:\s+(.*))?$', line)
                if match:
                    file_mapping = int(match[1]) != 0 and (match[2] or '').startswith('/')
                elif line.startswith('Rss:') and file_mapping:
                    file_mapping_rss += int(line.split()[1])
                elif line.startswith('Anonymous:'):
                    anonymous += int(line.split()[1])
            result['file_mapping_rss_kib'] = file_mapping_rss
            result['anonymous_kib'] = anonymous
            result['backing_note'] = 'File-mapping RSS and Anonymous can overlap after private COW; these are not disjoint summands.'
    result.update(pid=pid, raw=raw, observer_started_ns=started, observer_finished_ns=time.monotonic_ns())
    return result


def quantile(histogram, numerator, denominator):
    rank = (sum(count for _, count in histogram) * numerator + denominator - 1) // denominator
    for ns, count in histogram:
        rank -= count
        if rank <= 0:
            return ns / 1000
    raise ValueError('empty histogram')


def validate_histogram(output, stage, row, expected_commands):
    path = output / 'histograms' / (stage + '.histogram')
    values = [tuple(map(int, line.split())) for line in path.read_text().splitlines()]
    assert values and all(ns >= 0 and count > 0 for ns, count in values)
    assert [ns for ns, _ in values] == sorted(set(ns for ns, _ in values))
    batches = sum(count for _, count in values)
    assert batches == row['batches'] == expected_commands // 16
    assert row['commands'] == expected_commands and row['seconds'] > 0
    assert math.isclose(row['commands_per_second'], expected_commands / row['seconds'], rel_tol=1e-12)
    assert row['batch_p50_us'] == quantile(values, 50, 100)
    assert row['batch_p99_us'] == quantile(values, 99, 100)
    assert row['batch_call_ns_sum'] <= row['seconds'] * 1_000_000_000 + 1
    assert row['batch_call_ns_max'] <= values[-1][0]
    assert row['request_bytes'] > 0 and row['reply_bytes'] > 0 and row['replies_verified'] is True
    assert re.fullmatch(r'[0-9a-f]{16}', row['sequence_fingerprint'])
    return {'file': str(path), 'sha256': sha(path), 'batches': batches,
            'batch_p999_us': quantile(values, 999, 1000),
            'last_bucket_upper_ns': values[-1][0], 'not_per_command_latency': True}


def verify_plan(plan, expected, path, binary_hashes):
    assert sha(path) == expected
    assert plan['schema'] == 'pr158-growth-churn-cell/v1' and plan['mode'] == 'memory'
    assert plan['surface'] in ['native', 'tcp'] and plan['scenario'] in ['grow', 'churn']
    assert type(plan['keys']) is int and 16 <= plan['keys'] <= 1_000_000 and plan['keys'] % 16 == 0
    assert math.gcd(plan['keys'], 65537) == 1
    assert plan['pipeline'] == 16 and plan['churn_epochs'] == 3
    assert 1 <= plan['timeout_seconds'] <= 1200
    assert plan['build_binding_reviewed'] is True and plan['performance_accepted'] is False
    assert plan['product_source']['parent'] == '9208a473f10795ac6298f92698366687f83a1f9e'
    identities = {'parent': ('7357a5a3ee75c975c0cef8b2f533e512811ccc2c', '21c26db1a7d3052fe48a6069a227bf881c1e20b5'),
                  'native': ('5c5fc64819cfcbcec74200dd003ffad7c47ffb64', '38702aa0be65922c199dbd90cde61d9212fe6d4c')}
    assert (plan['product_source']['head'], plan['product_source']['tree']) == identities[plan['source_role']]
    for name in ['service_cpus', 'client_cpus', 'observer_cpus']:
        assert plan['host'][name] and len(plan['host'][name]) == len(set(plan['host'][name]))
    assert not set(plan['host']['service_cpus']) & set(plan['host']['client_cpus'])
    assert not set(plan['host']['observer_cpus']) & (set(plan['host']['service_cpus']) | set(plan['host']['client_cpus']))
    assert sha(plan['ordinary_run']) == ORIGINAL_RUN_SHA256
    for entry in plan['input_files']:
        assert Path(entry['path']).stat().st_size == entry['bytes'] and sha(entry['path']) == entry['sha256']
    required_sources = [HERE / name for name in ['driver.rs', 'original_blocks.rs', 'run_cell.py', 'owned.py']]
    assert {str(path.resolve()) for path in required_sources} <= {str(Path(entry['path']).resolve()) for entry in plan['input_files']}
    # The binding is an independently reviewed actual link/build record, not a
    # claim synthesized by this runner. No template with missing pins may run.
    binding = plan['normal_build_and_growth_link_evidence']
    assert Path(binding['path']).is_file() and sha(binding['path']) == binding['sha256']
    if binary_hashes:
        for name in ['driver'] + (['server'] if plan['surface'] == 'tcp' else []):
            entry = plan[name]
            binary = Path(entry['path'])
            assert binary.stat().st_size == entry['bytes'] and sha(binary) == entry['sha256']
            with binary.open('rb') as source:
                assert source.read(4) == b'\x7fELF'


def worker(plan, output):
    observer_started = time.process_time_ns()
    spec = importlib.util.spec_from_file_location('growth_unchanged_ordinary', plan['ordinary_run'])
    original = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(original)
    raw = output / 'raw'
    raw.mkdir()
    histograms = raw / 'histograms'
    histograms.mkdir()
    memory = raw / 'memory'
    memory.mkdir()
    state = {'schema': 'pr158-growth-churn-actual-cell/v1', 'complete': False, 'failure': None,
             'plan': plan, 'barriers': [], 'checkpoints': {}, 'stages': {}, 'driver': {},
             'snapshot_scope': 'Only at blocked phase boundaries, never per key or batch.',
             'cpu_scope': 'Process CPU deltas between the ready and measured boundary snapshots. Native includes its driver; TCP records service, client and their sum separately. The service may consume background CPU while the driver waits for boundary observations; this is not isolated call-only CPU.',
             'receipt_clock_scope': 'A complete line has been received by the Python text reader, before stdout retention, JSON parsing, checkpoint writes or memory snapshots. It is not a kernel pipe-arrival timestamp.',
             'server_context_returned': False, 'performance_accepted': False}
    def checkpoint():
        save(raw / 'cell.json', state)
    checkpoint()
    child = None
    server_pid = None
    usage_initial = rusage()
    server_start = time.monotonic_ns()
    context = (original.server(plan['server']['path'], 'memory', plan['host']['service_cpus'], raw, 1)
               if plan['surface'] == 'tcp' else contextlib.nullcontext((None, None, 'memory')))
    try:
        with context as (port, server_pid, effective):
            assert effective == 'memory'
            if server_pid is not None:
                state['server_startup'] = {'wall_ns': time.monotonic_ns() - server_start,
                    'argv': [plan['server']['path'], '127.0.0.1:0', str(len(plan['host']['service_cpus']))],
                    'port': port, 'sample': snapshot(server_pid, 'server_ready', memory)}
                checkpoint()
            command = [plan['driver']['path'], 'tcp' if port is not None else 'memory',
                       str(port) if port is not None else '-', plan['scenario'], str(plan['keys']), str(histograms)]
            environment = dict(os.environ, KEY_BYTES='8', VALUE_BYTES='32', OWNER='')
            environment.pop('GITHUB_OUTPUT', None)
            driver_cpus = plan['host']['client_cpus'] if port is not None else plan['host']['service_cpus']
            spawned = time.monotonic_ns()
            state['driver'].update(argv=command, requested_affinity=driver_cpus, spawn_started_ns=spawned)
            with (raw / 'driver.stderr').open('x') as errors, (raw / 'driver.stdout').open('x') as trace:
                child = subprocess.Popen(command, cwd=raw, env=environment, stdin=subprocess.PIPE,
                                         stdout=subprocess.PIPE, stderr=errors, text=True,
                                         preexec_fn=lambda: os.sched_setaffinity(0, driver_cpus))
                child.stdout = TraceReader(child.stdout, trace)
                state['driver']['pid'] = child.pid
                def receive():
                    value = original.read_result(child, plan['timeout_seconds'])
                    state['barriers'].append({'received_ns': child.stdout.last_received_ns, 'row': value})
                    checkpoint()
                    return value
                def ack():
                    child.stdin.write('\n')
                    child.stdin.flush()
                def mark(name):
                    point = {'client': snapshot(child.pid, name + '.client', memory)}
                    if server_pid is not None:
                        point['server'] = snapshot(server_pid, name + '.server', memory)
                    point['completed_ns'] = time.monotonic_ns()
                    state['checkpoints'][name] = point
                    checkpoint()
                    return point
                try:
                    assert receive() == {'phase': 'before_construct'}
                    state['driver']['spawn_to_first_barrier_ns'] = state['barriers'][-1]['received_ns'] - spawned
                    mark('before_construct')
                    ack()
                    assert receive() == {'phase': 'constructed'}
                    mark('constructed')
                    ack()
                    construction = receive()
                    assert construction['kind'] == 'construct_result' and construction['wall_ns'] > 0
                    state['construct_result'] = construction
                    ack()
                    n = plan['keys']
                    phases = ([('grow', n), ('verify_final', n)] if plan['scenario'] == 'grow'
                              else [('prepare', n), ('verify_prepared', n), ('churn', 6 * n), ('verify_final', 4 * n)])
                    for stage, commands in phases:
                        assert receive() == {'phase': 'ready:' + stage}
                        before = mark('ready.' + stage)
                        released = time.monotonic_ns()
                        ack()
                        assert receive() == {'phase': 'measured:' + stage}
                        arrived = state['barriers'][-1]['received_ns']
                        after = mark('measured.' + stage)
                        ack()
                        row = receive()
                        assert row['kind'] == 'phase_result' and row['stage'] == stage
                        histogram = validate_histogram(raw, stage, row, commands)
                        client_cpu = after['client']['cpu_ns'] - before['client']['cpu_ns']
                        server_cpu = (after['server']['cpu_ns'] - before['server']['cpu_ns']) if server_pid is not None else 0
                        assert client_cpu >= 0 and server_cpu >= 0
                        state['stages'][stage] = {**row, 'histogram': histogram,
                            'observer_release_to_barrier_ns': arrived - released,
                            'client_cpu_ns_total': client_cpu, 'server_cpu_ns_total': server_cpu,
                            'combined_cpu_ns_total': client_cpu + server_cpu,
                            'cpu_ns': (server_cpu if server_pid is not None else client_cpu) / commands,
                            'client_cpu_ns_per_command': client_cpu / commands,
                            'combined_cpu_ns_per_command': (client_cpu + server_cpu) / commands,
                            'cpu_metric_unit': 'ns per declared command; process CPU over the boundary-snapshot window, including phase generation, reply validation and any process work during observer waits'}
                        checkpoint()
                        ack()
                    assert receive() == {'phase': 'complete'}
                    mark('complete')
                    ack()
                    final = receive()
                    assert final == {'kind': 'complete', 'scenario': plan['scenario'], 'keys': n,
                        'pipeline': 16, 'epochs': 3 if plan['scenario'] == 'churn' else 0,
                        'all_phase_commands': sum(commands for _, commands in phases),
                        'final_state_verified': True, 'debug_assertions': False}
                    state['final'] = final
                    state['driver']['exit_code'] = child.wait(timeout=plan['timeout_seconds'])
                    assert state['driver']['exit_code'] == 0
                finally:
                    if child.poll() is None:
                        child.kill()
                        state['driver']['killed_during_cleanup'] = True
                    child.wait()
                    state['driver']['waited'] = True
                    state['driver']['returncode'] = child.returncode
                    state['driver']['spawn_to_reaped_ns'] = time.monotonic_ns() - spawned
                    child.stdin.close()
                    child.stdout.close()
                    state['rusage_after_driver'] = rusage()
                    state['driver_lifetime_cpu_ns'] = rusage_cpu_ns(usage_initial, state['rusage_after_driver'])
                    checkpoint()
        state['server_context_returned'] = True
        state['complete'] = True
    except BaseException as error:
        state['failure'] = {'type': type(error).__name__, 'message': str(error)}
        raise
    finally:
        state['observer_cpu_ns'] = time.process_time_ns() - observer_started
        state['observer_cpu_scope'] = 'This worker process from worker entry to this finally block, before its final accounting/checkpoint. Excludes main plan/input verification, the outer supervisor process and its checkpoints; not whole-cell observer CPU.'
        state['rusage_initial'] = usage_initial
        state['rusage_after_context'] = rusage()
        if 'rusage_after_driver' in state:
            state['server_lifetime_cpu_ns'] = rusage_cpu_ns(state['rusage_after_driver'], state['rusage_after_context'])
        state['all_reaped_children_cpu_ns'] = rusage_cpu_ns(usage_initial, state['rusage_after_context'])
        state['lifetime_cpu_note'] = 'RUSAGE_CHILDREN deltas include initialization, measurement, verification, result/histogram output and teardown; raw ru_maxrss is a maximum, not an additive delta.'
        state['server_exit_note'] = 'The unchanged ordinary.server context waits its child but does not expose its returncode; no synthetic server exit code is reported. Outer owned-group quiescence is required.'
        checkpoint()


def main():
    assert sys.flags.optimize == 0
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--plan', type=Path, required=True)
    parser.add_argument('--expected-plan-sha256', required=True)
    parser.add_argument('--execute', action='store_true')
    parser.add_argument('--child', action='store_true')
    args = parser.parse_args()
    plan = json.loads(args.plan.read_text())
    os.sched_setaffinity(0, plan['host']['observer_cpus'])
    verify_plan(plan, args.expected_plan_sha256, args.plan, not args.child)
    if not args.execute:
        print(json.dumps({'status': 'prepared_not_executed', 'surface': plan['surface'], 'scenario': plan['scenario'],
                          'keys': plan['keys'], 'normal_build_binding_is_external_review': True}))
        return
    output = Path(plan['output']).resolve()
    assert not any(Path(plan[name]['path']).resolve().is_relative_to(output)
                   for name in ['driver'] + (['server'] if plan['surface'] == 'tcp' else []))
    if args.child:
        worker(plan, output)
        return
    output.mkdir(parents=True, exist_ok=False)
    record = {'schema': 'pr158-growth-churn-owned/v1', 'complete': False, 'failure': None,
              'performance_accepted': False, 'plan_sha256': args.expected_plan_sha256}
    def checkpoint():
        save(output / 'owned-execution.json', record)
    checkpoint()
    try:
        owned.run_owned([sys.executable, str(Path(__file__).resolve()), '--plan', str(args.plan.resolve()),
                         '--expected-plan-sha256', args.expected_plan_sha256, '--execute', '--child'],
                        HERE, output, checkpoint, record, time.monotonic() + plan['timeout_seconds'])
        cell = json.loads((output / 'raw/cell.json').read_text())
        assert cell['complete'] and cell['failure'] is None and cell['driver']['returncode'] == 0
        record['complete'] = True
    except BaseException as error:
        record['failure'] = {'type': type(error).__name__, 'message': str(error)}
        raise
    finally:
        checkpoint()


if __name__ == '__main__':
    main()
