#!/usr/bin/env python3
"""One frozen panel, fresh runtimes, no public readiness command before first ACK.

Raw reports stay in per-cell files; the index contains bounded references only.
The independent waited-child CPU ledger covers launch, driver, close and reopen.
It is an alternate total, never added to the Rust phase/process CPU ledger.
"""
import argparse
from contextlib import contextmanager
import json
from pathlib import Path
import socket
import subprocess
import time

from lua_cache_panel import child_cpu, encode, execute, remaining, write
from lua_demand_analyze import load_protocol, plan, smoke_plan, validate_result
from lua_evalsha_ci import read_ready_line
from lua_research import digest, host_counters


def require(condition, message):
    if not condition:
        raise ValueError(message)


def file_ref(path, root):
    path, root = Path(path).resolve(), Path(root).resolve()
    require(path.is_relative_to(root) and path.is_file(), 'report escaped evidence directory')
    return {'path': str(path.relative_to(root)), 'sha256': digest(path), 'bytes': path.stat().st_size}


@contextmanager
def owned_server(binary, data, folder, mode, cpus, deadline, record, *, cold=False):
    """Only the server's stdout establishes readiness; first wire command is real."""
    folder.mkdir(parents=True, exist_ok=False)
    command = ['taskset', '-c', cpus, str(binary), '127.0.0.1:0', '32']
    if mode != 'memory':
        command += [str(data), mode]
    record.update(command=command, mode=mode, status='starting', normal_shutdown=False,
        child_cpu_before=child_cpu(), readiness_public_commands=0, readiness='stdout-listener-line',
        child_cpu_scope='alternate nested family receipt; do not add to complete-cell family CPU')
    process = None
    with (folder / 'server.stderr').open('wb') as errors:
        try:
            remaining(deadline)
            record['before_spawn_ns'] = time.monotonic_ns()
            process = subprocess.Popen(command, stdout=subprocess.PIPE, stderr=errors, cwd=folder)
            record.update(after_spawn_ns=time.monotonic_ns(), pid=process.pid)
            line = read_ready_line(process.stdout, folder, record, remaining(deadline, 20))
            port = int(line.decode().strip().rsplit(' ', 1)[-1].rsplit(':', 1)[1])
            require(0 < port <= 65535, 'owned server reported invalid port')
            record.update(status='ready', port=port, ready_ns=time.monotonic_ns(),
                smaps_after_ready=None if cold else Path(f'/proc/{process.pid}/smaps_rollup').read_text(),
                status_after_ready=None if cold else Path(f'/proc/{process.pid}/status').read_text(),
                ready_memory_observation='deferred_until_business_ack' if cold else 'after_stdout_ready')
            record['spawn_to_stdout_ready_ns'] = record['ready_ns'] - record['before_spawn_ns']
            yield process, port
        except BaseException as error:
            record.update(status='failed', error=repr(error))
            raise
        finally:
            if process is not None:
                early = process.poll()
                record.update(exit_before_shutdown=early, before_shutdown_ns=time.monotonic_ns())
                if early is None:
                    try:
                        record['smaps_before_shutdown'] = Path(f'/proc/{process.pid}/smaps_rollup').read_text()
                        record['status_before_shutdown'] = Path(f'/proc/{process.pid}/status').read_text()
                        require('port' in record, 'owned server did not publish an endpoint')
                        shutdown = encode([b'SHUTDOWN', b'NOW'])
                        record['shutdown_request_hex'] = shutdown.hex()
                        received = bytearray()
                        with socket.create_connection(('127.0.0.1', record['port']), timeout=remaining(deadline, 10)) as stream:
                            stream.sendall(shutdown)
                            while True:
                                stream.settimeout(remaining(deadline, 10))
                                part = stream.recv(65536)
                                if not part:
                                    break
                                received.extend(part)
                                require(len(received) <= 65536, 'unexpected shutdown response')
                        record.update(shutdown_reply_hex=received.hex(), shutdown_eof=True)
                    except BaseException as error:
                        record.update(shutdown_error=repr(error), forced_kill=True)
                        process.kill()
                try:
                    record['exit_code'] = process.wait(timeout=remaining(deadline, 10))
                except (subprocess.TimeoutExpired, TimeoutError):
                    record['forced_kill'] = True
                    process.kill()
                    record['exit_code'] = process.wait(timeout=2)
                record['closed_ns'] = time.monotonic_ns()
                record['shutdown_ns'] = record['closed_ns'] - record['before_shutdown_ns']
                record['normal_shutdown'] = (early is None and record['exit_code'] == 0
                    and record.get('shutdown_eof') is True and record.get('shutdown_reply_hex') == ''
                    and 'shutdown_error' not in record and not record.get('forced_kill'))
                if process.stdout is not None:
                    with (folder / 'server.stdout').open('ab') as output:
                        output.write(process.stdout.read())
                    process.stdout.close()
            record['child_cpu_after'] = child_cpu()
            if record['normal_shutdown'] and record['status'] == 'ready':
                record['status'] = 'closed'
            write(folder / 'server.json', record)
    require(record['normal_shutdown'], 'server did not shut down normally; partial evidence retained')


