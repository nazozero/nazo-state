"""Run randomized paired Lua recovery r1 cells; preserve cold, warm, and reopen evidence."""
import argparse
from collections import Counter
import contextlib
import json
import os
from pathlib import Path
import random
import re
import shutil
import signal
import subprocess
import sys
import tempfile
import time

from service_launch import server as budgeted_server

# Use the exact audited R4 manifest reader for the three pinned full builds.
# This remains a separately identified measurement adapter; exact default-CGU1
# normal artifacts and their source_hashes are preserved without normalization.
MEASUREMENT_HERE = Path(__file__).resolve().parent
BUILDER_DIRECTORY = MEASUREMENT_HERE.parent / 'builder'
sys.path.insert(0, str(BUILDER_DIRECTORY))
from common import (HERE, VERSION, COMPATIBILITY_POLICY, check_manifest, check_script_digests,
                    comparison_contract, digest, frozen, hashes, write_json)


def measurement_hashes():
    return {name: digest(MEASUREMENT_HERE / name)
            for name in ('run.py', 'service_launch.py')}


def snapshot(original, pid):
    row = original.sample(pid)
    names = []
    for task in Path(f'/proc/{pid}/task').iterdir():
        try:
            names.append((task / 'comm').read_text().strip())
        except FileNotFoundError:
            # A transient thread can exit between the directory and comm reads.
            pass
    row['thread_names'] = sorted(names)
    row['thread_count'] = len(names)
    row['observed_monotonic_ns'] = time.monotonic_ns()
    return row


