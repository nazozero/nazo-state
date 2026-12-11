#!/usr/bin/env python3
"""Run the frozen public cache cases serially, including their whole lifecycle.

The Rust driver owns all workload commands and reply verification. Python owns
process isolation, readiness and shutdown controls, the single-cell deadline,
and the independent process-family CPU ledger. Partial cells are never retried.
"""
import argparse
from contextlib import contextmanager
import json
import os
from pathlib import Path
import resource
import socket
import subprocess
import time

from lua_cache_analyze import load_protocol, plan, require, validate_result
from lua_evalsha_ci import read_ready_line
from lua_evalsha_gate import response
from lua_research import digest, host_counters


def write(path, value):
    Path(path).write_text(json.dumps(value, indent=2, sort_keys=True) + '\n')


def child_cpu():
    usage = resource.getrusage(resource.RUSAGE_CHILDREN)
    return {'user_seconds': usage.ru_utime, 'system_seconds': usage.ru_stime}


def remaining(deadline, limit=None):
    left = deadline - time.monotonic()
    if left <= 0:
        raise TimeoutError('frozen 180-second whole-cell deadline expired')
    return min(left, limit) if limit is not None else left


def encode(args):
    result = b'*' + str(len(args)).encode() + b'\r\n'
    for arg in args:
        result += b'$' + str(len(arg)).encode() + b'\r\n' + arg + b'\r\n'
    return result


def one(port, args, deadline):
    with socket.create_connection(('127.0.0.1', port), timeout=remaining(deadline, 10)) as stream:
        stream.sendall(encode(args))
        received = bytearray()
        while True:
            stream.settimeout(remaining(deadline, 10))
            part = stream.recv(65536)
            require(part, 'EOF before complete public control reply')
            received.extend(part)
            require(len(received) <= 16 * 1024 * 1024, 'control reply exceeded bound')
            try:
                return response(bytes(received)), bytes(received)
            except ValueError as error:
                if not any(word in str(error) for word in ('truncated', 'partial')):
                    raise


@contextmanager
def owned_server(binary, data, folder, mode, cpus, deadline, record):
    """No server shares data, CPUs with its driver, or lifetime with another cell."""
    folder.mkdir(parents=True, exist_ok=False)
    cmd = ['taskset', '-c', cpus, str(binary), '127.0.0.1:0', '32']
    if mode != 'memory':
        cmd += [str(data), mode]
    record.update(command=cmd, mode=mode, status='starting', normal_shutdown=False,
        child_cpu_before=child_cpu(),
        child_cpu_scope='all direct child processes reaped in this server lifetime; includes its driver, never add this to cell family CPU')
    process = None
    with (folder / 'server.stderr').open('wb') as errors:
        try:
            remaining(deadline)
            record['before_spawn_ns'] = time.monotonic_ns()
            process = subprocess.Popen(cmd, stdout=subprocess.PIPE, stderr=errors, cwd=folder)
            record.update(after_spawn_ns=time.monotonic_ns(), pid=process.pid)
            first = read_ready_line(process.stdout, folder, record, remaining(deadline, 20))
            port = int(first.decode().strip().rsplit(' ', 1)[-1].rsplit(':', 1)[1])
            pong, raw = one(port, [b'PING'], deadline)
            require(pong == ('simple', b'PONG'), 'startup PING mismatch')
            record.update(status='ready', port=port, ping_reply_hex=raw.hex(), ready_ns=time.monotonic_ns(),
                smaps_after_ready=Path(f'/proc/{process.pid}/smaps_rollup').read_text(),
                status_after_ready=Path(f'/proc/{process.pid}/status').read_text())
            record['spawn_to_public_ready_ns'] = record['ready_ns'] - record['before_spawn_ns']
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
                        require('port' in record, 'owned server has no verified endpoint')
                        shutdown = encode([b'SHUTDOWN', b'NOW'])
                        record['shutdown_request_hex'] = shutdown.hex()
                        reply = bytearray()
                        with socket.create_connection(('127.0.0.1', record['port']), timeout=remaining(deadline, 10)) as stream:
                            stream.sendall(shutdown)
                            while True:
                                stream.settimeout(remaining(deadline, 10))
                                part = stream.recv(65536)
                                if not part:
                                    break
                                reply.extend(part)
                                require(len(reply) <= 65536, 'unexpected shutdown bytes')
                        record.update(shutdown_reply_hex=reply.hex(), shutdown_eof=True)
                    except BaseException as error:
                        record.update(shutdown_error=repr(error), forced_kill=True)
                        process.kill()
                try:
                    record['exit_code'] = process.wait(timeout=remaining(deadline, 10))
                except (subprocess.TimeoutExpired, TimeoutError):
                    record['forced_kill'] = True
                    process.kill()
                    # Emergency cleanup after a failed deadline is recorded,
                    # never counted as a successfully completed 180s cell.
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
    require(record['normal_shutdown'], 'server did not close normally; partial evidence retained')


