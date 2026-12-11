#!/usr/bin/env python3
"""Serial paired driver runs; retain every outcome and raw measurement.

Configuration has roles (driver/server binary paths) and cases with kind
native/json/service/tcp_pipeline/field, args, and optional service surface
embedded/tcp/write/sync. tcp_pipeline additionally requires clients and pipeline.
An A/A configuration maps both role names to the identical binaries.
"""
import argparse
from datetime import datetime, timezone
import fcntl
import hashlib
import json
import os
from pathlib import Path
import platform
import select
import subprocess
import time


def digest(path):
    with open(path, 'rb') as source:
        return hashlib.file_digest(source, 'sha256').hexdigest()


def process(pid):
    root = Path('/proc') / str(pid)
    stat_read_before = time.monotonic_ns()
    fields = (root / 'stat').read_text().split(') ', 1)[1].split()
    status = {'stat_read_before_ns': stat_read_before,
              'stat_read_after_ns': time.monotonic_ns(),
              'starttime_ticks': int(fields[19])}
    for line in (root / 'status').read_text().splitlines():
        key, _, value = line.partition(':')
        if key in ('VmRSS', 'VmHWM'):
            status[key] = int(value.split()[0])
    for line in (root / 'smaps_rollup').read_text().splitlines():
        if line.startswith('Pss:'):
            status['Pss'] = int(line.split()[1])
    status['cpu_ticks'] = int(fields[11]) + int(fields[12])
    status['monotonic_ns'] = time.monotonic_ns()
    return status


def host_cpu():
    return [int(v) for v in Path('/proc/stat').read_text().splitlines()[0].split()[1:]]


def line(child, timeout=120, observations=None):
    readable, _, _ = select.select([child.stdout], [], [], timeout)
    if not readable:
        raise TimeoutError('driver did not reach its next output barrier')
    value = child.stdout.readline()
    if observations is not None:
        observations.append(value)
    if not value:
        raise RuntimeError(f'driver exited before barrier (status={child.poll()})')
    return json.loads(value)


def resume(child):
    child.stdin.write('\n')
    child.stdin.flush()


def stop(child):
    if child is not None and child.poll() is None:
        child.terminate()
        try:
            child.wait(timeout=10)
        except subprocess.TimeoutExpired:
            child.kill()
            child.wait()