def bounds(args, case, clients):
    width, keys, pipeline = (case[name] for name in ('value_bytes', 'keys', 'pipeline'))
    key_bound = max(case['key_bytes'], 11)
    # Full rewritten values, irrespective of candidate-specific patch savings.
    write_unit = keys * (width + key_bound + 512) + 512
    preparation = (HERE / 'library.lua').stat().st_size + 8192 if case['method'] == 'fcall' else 0
    setup = write_unit + 4096
    fixed = setup + preparation + (write_unit * (1 + 4 * pipeline)
                                   if case['workload'] in ('write_read', 'set_value') else 0)
    batch = write_unit * pipeline if case['workload'] in ('write_read', 'set_value') else 0
    cap = args.max_batches
    budget = args.max_wal_mib * 1024 * 1024
    if case['mode'] != 'memory':
        if budget // clients <= fixed + batch:
            raise ValueError('WAL budget cannot cover setup, cold call, warmup and one warm batch')
        if batch:
            cap = min(cap, (budget // clients - fixed) // batch)
        if shutil.disk_usage(args.storage).free < budget + 64 * 1024 * 1024:
            raise RuntimeError('insufficient free storage for the declared WAL budget')
    return dict(batch_cap_per_client=cap, wal_budget_bytes=budget,
                wal_setup_bound_per_client=setup,
                wal_preparation_bound_per_client=preparation,
                wal_fixed_bound_per_client=fixed,
                wal_bound_per_batch_per_client=batch)


def run_cell(args, original, manifest, wire, case, role, block, output):
    tcp = case['surface'].startswith('tcp')
    clients = 4 if case['surface'] == 'tcp4' else 1
    binary = wire if tcp else manifest['binaries']['commands-driver']['path']
    limits = bounds(args, case, clients)
    destination = output / 'cells' / f'{block:04d}-{role}-{case["id"]}'
    destination.mkdir(parents=True, exist_ok=False)
    with tempfile.TemporaryDirectory(dir=args.storage) as temporary:
        directory = Path(temporary)
        (directory / 'hist').mkdir()
        knobs = [dict(OWNER=f'c{i}:', KEYS=str(case['keys']),
                      VALUE_BYTES=str(case['value_bytes']), KEY_BYTES=str(case['key_bytes']),
                      PIPELINE=str(case['pipeline']), LEADER='1' if i == 0 else '0',
                      BATCH_LIMIT=str(limits['batch_cap_per_client']),
                      REQUEST_BYTE_LIMIT=str(args.max_request_mib * 1024 * 1024),
                      MIN_BATCHES=str(args.min_batches), MAX_MS=str(args.max_ms),
                      COMMAND_API='request' if case['surface'] == 'request' else 'command',
                      HISTOGRAM=str(directory / 'hist' / str(i))) for i in range(clients)]
        environments = [dict(os.environ, **values) for values in knobs]
        rows, commands, resources, phase_wall_ns = [], [], {}, {}
        write_json(destination / 'request.json', dict(case=case, role=role, block=block,
                                                     knobs=knobs, limits=limits))
        try:
            service = (budgeted_server(manifest['binaries']['server']['path'], case['mode'],
                                       args.server_cpus, directory, clients,
                                       destination / 'server-initial.json')
                       if tcp else contextlib.nullcontext((None, None, case['mode'])))
            service_start = time.monotonic_ns()
            with service as (port, server_pid, effective):
                service_startup_wall_ns = time.monotonic_ns() - service_start if tcp else None
                children, logs = [], []
                protocol = (destination / 'protocol.jsonl').open('w')

                def receive(child, index):
                    value = original.read_result(child, args.timeout)
                    print(json.dumps(dict(client=index, value=value)), file=protocol, flush=True)
                    return value

                def phase(name):
                    for index, child in enumerate(children):
                        value = receive(child, index)
                        if value != {'phase': name}:
                            raise ValueError(f'expected {name} from client {index}: {value}')

                def release(name):
                    for child in children:
                        child.stdin.write(name + '\n')
                        child.stdin.flush()

                try:
                    driver_start = time.monotonic_ns()
                    for index in range(clients):
                        command = [str(binary), 'tcp' if tcp else case['mode'],
                                   str(port) if tcp else str(directory), case['method'],
                                   case['workload'], str(args.ms)]
                        commands.append(command)
                        log = (destination / f'driver-{index}.log').open('w')
                        logs.append(log)
                        pins = [args.client_cpus[index % len(args.client_cpus)]] if tcp else args.server_cpus
                        children.append(subprocess.Popen(command, env=environments[index],
                            stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=log,
                            text=True, bufsize=1,
                            preexec_fn=lambda pins=pins: os.sched_setaffinity(0, pins)))
                    write_json(destination / 'commands.json', commands)
                    pid = server_pid or children[0].pid
                    phase('prepare_ready')
                    driver_setup_wall_ns = time.monotonic_ns() - driver_start
                    resources['prepare_ready'] = snapshot(original, pid)
                    start = time.monotonic_ns()
                    release('prepare')
                    phase('prepared')
                    phase_wall_ns['preparation'] = time.monotonic_ns() - start
                    resources['prepared'] = snapshot(original, pid)
                    start = time.monotonic_ns()
                    release('first')
                    phase('first_measured')
                    phase_wall_ns['first'] = time.monotonic_ns() - start
                    resources['first_measured'] = snapshot(original, pid)
                    release('warmup')
                    phase('ready')
                    resources['ready'] = snapshot(original, pid)
                    start = time.monotonic_ns()
                    release('run')
                    phase('measured')
                    phase_wall_ns['warm'] = time.monotonic_ns() - start
                    resources['measured'] = snapshot(original, pid)
                    release('finish')
                    for index, child in enumerate(children):
                        row = receive(child, index)
                        if child.wait(timeout=args.timeout) != 0:
                            raise RuntimeError('driver failed after final reply')
                        if (row['version'] != VERSION or row['batches'] <= 0
                                or not row['final_state_verified'] or row['debug_assertions']):
                            raise ValueError('invalid or non-release driver result')
                        if row['units'] != row['batches'] * case['pipeline']:
                            raise ValueError('unit count disagrees with completed batches')
                        per_unit = {'read': 1, 'write_read': 2, 'set_value': 1, 'compute': 0}[case['workload']]
                        expected_outer = row['units'] * (per_unit if case['method'] == 'kv' else 1)
                        expected_bridge = 0 if case['method'] == 'kv' else row['units'] * per_unit
                        if row['outer_commands'] != expected_outer or row['bridge_calls'] != expected_bridge:
                            raise ValueError('outer command or Lua bridge count disagrees')
                        expected_preparation = int(index == 0 and case['method'] in ('evalsha', 'fcall'))
                        if row['preparation_commands'] != expected_preparation:
                            raise ValueError('expected exactly one shared preparation owner')
                        rows.append(row)
                finally:
                    driver_exits = []
                    for index, child in enumerate(children):
                        before = child.poll()
                        if before is None:
                            child.kill()
                        child.wait()
                        driver_exits.append(dict(client=index, pid=child.pid,
                            exit_code_before_cleanup=before, kill_requested=before is None,
                            exit_code_after_wait=child.returncode, waited=True))
                        child.stdin.close()
                        child.stdout.close()
                    write_json(destination / 'driver-exits.json', driver_exits)
                    for log in logs:
                        log.close()
                    protocol.close()
                write_json(destination / 'resources.json', resources)
                write_json(destination / 'samples.json', rows)
                if tcp:
                    shutil.copy2(directory / 'server.log', destination / 'server-initial.log')
            wal = directory / 'state.wal'
            wal_size = wal.stat().st_size if wal.exists() else None
            sizes = original.file_bytes(directory)
            if wal_size is not None and wal_size > limits['wal_budget_bytes']:
                raise ValueError('actual WAL exceeded the common conservative budget')
            reopened = False
            if case['mode'] != 'memory':
                if not wal.is_file():
                    raise ValueError('ordinary native WAL expected')
                service = (budgeted_server(manifest['binaries']['server']['path'], case['mode'],
                                           args.server_cpus, directory, clients,
                                           destination / 'server-reopen.json')
                           if tcp else contextlib.nullcontext((None, None, case['mode'])))
                with service as (port, _, _):
                    for index, row in enumerate(rows):
                        command = [str(binary), 'tcp' if tcp else case['mode'],
                                   str(port) if tcp else str(directory), case['method'],
                                   case['workload'], '1', str(row['phase'])]
                        pins = args.client_cpus if tcp else args.server_cpus
                        with (destination / f'reopen-{index}.log').open('w') as errors:
                            reply = subprocess.check_output(command, env=environments[index],
                                timeout=args.timeout, stderr=errors,
                                preexec_fn=lambda pins=pins: os.sched_setaffinity(0, pins))
                        (destination / f'reopen-{index}.json').write_bytes(reply)
                        if json.loads(reply) != {'reopen_verified': True}:
                            raise ValueError('native reopen oracle failed')
                if tcp:
                    shutil.copy2(directory / 'server.log', destination / 'server-reopen.log')
                reopened = True
            shutil.copytree(directory / 'hist', destination / 'hist')
            histogram = Counter()
            for index, row in enumerate(rows):
                local = Counter()
                for line in (directory / 'hist' / str(index)).read_text().splitlines():
                    ns, count = map(int, line.split())
                    if ns < 0 or count <= 0:
                        raise ValueError('invalid histogram entry')
                    local[ns] += count
                if sum(local.values()) != row['batches']:
                    raise ValueError('histogram count differs from completed batches')
                if original.quantile(local, 50) != row['p50_us'] or original.quantile(local, 99) != row['p99_us']:
                    raise ValueError('reported quantile differs from retained histogram')
                histogram.update(local)
            units = sum(row['units'] for row in rows)
            batches = sum(row['batches'] for row in rows)
            elapsed = rows[0]['seconds'] if clients == 1 else phase_wall_ns['warm'] / 1e9
            cpu = resources['measured']['cpu_ns'] - resources['ready']['cpu_ns']
            preparation_cpu = resources['prepared']['cpu_ns'] - resources['prepare_ready']['cpu_ns']
            first_cpu = resources['first_measured']['cpu_ns'] - resources['prepared']['cpu_ns']
            result = dict(version=VERSION, block=block, role=role, case=case,
                clients=clients, effective_mode=effective, seconds=elapsed, units=units,
                outer_commands=sum(row['outer_commands'] for row in rows),
                bridge_calls=sum(row['bridge_calls'] for row in rows), batches=batches,
                units_per_second=units / elapsed, cpu_ns_per_unit=cpu / units,
                p50_us=original.quantile(histogram, 50), p99_us=original.quantile(histogram, 99),
                p99_reportable=not args.smoke and all(row['batches'] >= 1000 and row['minimum_batches_met'] for row in rows),
                minimum_batches_met=all(row['minimum_batches_met'] for row in rows),
                time_target_met=all(row['time_target_met'] for row in rows),
                request_bytes=sum(row['request_bytes'] for row in rows),
                reply_bytes=sum(row['reply_bytes'] for row in rows),
                preparation_command_ns=sum(row['preparation_ns'] for row in rows),
                preparation_cpu_ns=preparation_cpu, first_cpu_ns=first_cpu,
                cold_lifecycle_cpu_ns=preparation_cpu + first_cpu,
                process_cpu_before_lua_ns=resources['prepare_ready']['cpu_ns'],
                process_cpu_through_first_ns=resources['first_measured']['cpu_ns'],
                service_startup_wall_ns=service_startup_wall_ns,
                driver_setup_wall_ns=driver_setup_wall_ns,
                startup_through_first_observed_wall_ns=(
                    (service_startup_wall_ns or 0) + driver_setup_wall_ns
                    + phase_wall_ns['preparation'] + phase_wall_ns['first']),
                first_call_ns=[row['first_ns'] for row in rows],
                cold_lifecycle_command_ns=(rows[0]['preparation_ns'] + rows[0]['first_ns']) if clients == 1 else None,
                cold_sample_kind='one fresh runtime' if clients == 1 else 'one concurrent cold wave on one fresh runtime',
                phase_wall_ns=phase_wall_ns, resources=resources, limits=limits,
                wal_file_bytes=wal_size, storage_bytes=sizes,
                final_state_verified=True, reopen_verified=reopened,
                reopen_kind=('service SIGKILL then open' if tcp else 'driver normal exit then open') if reopened else None,
                function_definition_reopen_checked=reopened and case['method'] == 'fcall',
                smoke=args.smoke, samples=rows, evidence_directory=str(destination))
            write_json(destination / 'result.json', result)
            return result
        except BaseException as error:
            write_json(destination / 'failure.json', dict(type=type(error).__name__, message=str(error)))
            shutil.copytree(directory, destination / 'failed-storage', dirs_exist_ok=True)
            raise


def validate_case(case):
    if set(case) != {'id', 'surface', 'mode', 'method', 'workload', 'keys', 'key_bytes', 'value_bytes', 'pipeline'}:
        raise ValueError('case fields differ from the recovery r1 contract')
    if not re.fullmatch(r'[A-Za-z0-9_-]+', case['id']):
        raise ValueError('invalid case id')
    if case['surface'] not in ('tcp', 'tcp4', 'commands', 'request') or case['mode'] not in ('memory', 'write', 'sync'):
        raise ValueError('unknown surface or durability')
    if case['method'] not in ('kv', 'eval', 'evalsha', 'fcall') or case['workload'] not in ('read', 'write_read', 'set_value', 'compute'):
        raise ValueError('unknown method or workload')
    for name, maximum in (('keys', 128), ('key_bytes', 4096), ('value_bytes', 1024 * 1024), ('pipeline', 256)):
        if type(case[name]) is not int or not 1 <= case[name] <= maximum:
            raise ValueError('invalid case shape: ' + name)
    if case['workload'] in ('set_value', 'compute') and (case['keys'] != 1 or case['method'] == 'kv'):
        raise ValueError('set_value and compute require one prepared key and a Lua method')
    if case['keys'] * case['value_bytes'] * case['pipeline'] > 16 * 1024 * 1024:
        raise ValueError('case exceeds the common prepared payload bound')


def main():
    def interrupted(signum, _frame):
        raise InterruptedError(f'Lua runner received signal {signum}')
    signal.signal(signal.SIGTERM, interrupted)
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--role', required=True, action='append', metavar='NAME=LUA_MANIFEST')
    parser.add_argument('--frozen-harness', required=True, type=Path)
    parser.add_argument('--cases', type=Path, default=HERE / 'panel.json')
    parser.add_argument('--case', action='append', help='explicit case id selection, recorded in metadata')
    parser.add_argument('--output', required=True, type=Path)
    parser.add_argument('--storage', required=True, type=Path)
    parser.add_argument('--server-cpus')
    parser.add_argument('--client-cpus')
    parser.add_argument('--blocks', type=int, default=3)
    parser.add_argument('--ms', type=int, default=1000)
    parser.add_argument('--max-ms', type=int, default=15000)
    parser.add_argument('--timeout', type=int, default=120)
    parser.add_argument('--min-batches', type=int, default=1000)
    parser.add_argument('--max-batches', type=int, default=10_000_000)
    parser.add_argument('--max-wal-mib', type=int, default=1024)
    parser.add_argument('--max-request-mib', type=int, default=256)
    parser.add_argument('--seed', type=int, default=158)
    parser.add_argument('--smoke', action='store_true', help='functional smoke only; permits one role and fewer than 1000 batches')
    args = parser.parse_args()
    original = frozen(args.frozen_harness, 'run')
    check_script_digests()
    if (args.server_cpus is None) != (args.client_cpus is None):
        parser.error('pass both CPU masks, or leave both automatic')
    if args.server_cpus is None:
        args.server_cpus, args.client_cpus = original.defaults()
    else:
        args.server_cpus = original.cpu_set(args.server_cpus)
        args.client_cpus = original.cpu_set(args.client_cpus)
    if set(args.server_cpus) & set(args.client_cpus):
        parser.error('service and TCP driver cores must be disjoint')
    for name in ('blocks', 'ms', 'max_ms', 'timeout', 'min_batches', 'max_batches', 'max_wal_mib', 'max_request_mib'):
        if getattr(args, name) <= 0:
            parser.error(name + ' must be positive')
    if args.max_ms < args.ms or (args.min_batches < 1000 and not args.smoke):
        parser.error('max-ms must cover ms; fewer than 1000 samples is smoke only')
    case_document = json.loads(args.cases.read_text())
    if case_document['version'] != VERSION:
        parser.error('case file version mismatch')
    cases = case_document['cases']
    for case in cases:
        validate_case(case)
    if len({case['id'] for case in cases}) != len(cases):
        parser.error('duplicate case id')
    if args.case:
        selected = set(args.case)
        if not selected <= {case['id'] for case in cases}:
            parser.error('unknown selected case id')
        cases = [case for case in cases if case['id'] in selected]
    if not cases:
        parser.error('empty case panel')
    manifests = {}
    for value in args.role:
        name, path = value.split('=', 1)
        if not re.fullmatch(r'[A-Za-z0-9_-]+', name) or name in manifests:
            parser.error('role names must be unique simple labels')
        manifests[name] = check_manifest(path)
    if len(manifests) < (1 if args.smoke else 2):
        parser.error('performance comparison requires at least two matched roles')
    for key in ('profile', 'checked_in_release_profile', 'service_codegen_units', 'rustc', 'cargo', 'wrapper_sha256'):
        if len({json.dumps(m['base'][key], sort_keys=True) for m in manifests.values()}) != 1:
            parser.error('different normal-build compiler contract: ' + key)
    normal_contracts = {name: comparison_contract(manifest) for name, manifest in manifests.items()}
    if len({json.dumps(value, sort_keys=True) for value in normal_contracts.values()}) != 1:
        parser.error('normal dependency features/profiles differ; no feature normalization is permitted')
    ignored = {'CARGO_TARGET_DIR', 'CARGO_BUILD_JOBS', 'CARGO_INCREMENTAL', 'RUSTC', 'RUSTC_WRAPPER'}
    environments = [{key: value for key, value in m['base']['environment'].items()
                     if key not in ignored and not key.startswith(('CARGO_PROFILE_DEV_', 'CARGO_PROFILE_TEST_'))}
                    for m in manifests.values()]
    if len({json.dumps(e, sort_keys=True) for e in environments}) != 1:
        parser.error('normal-build compiler environments differ')
    for case in cases:
        if any(case['surface'] not in m['available_surfaces'] for m in manifests.values()):
            parser.error('surface unavailable; no fallback is permitted: ' + case['surface'])
    wire = next(iter(manifests.values()))['binaries']['wire-driver']['path']
    shards = {}
    for name, manifest in manifests.items():
        kind = 'commands-driver' if 'commands-driver' in manifest['binaries'] else 'native-driver'
        shards[name] = int(subprocess.check_output([manifest['binaries'][kind]['path'], 'shards'],
            preexec_fn=lambda: os.sched_setaffinity(0, args.server_cpus)))
    if len(set(shards.values())) != 1:
        parser.error('native shard counts differ')
    args.storage = args.storage.resolve()
    args.storage.mkdir(parents=True, exist_ok=True)
    output = args.output.resolve()
    output.mkdir(parents=True, exist_ok=False)
    metadata = dict(version=VERSION, complete=False, source_hashes=hashes(),
        cases_path=str(args.cases.resolve()), cases_sha256=digest(args.cases),
        arguments={key: str(value) if isinstance(value, Path) else value for key, value in vars(args).items()},
        manifests=manifests, shared_wire_sha256=digest(wire), native_shards=shards, cases=cases,
        feature_compatibility=dict(policy=COMPATIBILITY_POLICY,
            builder_kinds={name: manifest['builder_kind'] for name, manifest in manifests.items()},
            comparable_contracts=normal_contracts),
        filesystem=json.loads(subprocess.check_output(['findmnt', '--target', str(args.storage),
            '--json', '--output', 'FSTYPE,SOURCE,TARGET'])),
        platform=dict(zip(('sysname', 'nodename', 'release', 'version', 'machine'), os.uname())),
        contract='See PLAN.md. Full-capability matched builds; preparation, first use, warm interval and reopen are distinct. Batch latency includes reply checks. No power-loss claim.',
        p99_note='Nearest-rank pooled histogram upper bounds. At least 1000 batches per client is a minimum reporting condition, not a confidence guarantee. No cold P99 from one fresh cell.')
    metadata['measurement_adapter'] = dict(
        schema='pr158-memory-route-default-lua-explicit-connection-runner-r1', sources=measurement_hashes(),
        original_r3_runner_sha256='3af1d9acc392d10231b6d0ba64748ba254ff49a6ce01eecf7d2c035fe482c36b',
        connection_limit='max(measured_clients + 1, len(service_cpus))',
        driver_and_timed_loop_unchanged=True)
    write_json(output / 'metadata.json', metadata)
    randomizer = random.Random(args.seed)
    try:
        with (output / 'runs.jsonl').open('w') as log:
            for block in range(args.blocks):
                ordered = randomizer.sample(cases, len(cases))
                for case in ordered:
                    for role in randomizer.sample(list(manifests), len(manifests)):
                        row = run_cell(args, original, manifests[role], wire, case, role, block, output)
                        print(json.dumps(row), file=log, flush=True)
                        print(block, role, case['id'], round(row['units_per_second']),
                              row['p99_us'], row['p99_reportable'], flush=True)
        if metadata['measurement_adapter']['sources'] != measurement_hashes():
            raise RuntimeError('measurement adapter source changed during the panel')
        if metadata['source_hashes'] != hashes():
            raise RuntimeError('Lua harness source changed during the panel')
        frozen(args.frozen_harness, 'run')
        for path in args.role:
            check_manifest(path.split('=', 1)[1])
        metadata['complete'] = True
        write_json(output / 'metadata.json', metadata)
    except BaseException as error:
        write_json(output / 'failure.json', dict(type=type(error).__name__, message=str(error)))
        raise
    subprocess.run([os.sys.executable, str(HERE / 'summary.py'), str(output)], check=True)


if __name__ == '__main__':
    main()