def execute(command, folder, deadline):
    folder.mkdir(parents=True, exist_ok=True)
    receipt = {'command': command, 'started_ns': time.monotonic_ns(), 'child_cpu_before': child_cpu()}
    try:
        with (folder / 'driver.stdout').open('wb') as stdout, (folder / 'driver.stderr').open('wb') as stderr:
            result = subprocess.run(command, stdout=stdout, stderr=stderr, timeout=remaining(deadline))
        receipt['exit_code'] = result.returncode
        require(result.returncode == 0, 'Rust driver failed; raw replies/progress retained')
        body = json.loads((folder / 'driver.stdout').read_text())
        require(body.get('status') == 'ok', 'Rust driver did not complete')
        return body
    except BaseException as error:
        receipt.update(error=repr(error), timed_out=isinstance(error, (subprocess.TimeoutExpired, TimeoutError)))
        raise
    finally:
        receipt.update(finished_ns=time.monotonic_ns(), child_cpu_after=child_cpu())
        for name in ('driver.stdout', 'driver.stderr'):
            path = folder / name
            if path.exists():
                receipt[name] = {'sha256': digest(path), 'bytes': path.stat().st_size}
        write(folder / 'command.json', receipt)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for key in ('protocol', 'output', 'data-root', 'parent-identity', 'peer-identity'):
        parser.add_argument('--' + key, type=Path, required=True)
    parser.add_argument('--server-cpus', required=True)
    parser.add_argument('--driver-cpus', required=True)
    parser.add_argument('--comparison', choices=('AA', 'AB'), required=True)
    args = parser.parse_args()
    p = load_protocol(args.protocol)
    require(not args.output.exists() and not args.data_root.exists(), 'output/data exists; no overwriting evidence')
    args.output.mkdir(parents=True)
    args.data_root.mkdir(parents=True)
    identities = {name: json.loads(path.read_text()) for name, path in
        [('parent', args.parent_identity), ('peer', args.peer_identity)]}
    for name, identity in identities.items():
        wanted = p['parent_commit'] if name == 'parent' or args.comparison == 'AA' else p['candidate_commit']
        require(identity['commit'] == wanted, 'artifact commit differs from frozen role')
        for item in identity['executables'].values():
            require(digest(item['path']) == item['sha256'], 'immutable executable changed')
    require(identities['parent']['common_driver_sources'] == identities['peer']['common_driver_sources'],
        'arms have different complete driver sources')
    metadata = {'schema': 'pr158.lua-cache-panel.v1', 'protocol': p, 'comparison': args.comparison,
        'started_ns': time.monotonic_ns(),
        'identities': identities,
        'arguments': {key: str(value) if isinstance(value, Path) else value for key, value in vars(args).items()},
        'host_before': host_counters(),
        'memory_scope': 'whole processes; Rust reports its retained observation buffers; no RSS subtraction, GC, trim or private cache capacity',
        'cpu_scope': 'cell child-family ledger counts each process once; inner phase CPU is an alternate decomposition, never added to the family total'}
    write(args.output / 'metadata.json', metadata)
    schedule = plan(p)
    write(args.output / 'plan.json', schedule)
    with (args.output / 'runs.jsonl').open('w') as rows:
        for cell in schedule:
            index = cell['cell']
            folder = args.output / f'cell-{index:04d}'
            data = args.data_root / f'cell-{index:04d}'
            data.mkdir()
            role = identities[cell['role']]['executables']
            row = {**cell, 'status': 'running', 'result': None, 'server': None, 'reopen': None,
                'host_before': host_counters()}
            started = time.monotonic_ns()
            deadline = time.monotonic() + p['case_timeout_seconds']
            family_before = child_cpu()
            parent_before = time.process_time_ns()
            failed = None
            try:
                driver_cpus = args.server_cpus if cell['path'] == 'embedded' else args.driver_cpus
                command = ['taskset', '-c', driver_cpus, role['driver']['path'],
                    '--path', cell['path'], '--mode', cell['mode'], '--workload', cell['workload'],
                    '--seconds', str(p['seconds_per_cell']), '--min-samples', str(p['min_samples_per_cell']),
                    '--warmup-samples', str(p['warmup_samples']), '--shards', '4',
                    '--data-root', str(data), '--label', cell['role']]
                if cell['path'] == 'embedded':
                    row['result'] = execute(command, folder, deadline)
                else:
                    row['server'] = {}
                    with owned_server(role['server']['path'], data, folder / 'server', cell['mode'],
                        args.server_cpus, deadline, row['server']) as (process, port):
                        command += ['--addr', f'127.0.0.1:{port}', '--pid', str(process.pid)]
                        row['result'] = execute(command, folder, deadline)
                    if cell['mode'] != 'memory':
                        row['reopen'] = {'verified': False, 'server': {}}
                        with owned_server(role['server']['path'], data, folder / 'reopen-server', cell['mode'],
                            args.server_cpus, deadline, row['reopen']['server']) as (process, port):
                            recovered = execute(['taskset', '-c', args.driver_cpus, role['driver']['path'],
                                '--path', 'tcp', '--mode', cell['mode'], '--workload', 'cache_reopen',
                                '--addr', f'127.0.0.1:{port}', '--pid', str(process.pid),
                                '--cache-expected-counter', str(row['result']['expected_counter'])],
                                folder / 'reopen-driver', deadline)
                            require(recovered.get('public_get_verified') is True
                                and recovered.get('observed_counter') == row['result']['expected_counter'],
                                'acknowledged native writes differ after normal reopen')
                            row['reopen'].update(result=recovered, verified=True, reply_hex=recovered['reply_hex'])
                remaining(deadline)
                row['status'] = 'ok'
            except BaseException as error:
                row.update(status='partial', error=repr(error),
                    timed_out=isinstance(error, (subprocess.TimeoutExpired, TimeoutError)))
                failed = error
            finally:
                row['cell_lifecycle'] = {'wall_ns': time.monotonic_ns() - started,
                    'children_cpu_before': family_before, 'children_cpu_after': child_cpu(),
                    'parent_cpu_before_ns': parent_before, 'parent_cpu_after_ns': time.process_time_ns()}
                row['host_after'] = host_counters()
                # Validation is outside the cell timer but before any next
                # cell. An invalid receipt remains raw evidence, never a retry.
                if failed is None:
                    try:
                        validate_result(row, p)
                    except BaseException as error:
                        row.update(status='partial', error=repr(error)); failed = error
                rows.write(json.dumps(row) + '\n')
                rows.flush()
                print(json.dumps({'cell': index, 'status': row['status'], 'block': cell['block'],
                    'path': cell['path'], 'mode': cell['mode'], 'workload': cell['workload'], 'role': cell['role']}), flush=True)
            if failed is not None:
                write(args.output / 'partial.json', {'status': 'partial', 'failed_cell': index,
                    'error': repr(failed), 'no_retry': True, 'host_after': host_counters()})
                raise failed
    for identity in identities.values():
        for item in identity['executables'].values():
            require(digest(item['path']) == item['sha256'], 'immutable executable changed during panel')
    write(args.output / 'complete.json', {'status': 'complete', 'cells': len(schedule),
        'host_after': host_counters(), 'no_retry': True, 'finished_ns': time.monotonic_ns()})
    return 0


if __name__ == '__main__':
    raise SystemExit(main())