def identities_for(args, p):
    identities = {name: json.loads(path.read_text()) for name, path in
        [('parent', args.parent_identity), ('peer', args.peer_identity)]}
    for role, identity in identities.items():
        wanted = 'parent' if role == 'parent' or args.comparison == 'AA' else 'candidate'
        require(identity['commit'] == p[wanted + '_commit'] and identity['tree'] == p[wanted + '_tree'],
            'identity does not match frozen panel role')
        for artifact in identity['executables'].values():
            require(digest(artifact['path']) == artifact['sha256'], 'immutable ELF changed')
        gate = identity['public_oracles']
        require(gate['runtime_libraries_match_measured_product'] is True
            and len(gate['executed']) == 2 and all(test['passed'] for test in gate['executed']),
            'same-runtime optimized public oracle gate incomplete')
    require(identities['parent']['common_driver_sources'] == identities['peer']['common_driver_sources'],
        'arms use different driver sources')
    return identities


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for key in ('protocol', 'output', 'data-root', 'parent-identity', 'peer-identity'):
        parser.add_argument('--' + key, type=Path, required=True)
    for key in ('server-cpus', 'driver-cpus'):
        parser.add_argument('--' + key, required=True)
    parser.add_argument('--comparison', choices=('AA', 'AB', 'SMOKE'), required=True)
    parser.add_argument('--global-deadline-ns', type=int, required=True)
    args = parser.parse_args()
    p = load_protocol(args.protocol)
    require(not args.output.exists() and not args.data_root.exists(), 'existing evidence/data cannot be overwritten')
    args.output.mkdir(parents=True)
    args.data_root.mkdir(parents=True)
    identities = identities_for(args, p)
    metadata = {'schema': p['panel_schema'], 'protocol': p, 'comparison': args.comparison,
        'started_ns': time.monotonic_ns(), 'global_deadline_ns': args.global_deadline_ns,
        'identities': identities, 'host_before': host_counters(),
        'memory_scope': 'whole driver/server RSS/PSS, retained observation buffers disclosed; no GC/trim',
        'cpu_scope': 'outer waited-child family and inner unique-process phases are alternate ledgers, never added'}
    if args.comparison == 'SMOKE':
        metadata['scope'] = 'contract-only-no-adoption'
    write(args.output / 'metadata.json', metadata)
    schedule = smoke_plan(p) if args.comparison == 'SMOKE' else plan(p, args.comparison)
    write(args.output / 'plan.json', schedule)
    with (args.output / 'runs.jsonl').open('w') as rows:
        for cell in schedule:
            index = cell['cell']
            folder, data = args.output / f'cell-{index:04d}', args.data_root / f'cell-{index:04d}'
            artifacts = identities[cell['role']]['executables']
            row = {**cell, 'schema': p['row_schema'], 'status': 'running', 'driver_report': None,
                'server': None, 'reopen': None, 'host_before': host_counters()}
            started = time.monotonic_ns()
            deadline_ns = min(started + p['budgets']['case_timeout_seconds'] * 1_000_000_000, args.global_deadline_ns)
            deadline = deadline_ns / 1_000_000_000
            family_before, parent_before = child_cpu(), time.process_time_ns()
            failed = result = recovery = None
            try:
                remaining(deadline)
                data.mkdir()
                cpus = args.server_cpus if cell['path'] == 'embedded' else args.driver_cpus
                command = ['taskset', '-c', cpus, artifacts['driver']['path'],
                    '--path', cell['path'], '--mode', cell['mode'], '--workload', cell['workload'],
                    '--seconds', str(p['settings']['seconds']), '--min-samples', str(p['settings']['min_commands']),
                    '--warmup-samples', str(p['settings']['warmup']), '--shards', '4',
                    '--data-root', str(data), '--label', cell['role']]
                if cell['path'] == 'embedded':
                    result = execute(command, folder, deadline)
                else:
                    row['server'] = {}
                    with owned_server(artifacts['server']['path'], data, folder / 'server', cell['mode'],
                        args.server_cpus, deadline, row['server'], cold=cell['family'] == 'cold') as (process, port):
                        command += ['--addr', f'127.0.0.1:{port}', '--pid', str(process.pid)]
                        result = execute(command, folder, deadline)
                    if cell['mode'] != 'memory':
                        row['reopen'] = {'verified': False, 'server': {}, 'driver_report': None}
                        with owned_server(artifacts['server']['path'], data, folder / 'reopen-server', cell['mode'],
                            args.server_cpus, deadline, row['reopen']['server']) as (process, port):
                            recovery = execute(['taskset', '-c', args.driver_cpus, artifacts['driver']['path'],
                                '--path', 'tcp', '--mode', cell['mode'], '--workload', 'demand_reopen',
                                '--addr', f'127.0.0.1:{port}', '--pid', str(process.pid),
                                '--demand-reopen-case', cell['workload'],
                                '--demand-expected-counter', str(result['terminal']['counter'])],
                                folder / 'reopen-driver', deadline)
                            require(recovery.get('verified') is True and recovery['terminal'] == result['terminal'],
                                'durable normal reopen differs from acknowledged state')
                            row['reopen'].update(verified=True,
                                driver_report=file_ref(folder / 'reopen-driver/driver.stdout', args.output))
                remaining(deadline)
                row['status'] = 'ok'
            except BaseException as error:
                row.update(status='partial', error=repr(error),
                    timed_out=isinstance(error, (subprocess.TimeoutExpired, TimeoutError)))
                failed = error
            finally:
                finished = time.monotonic_ns()
                row['cell_lifecycle'] = {'start_ns': started, 'end_ns': finished, 'wall_ns': finished - started,
                    'children_cpu_before': family_before, 'children_cpu_after': child_cpu(),
                    'parent_cpu_before_ns': parent_before, 'parent_cpu_after_ns': time.process_time_ns()}
                row['host_after'] = host_counters()
                if (folder / 'driver.stdout').is_file():
                    row['driver_report'] = file_ref(folder / 'driver.stdout', args.output)
                if (folder / 'reopen-driver/driver.stdout').is_file() and row['reopen'] is not None:
                    row['reopen']['driver_report'] = file_ref(folder / 'reopen-driver/driver.stdout', args.output)
                if failed is None:
                    try:
                        validate_result(row, result, p, recovery)
                    except BaseException as error:
                        row.update(status='partial', error=repr(error)); failed = error
                rows.write(json.dumps(row) + '\n')
                rows.flush()
                print(json.dumps({key: row[key] for key in
                    ('cell', 'status', 'family', 'block', 'rep', 'path', 'mode', 'workload', 'role')}), flush=True)
                # Release this cell's raw 30000-row table before the next cell.
                result = recovery = None
            if failed is not None:
                write(args.output / 'partial.json', {'status': 'partial', 'failed_cell': index,
                    'error': repr(failed), 'finished_ns': time.monotonic_ns(),
                    'global_deadline_ns': args.global_deadline_ns, 'no_retry': True})
                raise failed
    identities_for(args, p)
    complete = {'status': 'complete', 'cells': len(schedule),
        'finished_ns': time.monotonic_ns(), 'host_after': host_counters(), 'no_retry': True}
    if args.comparison == 'SMOKE':
        complete.update(scope='contract-only-no-adoption', no_adoption=True)
    write(args.output / 'complete.json', complete)
    return 0


if __name__ == '__main__':
    raise SystemExit(main())
