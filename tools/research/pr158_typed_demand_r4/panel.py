#!/usr/bin/env python3
"""D12 source/plan adapter; the original cell execution body is unchanged."""
import argparse
import json
from pathlib import Path
import subprocess
import time
from types import SimpleNamespace
import common as c
import qualification
from lua_demand_panel import owned_server, file_ref
from lua_cache_panel import child_cpu, execute, remaining, write
from lua_demand_analyze import validate_result, require
from lua_research import host_counters


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--plan', type=Path, required=True)
    parser.add_argument('--plan-sha256', required=True)
    parser.add_argument('--comparison', choices=('SMOKE','AA','AB'), required=True)
    given = parser.parse_args()
    plan_, proof = qualification.validate_launch(given.plan, given.plan_sha256, given.comparison)
    args = SimpleNamespace(comparison=given.comparison,
        output=Path(plan_['output'])/c.panel_name(given.comparison),
        data_root=Path(plan_['storage'])/('data-'+given.comparison.lower()),
        server_cpus=','.join(map(str,plan_['cpu_topology']['server_cpus'])),
        driver_cpus=','.join(map(str,plan_['cpu_topology']['driver_cpus'])),
        global_deadline_ns=plan_['deadline_ns'])
    p = c.protocol()
    require(not args.output.exists() and not args.data_root.exists(), 'existing evidence/data cannot be overwritten')
    args.output.mkdir(parents=True)
    args.data_root.mkdir(parents=True)
    identities = qualification.identities(proof, args.comparison, rehash=True)
    metadata = {'schema': c.PANEL_SCHEMA, 'protocol': p, 'comparison': args.comparison,
        'qualification_sha256': plan_['qualification_sha256'], 'plan_sha256': given.plan_sha256,
        'started_ns': time.monotonic_ns(), 'global_deadline_ns': args.global_deadline_ns,
        'identities': identities, 'host_before': host_counters(),
        'memory_scope': 'whole driver/server RSS/PSS, retained observation buffers disclosed; no GC/trim',
        'cpu_scope': 'outer waited-child family and inner unique-process phases are alternate ledgers, never added'}
    if args.comparison == 'SMOKE':
        metadata['scope'] = 'contract-only-no-adoption'
    write(args.output / 'metadata.json', metadata)
    schedule = c.schedule(p, args.comparison)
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
    qualification.identities(proof, args.comparison, rehash=True)
    complete = {'status': 'complete', 'cells': len(schedule),
        'finished_ns': time.monotonic_ns(), 'host_after': host_counters(), 'no_retry': True}
    if args.comparison == 'SMOKE':
        complete.update(scope='contract-only-no-adoption', no_adoption=True)
    write(args.output / 'complete.json', complete)
    return 0


if __name__ == '__main__':
    raise SystemExit(main())