def measurement_metrics(measured):
    operations = measured.get('operations', measured.get('ops'))
    if not isinstance(operations, int) or operations <= 0 or measured['elapsed_ns'] <= 0:
        raise RuntimeError('nonpositive operation count or elapsed duration')
    if not measured.get('all_replies_verified', measured.get('verified', False)):
        raise RuntimeError('driver did not confirm measured replies')
    histogram = measured['histogram']
    native = isinstance(histogram, dict)
    bins = histogram['nonzero_buckets'] if native else histogram
    if sum(count for _, count in bins) != operations:
        raise RuntimeError('histogram count differs from measured operations')
    if native and histogram['count'] != operations:
        raise RuntimeError('reported histogram count differs from operations')
    indices = [index for index, _ in bins]
    if indices != sorted(set(indices)) or any(index < 0 or count <= 0 for index, count in bins):
        raise RuntimeError('invalid histogram bucket order or count')
    rank = (operations * 99 + 99) // 100
    for index, count in bins:
        rank -= count
        if rank > 0:
            continue
        if native:
            if index >= 256 + 56 * 128:
                raise RuntimeError('native histogram bucket exceeds its declared bound')
            if index < 256:
                lower = upper = index
            else:
                shift, mantissa = (index - 256) // 128 + 1, (index - 256) % 128 + 128
                lower, upper = mantissa << shift, ((mantissa + 1) << shift) - 1
            if (lower, upper) != (histogram['p99_ns_lower'], histogram['p99_ns_upper']):
                raise RuntimeError('native P99 does not match raw histogram')
        else:
            if index >= 64 * 1024:
                raise RuntimeError('service histogram bucket exceeds its declared bound')
            shift = max(0, index // 1024 - 1)
            lower = (index - shift * 1024) << shift
            upper = lower | ((1 << shift) - 1)
            if upper != measured['p99_ns']:
                raise RuntimeError('service P99 does not match raw histogram')
        return operations, lower, upper
    raise RuntimeError('histogram contains no percentile sample')


def one(role, case, milliseconds, logs, label, evidence):
    server = driver = None
    raw_output = []
    stdout_path = logs / (label + '.stdout')
    evidence.update(stdout_path=str(stdout_path), stderr_path=str(logs / (label + '.stderr')))
    with (logs / (label + '.stderr')).open('w') as errors:
        try:
            kind = case['kind']
            if kind in ('service', 'tcp_pipeline'):
                surface = 'tcp' if kind == 'tcp_pipeline' else case.get('surface', 'embedded')
                address = '-'
                if surface == 'tcp':
                    server = subprocess.Popen([role['server'], '127.0.0.1:0', '32'],
                        stdout=subprocess.PIPE, stderr=errors, text=True)
                    readable, _, _ = select.select([server.stdout], [], [], 30)
                    if not readable:
                        raise TimeoutError('server did not announce its listener')
                    address = server.stdout.readline().strip()
                    evidence['listener'] = address
                    if not address.startswith('127.0.0.1:'):
                        raise RuntimeError('unexpected listener: ' + address)
                elif surface in ('write', 'sync'):
                    address = str((logs / (label + '.store')).resolve())
                    evidence['store_path'] = address
                elif surface != 'embedded':
                    raise RuntimeError('unsupported service surface: ' + surface)
                if kind == 'tcp_pipeline':
                    command = [role[kind], address, case['plan'], str(case['clients']),
                               str(case['pipeline']), str(milliseconds)]
                else:
                    command = [role['service'], surface, address, case['plan'], str(milliseconds)]
            else:
                if kind == 'field':
                    if len(case.get('args', [])) != 5 or case['args'][0] not in ('query', 'refresh', 'rebuild'):
                        raise ValueError('field requires mode, n, dim, fields, source; duration is appended by run.py')
                command = [role[kind], *map(str, case['args']), str(milliseconds)]
            evidence['command'] = command
            driver = subprocess.Popen(command, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                      stderr=errors, text=True, bufsize=1)
            evidence['driver_pid'] = driver.pid
            ready = line(driver, observations=raw_output)
            evidence['ready'] = ready
            if ready.get('event') != 'ready':
                raise RuntimeError('not a ready barrier: ' + repr(ready))
            observed = server.pid if server is not None else driver.pid
            before, host_before = process(observed), host_cpu()
            evidence.update(observed_pid=observed, before=before, host_cpu_before=host_before)
            driver_before = process(driver.pid) if server is not None else None
            evidence['driver_before'] = driver_before
            resume(driver)
            measured = line(driver, timeout=max(30, milliseconds / 1000 + 10), observations=raw_output)
            evidence['measured'] = measured
            after, host_after = process(observed), host_cpu()
            evidence.update(after=after, host_cpu_after=host_after)
            driver_after = process(driver.pid) if server is not None else None
            evidence['driver_after'] = driver_after
            if measured.get('event') != 'measured':
                raise RuntimeError('not a measured barrier: ' + repr(measured))
            resume(driver)
            driver.stdin.close()
            driver.stdin = None
            tail, _ = driver.communicate(timeout=30)
            raw_output.append(tail)
            evidence.update(tail=tail, returncode=driver.returncode)
            if driver.returncode:
                raise RuntimeError(f'driver exited {driver.returncode}')
            if kind in ('service', 'json', 'tcp_pipeline', 'field'):
                final = [json.loads(value) for value in tail.splitlines() if value.strip()]
                if not final or final[-1].get('event') != 'done' or final[-1].get('verified') is not True:
                    raise RuntimeError('missing verified post-measurement completion')
                if kind == 'field':
                    final_event = final[-1]
                    if final_event.get('operations') != measured.get('operations') or final_event.get('full_field_document_matrix_verified') is not True:
                        raise RuntimeError('field completion does not verify the measured operation count and full matrix')
                    evidence['field_completion'] = final_event
            if ready.get('response_digests') != measured.get('response_digests'):
                raise RuntimeError('response identity changed within one measured run')
            operations, p99_lower, p99 = measurement_metrics(measured)
            if before['starttime_ticks'] != after['starttime_ticks']:
                raise RuntimeError('observed process identity changed')
            cpu_delta_ticks = after['cpu_ticks'] - before['cpu_ticks']
            if cpu_delta_ticks < 0:
                raise RuntimeError('process CPU counter went backwards')
            tick_ns = 1e9 / os.sysconf('SC_CLK_TCK')
            cpu_ns = cpu_delta_ticks * tick_ns
            client_cpu = None
            if driver_before is not None:
                if driver_before['starttime_ticks'] != driver_after['starttime_ticks']:
                    raise RuntimeError('driver process identity changed')
                client_delta = driver_after['cpu_ticks'] - driver_before['cpu_ticks']
                if client_delta < 0:
                    raise RuntimeError('driver CPU counter went backwards')
                client_cpu = client_delta * tick_ns / operations
            return {'command': command, 'ready': ready, 'measured': measured, 'tail': tail,
                    'before': before, 'after': after, 'host_cpu_before': host_before,
                    'host_cpu_after': host_after, 'cpu_ns_per_op': cpu_ns / operations,
                    'ops_per_second': operations * 1e9 / measured['elapsed_ns'],
                    'p99_ns': p99, 'p99_ns_lower': p99_lower,
                    'rss_kib': after['VmRSS'], 'pss_kib': after['Pss'],
                    'cpu_delta_ticks': cpu_delta_ticks, 'cpu_tick_ns': tick_ns,
                    'client_cpu_ns_per_op': client_cpu,
                    'client_rss_kib': driver_after['VmRSS'] if driver_after else None,
                    'client_pss_kib': driver_after['Pss'] if driver_after else None,
                    'cpu_two_sample_resolution_ns_per_op': 2 * tick_ns / operations,
                    'cpu_interval': 'ready barrier to measured report, including bounded reporting cost and barrier overhead',
                    'memory_interval': 'after measured report, before post-run checks and teardown',
                    'cpu_scope': 'server process' if server is not None else 'driver and embedded engine',
                    'verified': True}
        finally:
            stop(driver)
            stop(server)
            stdout_path.write_text(''.join(raw_output))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--config', type=Path, required=True)
    parser.add_argument('--output', type=Path, required=True)
    parser.add_argument('--repetitions', type=int, default=4)
    parser.add_argument('--milliseconds', type=int, default=1500)
    parser.add_argument('--lock-path', type=Path,
                        default=Path('/workspace/scratch/pr158-coordination/heavy.lock'),
                        help='cooperative exclusive lock; use a runner-private path only on a separate host')
    args = parser.parse_args()
    if args.repetitions < 1 or args.milliseconds < 1:
        parser.error('repetitions and milliseconds must be positive')
    lock = args.lock_path.open('a')
    fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
    config = json.loads(args.config.read_text())
    roles = list(config['roles'])
    if len(roles) != 2:
        parser.error('each panel compares exactly two roles, including A/A aliases')
    args.output.mkdir(parents=True, exist_ok=False)
    logs = args.output / 'logs'
    logs.mkdir()
    plan = []
    for repetition in range(args.repetitions):
        for offset, case in enumerate(config['cases']):
            order = roles if (repetition + offset) % 2 == 0 else roles[::-1]
            for role in order:
                plan.append({'repetition': repetition, 'case': case, 'role': role})
    identity = {'created_at': datetime.now(timezone.utc).isoformat(), 'config': config,
                'config_sha256': digest(args.config), 'script_sha256': digest(__file__),
                'repetitions': args.repetitions, 'milliseconds': args.milliseconds,
                'hostname': platform.node(), 'uname': platform.uname()._asdict(),
                'boot_id': Path('/proc/sys/kernel/random/boot_id').read_text().strip(),
                'affinity': sorted(os.sched_getaffinity(0)), 'clock_ticks': os.sysconf('SC_CLK_TCK'),
                'binaries': {role: {k: {'path': v, 'sha256': digest(v)} for k, v in paths.items()}
                             for role, paths in config['roles'].items()},
                'plans': {case['plan']: digest(case['plan']) for case in config['cases'] if 'plan' in case},
                'schedule': plan, 'lock': str(args.lock_path.resolve()),
                'scope': 'serial cooperative lock; external host isolation is not proven; CPU uses process ticks'}
    (args.output / 'identity.json').write_text(json.dumps(identity, indent=2) + '\n')
    response_references = {}
    with (args.output / 'runs.jsonl').open('w') as out:
        for ordinal, item in enumerate(plan):
            row = {'ordinal': ordinal, **item, 'started_at': datetime.now(timezone.utc).isoformat()}
            label = f"{ordinal:03}-{item['case']['label']}-{item['role']}"
            try:
                row.update(one(config['roles'][item['role']], item['case'], args.milliseconds, logs, label, row))
                ready = row['ready']
                if 'response_digests' in ready:
                    case_key = json.dumps(item['case'], sort_keys=True)
                    observed_identity = {key: ready.get(key) for key in
                                         ('query_digest', 'response_digests', 'response_counts')}
                    previous = response_references.setdefault(case_key,
                        {'ordinal': ordinal, 'role': item['role'], 'identity': observed_identity})
                    row['response_identity_reference'] = previous
                    if observed_identity != previous['identity']:
                        raise RuntimeError('response identities differ between roles or repetitions')
            except Exception as error:
                row.update(verified=False, error=repr(error))
                out.write(json.dumps(row) + '\n')
                out.flush()
                raise
            out.write(json.dumps(row) + '\n')
            out.flush()
            print(json.dumps({k: row[k] for k in ('ordinal', 'role', 'ops_per_second', 'p99_ns', 'verified')}), flush=True)


if __name__ == '__main__':
    main()
