"""Paired Linux TCP, Native and optional EmbeddedCommands regression experiment."""
import argparse
import contextlib
from collections import Counter
import hashlib
import itertools
import json
import os
from pathlib import Path
import random
import selectors
import shutil
import socket
import struct
import subprocess
import tempfile
import time
import traceback

from build_wire import SCHEMA as WIRE_SCHEMA, compiler_command, optimization_flags
import session_b
from tracking_control import spectator
import thread_evidence

HERE = Path(__file__).resolve().parent
USIZE_MAX = (1 << (8 * struct.calcsize('P'))) - 1


def digest(path):
    with Path(path).open('rb') as f:
        return hashlib.file_digest(f, 'sha256').hexdigest()


def memory_add(*parts):
    total = sum(parts)
    if any(n < 0 or n > USIZE_MAX for n in parts) or total > USIZE_MAX:
        raise ValueError('MGET driver allocation estimate overflows usize; reduce keys, pipeline or value bytes')
    return total


def memory_mul(a, b):
    product = a*b
    if a < 0 or b < 0 or product > USIZE_MAX:
        raise ValueError('MGET driver allocation estimate overflows usize; reduce keys, pipeline or value bytes')
    return product


def mget_memory_bound(n, q, width, value, resident, key_min, owner_bytes):
    """Mirror driver.rs before allocating any setup/work/expected data."""
    memory_add(n, q, width, value, resident, key_min, owner_bytes)
    if min(n, q, width, value) <= 0 or width > 512 or n % q or resident < n:
        raise ValueError('invalid MGET keys, pipeline, value or resident-key geometry')
    key_bytes = max(key_min, memory_add(owner_bytes, 1, max(7, len(str(resident-1)))))
    reply = memory_add(value, len(str(value)), 5)
    key_bulk = memory_add(key_bytes, len(str(key_bytes)), 5)
    array = memory_add(len(str(width)), 3)
    request_head = memory_add(len(str(memory_add(width, 1))), 3, 10)
    request = memory_add(request_head, memory_mul(width, key_bulk))
    response = memory_add(array, memory_mul(width, reply))
    set_request = memory_add(13, key_bulk, reply)
    get_request = memory_add(13, key_bulk)
    groups = (n-1)//width+1
    stream = min(resident-n, 64)
    check_request = memory_add(memory_mul(n, get_request), memory_mul(groups, request_head),
                               memory_mul(n, key_bulk))
    check_response = memory_add(memory_mul(memory_mul(2, n), reply), memory_mul(groups, array))
    reply_buffer = max(memory_mul(q, response), check_response, memory_mul(stream, reply))
    metadata = memory_add(
        memory_mul(n, 32),
        memory_mul(memory_add(memory_mul(2, n//q), 2), 128),
        memory_mul(memory_add(memory_mul(3, n), groups, stream), 128),
        memory_mul(memory_add(memory_mul(n, width), n), 64),
        memory_mul(memory_add(memory_mul(n, width), memory_mul(3, n), stream), key_bytes))
    components = dict(resident_payloads=memory_mul(n, value),
        setup_and_work_frames=memory_mul(n, memory_add(set_request, 5, request, response)),
        check_frames=memory_add(check_request, check_response), receive_buffer=reply_buffer,
        metadata_and_key_copies=metadata,
        resident_stream_frames=memory_mul(stream, memory_add(set_request, reply)),
        resident_stream_value=value if stream else 0)
    estimated = memory_add(1024*1024, memory_mul(4, memory_add(*components.values())))
    return dict(bytes_per_client=estimated, raw_components=components,
                vec_growth_margin=4, fixed_bytes=1024*1024, key_bytes_upper=key_bytes)


def mget_memory_plans(a):
    plans = {}
    total_budget = memory_mul(a.max_driver_mib, 1024*1024)
    if 'mget' not in a.workloads:
        return plans
    for surface in a.surfaces:
        clients = 4 if surface == 'tcp4' else 1
        keys = a.tcp4_keys if surface == 'tcp4' else a.keys
        value = a.tcp4_value_bytes if surface == 'tcp4' else a.value_bytes
        plan = mget_memory_bound(keys, a.pipeline, a.mget_keys, value,
                                a.resident_keys or keys, a.key_bytes,
                                len(f'c{clients-1}:'.encode()) if clients > 1 else 0)
        total = memory_mul(plan['bytes_per_client'], clients)
        if total > total_budget:
            raise ValueError(f'{surface} MGET driver allocation estimate {total} bytes for {clients} clients '
                f'exceeds --max-driver-mib {a.max_driver_mib}; reduce --keys/--tcp4-keys, --pipeline '
                'or value bytes, or explicitly increase --max-driver-mib; no workload was changed')
        plan.update(clients=clients, total_bytes=total, budget_bytes_total=total_budget,
                    budget_bytes_per_client=total_budget//clients)
        plans[surface] = plan
    return plans


@contextlib.contextmanager
def retained_attempt(storage, destination):
    """Keep the whole failed attempt, including failures during persistent reopen."""
    directory = Path(tempfile.mkdtemp(dir=storage))
    try:
        yield directory
    except BaseException as error:
        try:
            (directory/'failure.json').write_text(json.dumps(dict(
                error_type=type(error).__name__, message=str(error), traceback=traceback.format_exc()), indent=2)+'\n')
        except Exception:
            pass
        try:
            target = destination
            suffix = 0
            while target.exists():
                suffix += 1
                target = destination.with_name(destination.name+f'-{suffix}')
            shutil.move(str(directory), str(target))
        except Exception as archive_error:
            # Never remove the remaining original data or replace the actual failure.
            try:
                print(f'archive move failed; retain source {directory} and destination {target}: {archive_error}', file=os.sys.stderr)
            except Exception:
                pass
        raise
    else:
        # CI staging extension: retain only small successful evidence. Keeping
        # every successful WAL would change later page-cache/writeback pressure.
        # The original full-data failure branch above remains unchanged.
        target = destination.with_name('passed-'+destination.name.removeprefix('failed-'))
        target.mkdir()
        records=[]
        for path in sorted(directory.rglob('*')):
            if not path.is_file():
                continue
            relative=path.relative_to(directory)
            keep=(relative.parts[0]=='hist' or (len(relative.parts)==1 and
                path.name.startswith(('driver-','server','spectator','client-boundaries')) and
                path.suffix in ('.log','.json','.jsonl')))
            records.append(dict(path=str(relative),bytes=path.stat().st_size,
                allocated_bytes=path.stat().st_blocks*512,sha256=digest(path),retained=keep))
            if keep:
                copy=target/relative;copy.parent.mkdir(parents=True,exist_ok=True)
                shutil.copy2(path,copy)
        (target/'storage-manifest.json').write_text(json.dumps(dict(files=records,
            data_policy='successful WAL/data hashed then removed using original cleanup; failures retain full data'),indent=2)+'\n')
        shutil.rmtree(directory)


def cpu_set(raw):
    out = set()
    for field in raw.split(','):
        ends = list(map(int, field.split('-')))
        out.update(range(ends[0], ends[-1]+1))
    if not out or not out <= os.sched_getaffinity(0):
        raise ValueError('CPU set is empty or outside the allowed affinity')
    return sorted(out)


def defaults():
    # Keep client and service off the same physical core when topology is visible.
    unique = {}
    for cpu in sorted(os.sched_getaffinity(0)):
        path = Path(f'/sys/devices/system/cpu/cpu{cpu}/topology/thread_siblings_list')
        unique.setdefault(path.read_text().strip() if path.exists() else str(cpu), cpu)
    cpus = list(unique.values())
    if len(cpus) < 8:
        raise ValueError('pass explicit disjoint --server-cpus and --client-cpus on this machine')
    return cpus[:4], cpus[4:8]


def sample(pid):
    row = {'cpu_ns': time.clock_gettime_ns((~pid << 3) | 2)}
    for line in Path(f'/proc/{pid}/status').read_text().splitlines():
        if line.startswith(('VmRSS:', 'VmHWM:')):
            row[{'VmRSS': 'rss_kib', 'VmHWM': 'peak_rss_kib'}[line.split(':')[0]]] = int(line.split()[1])
    # Reuse the same pre-existing single read; retain the anonymous/file/huge
    # page breakdown so a PSS mode change is not automatically blamed on code.
    smaps_raw = Path(f'/proc/{pid}/smaps_rollup').read_text()
    row['smaps_rollup_raw'] = smaps_raw
    row['smaps_rollup_kib'] = {}
    for line in smaps_raw.splitlines():
        fields = line.split()
        if len(fields) == 3 and fields[0].endswith(':') and fields[2] == 'kB':
            row['smaps_rollup_kib'][fields[0][:-1]] = int(fields[1])
    row['pss_kib'] = row['smaps_rollup_kib']['Pss']
    return row


def read_result(child, timeout):
    with selectors.DefaultSelector() as selector:
        selector.register(child.stdout, selectors.EVENT_READ)
        if not selector.select(timeout):
            raise TimeoutError('driver barrier timed out')
    line = child.stdout.readline()
    if not line:
        raise RuntimeError(f'driver exited at a barrier: {child.poll()}')
    return json.loads(line)


@contextlib.contextmanager
def server(binary, mode, cores, directory, clients, log_name='server.log', maxclients=None):
    effective = mode if mode == 'memory' or clients == 1 else mode+'-group'
    cmd = [str(binary), '127.0.0.1:0', str(len(cores) if maxclients is None else maxclients)]
    if mode != 'memory':
        cmd += [str(directory), effective]
    with (directory/log_name).open('w') as log:
        child = subprocess.Popen(cmd, cwd=directory, stdout=subprocess.PIPE, stderr=log,
                                 text=True, preexec_fn=lambda: os.sched_setaffinity(0, cores))
        try:
            with selectors.DefaultSelector() as selector:
                selector.register(child.stdout, selectors.EVENT_READ)
                if not selector.select(90):
                    raise TimeoutError('server startup')
            line = child.stdout.readline().strip()
            if child.poll() is not None:
                raise RuntimeError('server failed: '+(directory/log_name).read_text()[-2000:])
            port = int(line.rsplit(':', 1)[1])
            with socket.create_connection(('127.0.0.1', port), timeout=5):
                pass
            # Launch receipt: before yielding to setup and every timed boundary.
            launch = dict(schema='session-c-server-launch-v1', command=cmd, pid=child.pid,
                          cwd=str(directory.resolve()), store=str(directory.resolve()) if mode != 'memory' else None,
                          declared_mode=mode, effective_mode=effective, clients=clients, port=port,
                          requested_affinity=list(cores), maxclients_argument=cmd[2],
                          captured_unix_ns=time.time_ns(), proc_observation_available=False)
            try:
                raw_cmdline = Path(f'/proc/{child.pid}/cmdline').read_bytes()
                observed_argv = [os.fsdecode(word) for word in raw_cmdline.split(b'\0') if word]
                launch.update(proc_observation_available=True, proc_cmdline_hex=raw_cmdline.hex(),
                              proc_argv=observed_argv, proc_argv_matches_command=observed_argv == cmd)
                try:
                    launch['proc_exe'] = os.readlink(f'/proc/{child.pid}/exe')
                except OSError as error:
                    launch['proc_exe_error'] = str(error)
            except OSError as error:
                launch['proc_cmdline_error'] = str(error)
            with (directory/(Path(log_name).stem+'-launch.json')).open('x') as receipt_stream:
                receipt_stream.write(json.dumps(launch, indent=2)+'\n')
            if launch.get('proc_argv_matches_command') is False:
                raise RuntimeError('observed server argv differs from the actual Popen command')
            # End launch receipt.
            yield port, child.pid, effective
        finally:
            if child.poll() is None:
                child.kill()
            child.wait()
            child.stdout.close()


def quantile(histogram, percent):
    rank = (sum(histogram.values())*percent+99)//100
    for ns, count in sorted(histogram.items()):
        rank -= count
        if rank <= 0:
            return ns/1000
    raise ValueError('empty histogram')


def file_bytes(directory):
    paths = list(directory.rglob('*'))
    return dict(logical=sum(p.stat().st_size for p in paths if p.is_file()),
                allocated=sum(p.stat().st_blocks*512 for p in paths if p.is_file()))


def wire_attachment(path, manifests):
    """Validate a new driver independently of the retained server build receipts."""
    path = path.resolve()
    attachment = json.loads(path.read_text())
    if attachment.get('schema') != WIRE_SCHEMA or not attachment.get('complete'):
        raise ValueError('incomplete or unsupported wire-driver attachment')
    if attachment['available_surfaces'] != ['tcp', 'tcp4']:
        raise ValueError('wire-driver attachment must be TCP-only')
    if any(attachment['profile'] != m['profile'] or attachment['rustc'] != m['rustc']
           for m in manifests.values()):
        raise ValueError('wire-driver attachment differs from the server compiler/profile contract')
    if attachment['optimization_flags'] != optimization_flags(attachment['profile']):
        raise ValueError('wire-driver attachment has unexpected optimization flags')
    if attachment['source']['sha256'] != digest(HERE/'driver.rs'):
        raise ValueError('wire-driver attachment was built from another driver source')
    for name in ('source', 'binary', 'compiler', 'build_log'):
        if digest(attachment[name]['path']) != attachment[name]['sha256']:
            raise ValueError('wire-driver attachment artifact changed: '+name)
    if attachment['builder_sha256'] != digest(HERE/'build_wire.py'):
        raise ValueError('wire-driver attachment builder changed')
    expected = compiler_command(attachment['compiler']['path'], attachment['profile'],
                                attachment['source']['path'], attachment['binary']['path'])
    if attachment['command'] != expected:
        raise ValueError('wire-driver attachment does not record the exact required compile command')
    if subprocess.check_output([attachment['compiler']['path'], '-Vv'], text=True) != attachment['rustc']:
        raise ValueError('wire-driver attachment compiler version changed')
    return dict(path=str(path), sha256=digest(path), manifest=attachment)


def server_path(manifest, manifest_format):
    return (manifest['server']['path'] if manifest_format == 'session-b'
            else manifest['binaries']['server']['path'])


def run_cell(a, manifest, shared_wire, case, role, block, output):
    surface, mode, workload = case
    clients = 4 if surface == 'tcp4' else 1
    tcp = surface.startswith('tcp')
    kind = 'native-driver' if surface == 'native' else 'commands-driver'
    binary = Path(shared_wire if tcp else manifest['binaries'][kind]['path'])
    scalar = workload not in ('push', 'queue8', 'queue8192')
    keys = a.keys if surface != 'tcp4' else a.tcp4_keys
    width = a.value_bytes if surface != 'tcp4' else a.tcp4_value_bytes
    resident = a.resident_keys or keys
    if resident < keys:
        raise ValueError('resident keys must include every active key')
    if resident > keys and (mode != 'memory' or not scalar):
        raise ValueError('extra resident-key sensitivity is supported only for Memory scalar workloads')
    # Budget against the old list whole-value WAL, not only the candidate's patches.
    if workload == 'push':
        estimated = 32*sum(range(1,33))*(width+16)+32*256
        setup_bytes = width+256
    elif workload.startswith('queue'):
        initial = 8192 if workload == 'queue8192' else 8
        estimated = 64*((initial+1)*(width+16)+256)
        setup_bytes = sum(min(offset+32, initial)*(width+16)+256
                          for offset in range(0, initial, 32))
    else:
        # The frozen driver writes every stride-th command. Charge the largest
        # possible write count in any batch, including an unaligned phase.
        # GET and the prefilled failed-NX case only write during setup.
        stride = {'set':1, 'mixed20':5, 'mixed50':2, 'hash50':2,
                  'get':0, 'nx_fail':0, 'mget':0}[workload]
        write_bound = (a.pipeline+stride-1)//stride if stride else 0
        frame_bound = width+a.key_bytes+256
        estimated = write_bound*frame_bound
        setup_bytes = keys*frame_bound
    budget = a.max_wal_mib*1024*1024
    if mode != 'memory' and budget//clients <= setup_bytes+4*estimated:
        raise ValueError('selected WAL budget cannot cover setup and warmup')
    cap = (a.max_batches if mode == 'memory' or estimated == 0 else
           min(a.max_batches, max(1, (budget//clients-setup_bytes)//estimated-4)))
    if mode != 'memory' and shutil.disk_usage(a.storage).free < budget+64*1024*1024:
        raise RuntimeError('not enough free storage for the selected WAL budget')
    failed = output/f'failed-{block}-{role}-{surface}-{mode}-{workload}'
    with retained_attempt(a.storage, failed) as directory:
        rows, envs, cmds = [], [], []
        tracking_observations = dict(measured=[], reopen=[])
        hist = directory/'hist'; hist.mkdir()
        for i in range(clients):
            owner = '' if clients == 1 or a.shared_reads else f'c{i}:'
            envs.append(dict(os.environ, OWNER=owner, VALUE_BYTES=str(width), KEYS=str(keys),
                             RESIDENT_KEYS=str(resident), KEY_BYTES=str(a.key_bytes), PIPELINE=str(a.pipeline),
                             RESP_VERSION=str(a.resp_version), MGET_KEYS=str(a.mget_keys),
                             TRACKING_STATE=a.tracking_state,
                             REQUEST_SHAPE=getattr(a, 'request_shape', 'ordinary'),
                             MAX_DRIVER_BYTES=str(a.max_driver_mib*1024*1024//clients),
                             BATCH_LIMIT=str(cap), MIN_BATCHES=str(a.min_batches), MAX_MS=str(a.max_ms),
                             COMMAND_API='request' if surface == 'request' else 'command', HISTOGRAM=str(hist/str(i))))
        with (server(server_path(manifest, a.server_manifest_format), mode, a.server_cpus, directory, clients,
                     maxclients=a.effective_server_maxclients)
              if tcp else contextlib.nullcontext((None, None, mode))) as (port, pid, effective), \
             spectator(port,a.tracking_state,a.resp_version,a.effective_server_maxclients,
                       directory/'spectator.jsonl') as peer:
            if peer:
                tracking_observations['measured'] = peer.observations
            children = []
            logs = []
            try:
                for i in range(clients):
                    cmd = [str(binary), 'tcp' if tcp else mode, str(port) if tcp else str(directory), workload, str(a.ms)]
                    cmds.append(cmd)
                    log = (directory/f'driver-{i}.log').open('w'); logs.append(log)
                    pins = [a.client_cpus[i % len(a.client_cpus)]] if tcp else a.server_cpus
                    children.append(subprocess.Popen(cmd, env=envs[i], stdin=subprocess.PIPE,
                        stdout=subprocess.PIPE, stderr=log, text=True, bufsize=1,
                        preexec_fn=lambda pins=pins: os.sched_setaffinity(0, pins)))
                if a.tracking_state != 'disabled':
                    # Complete every client's setup writes before any client
                    # enables self tracking, including shared-key GET controls.
                    for child in children:
                        assert read_result(child, a.timeout) == {'phase': 'setup'}
                    for child in children:
                        child.stdin.write('configured\n'); child.stdin.flush()
                for child in children:
                    assert read_result(child, a.timeout) == {'phase': 'ready'}
                if peer:
                    peer.verify('before_measurement')
                topology=getattr(a,'observed_topology',None)
                thread_boundaries={}
                if tcp and topology:
                    thread_boundaries['before']=thread_evidence.observe(pid,topology,effective,a.server_cpus)
                    (directory/'server-threads.json').write_text(json.dumps(thread_boundaries,indent=2)+'\n')
                    thread_evidence.require_valid(thread_boundaries['before'])
                # Every client is blocked at ready. These extra /proc reads
                # finish before the existing service CPU/wall interval begins.
                client_before = {child.pid: sample(child.pid) for child in children} if tcp else {}
                before = sample(pid or children[0].pid)
                start = time.monotonic_ns()
                for child in children:
                    child.stdin.write('run\n'); child.stdin.flush()
                for child in children:
                    assert read_result(child, a.timeout) == {'phase': 'measured'}
                end = time.monotonic_ns()
                wall = (end-start)/1e9
                after = sample(pid or children[0].pid)
                # All clients are blocked at measured; take their cost samples
                # after both existing service measurements and before finish.
                client_after = {child.pid: sample(child.pid) for child in children} if tcp else {}
                service_measurement=dict(pid=pid or children[0].pid,before=before,after=after,
                    wall_start_monotonic_ns=start,wall_end_monotonic_ns=end,wall_seconds=wall,
                    server_cpu_ns=after['cpu_ns']-before['cpu_ns'],
                    scope='unchanged original server CPU and coordinated wall boundaries; CPU samples bracket wall, and their RSS/PSS reads are not simultaneous clock endpoints')
                (directory/'server-boundaries.json').write_text(json.dumps(service_measurement,indent=2)+'\n')
                client_boundaries = [dict(pid=child.pid,before=client_before[child.pid],
                    after=client_after[child.pid],cpu_ns=client_after[child.pid]['cpu_ns']-client_before[child.pid]['cpu_ns'])
                    for child in children] if tcp else []
                (directory/'client-boundaries.json').write_text(json.dumps(client_boundaries,indent=2)+'\n')
                if tcp and topology:
                    thread_boundaries['after']=thread_evidence.observe(pid,topology,effective,a.server_cpus)
                    (directory/'server-threads.json').write_text(json.dumps(thread_boundaries,indent=2)+'\n')
                    thread_evidence.require_stable(thread_boundaries['before'],thread_boundaries['after'])
                if peer:
                    peer.verify('after_measurement')
                for child in children:
                    child.stdin.write('finish\n'); child.stdin.flush()
                for i, child in enumerate(children):
                    row = read_result(child, a.timeout)
                    (directory/f'driver-{i}-result.json').write_text(json.dumps(row, indent=2)+'\n')
                    assert child.wait(timeout=a.timeout) == 0
                    assert row['batches'] > 0 and row['final_state_verified'] and not row['debug_assertions']
                    if a.tracking_state != 'disabled':
                        assert row['tracking_state'] == a.tracking_state and row['tracking_state_verified']
                    rows.append(row)
                if peer:
                    peer.verify('after_postchecks')
            finally:
                for child in children:
                    if child.poll() is None:
                        child.kill()
                    child.wait(); child.stdin.close(); child.stdout.close()
                for log in logs:
                    log.close()
        sizes = file_bytes(directory)
        wal = directory/'state.wal'
        wal_size = wal.stat().st_size if wal.exists() else None
        reopened = False
        if mode != 'memory':
            assert (directory/'state.wal').is_file(), 'ordinary native WAL expected'
            with (server(server_path(manifest, a.server_manifest_format), mode, a.server_cpus, directory, clients,
                         'server-reopen.log', maxclients=a.effective_server_maxclients)
                  if tcp else contextlib.nullcontext((None, None, mode))) as (port, _, _), \
                 spectator(port,a.tracking_state,a.resp_version,a.effective_server_maxclients,
                           directory/'spectator-reopen.jsonl') as peer:
                if peer:
                    tracking_observations['reopen'] = peer.observations
                    peer.verify('before_reopen_checks')
                for i, row in enumerate(rows):
                    cmd = [str(binary), 'tcp' if tcp else mode, str(port) if tcp else str(directory),
                           workload, '1', str(row['phase'])]
                    pins = a.client_cpus if tcp else a.server_cpus
                    log = directory/f'driver-reopen-{i}.log'
                    (directory/f'driver-reopen-{i}.json').write_text(json.dumps(dict(
                        command=cmd, cpu_affinity=pins, timeout=a.timeout,
                        resp_version=a.resp_version if tcp else None,
                        tracking_state=a.tracking_state,
                        mget_keys=a.mget_keys if workload == 'mget' else None), indent=2)+'\n')
                    with log.open('wb') as stream:
                        subprocess.run(cmd, env=envs[i], timeout=a.timeout,
                            preexec_fn=lambda: os.sched_setaffinity(0, pins),
                            stdout=stream, stderr=subprocess.STDOUT, check=True)
                    got = json.loads(log.read_bytes())
                    assert got == {'reopen_verified': True}
                if peer:
                    peer.verify('after_reopen_checks')
            reopened = True
        histogram = Counter()
        for file in hist.iterdir():
            for line in file.read_text().splitlines():
                ns, count = map(int, line.split()); histogram[ns] += count
        batches = sum(row['batches'] for row in rows)
        assert sum(histogram.values()) == batches
        commands = sum(row['commands'] for row in rows)
        client_cpu = sum(row['cpu_ns'] for row in client_boundaries)
        client_rss = sum(row['after']['rss_kib'] for row in client_boundaries)
        client_pss = sum(row['after']['pss_kib'] for row in client_boundaries)
        elapsed = rows[0]['seconds'] if clients == 1 else wall
        result = dict(block=block, role=role, surface=surface, mode=mode, effective_mode=effective,
                      workload=workload, clients=clients, value_bytes=width, keys_per_client=keys,
                      resp_version=a.resp_version if tcp else None,
                      tracking_state=a.tracking_state, tracking_observations=tracking_observations,
                      server_maxclients=a.effective_server_maxclients if tcp else None,
                      mget_keys=a.mget_keys if workload == 'mget' else None,
                      mget_response_payload_bytes=width*a.mget_keys if workload == 'mget' else None,
                      mget_driver_memory_plan=a.mget_driver_memory_plans.get(surface) if workload == 'mget' else None,
                      resident_keys_per_client=resident, key_bytes=a.key_bytes,
                      pipeline=a.pipeline if scalar else (33 if workload == 'push' else 64),
                      seconds=elapsed, commands=commands, batches=batches,
                      commands_per_second=commands/elapsed, p50_us=quantile(histogram,50), p99_us=quantile(histogram,99),
                      cpu_ns=(after['cpu_ns']-before['cpu_ns'])/commands,
                      client_boundary_samples=client_boundaries,
                      server_boundary_samples=service_measurement,
                      server_thread_observations=thread_boundaries,
                      observed_topology=topology,
                      client_cpu_ns_per_command=client_cpu/commands if tcp else None,
                      total_cpu_ns_per_command=(after['cpu_ns']-before['cpu_ns']+client_cpu)/commands if tcp else None,
                      client_rss_kib=client_rss if tcp else None,client_pss_kib=client_pss if tcp else None,
                      total_rss_kib=after['rss_kib']+client_rss if tcp else None,
                      total_pss_kib=after['pss_kib']+client_pss if tcp else None,
                      client_cost_scope='all measured driver processes; boundaries outside service interval include loop/barrier CPU and short serial sampling skew',
                      **{k: after[k] for k in ('rss_kib','pss_kib','peak_rss_kib')},
                      final_state_verified=True, reopen_verified=reopened,
                      reopen_kind='service SIGKILL then open' if tcp and reopened else ('driver normal exit then open' if reopened else None),
                      minimum_batches_met=all(r['minimum_batches_met'] for r in rows),
                      time_target_met=all(r['seconds'] >= a.ms/1000 for r in rows),
                      batch_cap_per_client=cap, wal_file_bytes=wal_size, storage_bytes=sizes,
                      wal_bound_per_batch_per_client=estimated,
                      wal_setup_bound_per_client=setup_bytes,
                      # Keep all per-client counts and percentiles. The pooled P99 is above.
                      samples=rows, request_shape=getattr(a, 'request_shape', 'ordinary'),
                      request_memory_plan=getattr(a, 'request_memory_plans', {}).get(surface))
        return result


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('--role', action='append', required=True, metavar='NAME=MANIFEST')
    p.add_argument('--server-manifest-format', choices=['performance', 'session-b'], default='performance',
                   help='explicit original receipt format; session-b is TCP-only with o3-off-128 contract')
    p.add_argument('--session-b-builder', type=Path,
                   help='reviewed session B build.py; records its actual hash without inventing build-time provenance')
    p.add_argument('--wire-driver-manifest', type=Path,
                   help='explicit new TCP driver attachment; preserve original server manifests')
    p.add_argument('--output', required=True, type=Path)
    p.add_argument('--storage', required=True, type=Path)
    p.add_argument('--surfaces', nargs='+', choices=['native','tcp','tcp4','commands','request'], default=['native','tcp','tcp4'])
    p.add_argument('--modes', nargs='+', choices=['memory','write','sync'], default=['memory','write','sync'])
    p.add_argument('--workloads', nargs='+', choices=['push','mixed20','mixed50','queue8','queue8192','get','set','nx_fail','hash50','mget'], default=['push','mixed20','mixed50','queue8','queue8192'])
    p.add_argument('--resp-version', type=int, choices=[2,3], default=2,
                   help='TCP protocol; RESP3 negotiates and validates HELLO 3 before setup')
    p.add_argument('--mget-keys', type=int, default=1,
                   help='keys per MGET command; each PIPELINE slot is one command, not one key')
    p.add_argument('--tracking-state', choices=['disabled','none','peer','self'], default='disabled',
                   help='matched idle spectator: none=OFF, peer=ON OPTIN, self=OFF plus read-only GET clients ON')
    p.add_argument('--observed-topology', choices=['isolated','two-reactor-smt'],
                   help='verify service TIDs and affinity outside the original measurement boundaries')
    p.add_argument('--server-maxclients', type=int,
                   help='same limit for all TCP arms; tracking defaults to max(5, server CPU count), disabled retains old limit')
    p.add_argument('--server-cpus', type=cpu_set)
    p.add_argument('--client-cpus', type=cpu_set)
    p.add_argument('--blocks', type=int, default=3)
    p.add_argument('--ms', type=int, default=1000)
    p.add_argument('--max-ms', type=int, default=15000)
    p.add_argument('--timeout', type=int, default=120)
    p.add_argument('--min-batches', type=int, default=1000)
    p.add_argument('--max-batches', type=int, default=10000000)
    p.add_argument('--max-wal-mib', type=int, default=1024)
    p.add_argument('--max-driver-mib', type=int, default=256,
                   help='total MGET driver allocation-estimate budget for all clients; never changes workload geometry')
    p.add_argument('--keys', type=int, default=64)
    p.add_argument('--tcp4-keys', type=int, default=1024)
    p.add_argument('--resident-keys', type=int)
    p.add_argument('--value-bytes', type=int, default=32)
    p.add_argument('--tcp4-value-bytes', type=int, default=64)
    p.add_argument('--key-bytes', type=int, default=8)
    p.add_argument('--pipeline', type=int, default=16)
    p.add_argument('--shared-reads', action='store_true')
    p.add_argument('--seed', type=int, default=158)
    a = p.parse_args()
    if (a.server_cpus is None) != (a.client_cpus is None):
        p.error('set both CPU masks, or leave both automatic')
    if a.server_cpus is None:
        a.server_cpus, a.client_cpus = defaults()
    if set(a.server_cpus) & set(a.client_cpus):
        p.error('client and server CPU masks must be disjoint')
    if a.shared_reads and (a.workloads != ['get'] or a.surfaces != ['tcp4']):
        p.error('--shared-reads is the tcp4 get-only control')
    if (a.resp_version != 2 or 'mget' in a.workloads) and any(not s.startswith('tcp') for s in a.surfaces):
        p.error('RESP3 and MGET research currently require only TCP surfaces')
    if a.wire_driver_manifest and any(not s.startswith('tcp') for s in a.surfaces):
        p.error('--wire-driver-manifest requires only TCP surfaces')
    if a.tracking_state != 'disabled' and any(s not in ('tcp','tcp4') for s in a.surfaces):
        p.error('tracking research requires only TCP surfaces')
    if a.tracking_state == 'self' and a.workloads != ['get']:
        p.error('self tracking requires only the read-only get workload; no invalidation pushes are discarded')
    if a.server_maxclients is not None:
        if not 1 <= a.server_maxclients <= 0xffffffff:
            p.error('--server-maxclients must be in 1..=4294967295')
        if any(s not in ('tcp','tcp4') for s in a.surfaces):
            p.error('--server-maxclients requires only TCP surfaces')
    a.effective_server_maxclients = (a.server_maxclients if a.server_maxclients is not None else
        max(5,len(a.server_cpus)) if a.tracking_state != 'disabled' else len(a.server_cpus))
    needed_clients = max(4 if s=='tcp4' else 1 for s in a.surfaces) + (a.tracking_state!='disabled')
    if (a.tracking_state!='disabled' or a.server_maxclients is not None) and a.effective_server_maxclients < needed_clients:
        p.error('--server-maxclients must cover all measured clients and the tracking spectator')
    if a.server_manifest_format == 'session-b':
        if any(s not in ('tcp', 'tcp4') for s in a.surfaces):
            p.error('session-b manifests require only TCP surfaces; no compatible Native driver is assumed')
        if not a.wire_driver_manifest or not a.session_b_builder:
            p.error('session-b requires --wire-driver-manifest and --session-b-builder')
    elif a.session_b_builder:
        p.error('--session-b-builder requires --server-manifest-format session-b')
    for key in ('blocks','ms','max_ms','timeout','min_batches','max_batches','max_wal_mib','max_driver_mib','keys','tcp4_keys','value_bytes','tcp4_value_bytes','pipeline','mget_keys'):
        if getattr(a,key) <= 0:
            p.error(key+' must be positive')
    if 'mget' in a.workloads and a.mget_keys > 512:
        p.error('MGET key count must not exceed the declared 512-entry framing panel bound')
    if a.keys % a.pipeline or a.tcp4_keys % a.pipeline or a.max_ms < a.ms:
        p.error('KEYS must be divisible by pipeline, max-ms must cover ms')
    if a.resident_keys and a.modes != ['memory']:
        p.error('resident-key control uses Memory only')
    try:
        a.mget_driver_memory_plans = mget_memory_plans(a)
    except ValueError as error:
        p.error(str(error))
    a.storage = a.storage.resolve(); a.storage.mkdir(exist_ok=True, parents=True)
    output = a.output.resolve(); output.mkdir(parents=True, exist_ok=False)
    manifests = {}
    manifest_files = {}
    server_contracts = {}
    server_verification = {}
    builder_identity = session_b.builder_identity(a.session_b_builder) if a.server_manifest_format == 'session-b' else None
    for value in a.role:
        name, filename = value.split('=', 1)
        if not name.replace('_','').replace('-','').isalnum() or name in manifests:
            p.error('role names must be unique alphanumeric labels')
        source = Path(filename).resolve()
        manifest = json.loads(source.read_text())
        if a.server_manifest_format == 'session-b':
            server_contracts[name], server_verification[name] = session_b.validate_manifest(manifest)
        else:
            assert manifest['complete']
            if not a.wire_driver_manifest:
                assert manifest['driver_source_sha256'] == digest(HERE/'driver.rs')
            for binary in manifest['binaries'].values():
                assert digest(binary['path']) == binary['sha256'], 'binary changed after its build manifest'
        manifests[name] = manifest
        manifest_files[name] = dict(path=str(source), sha256=digest(source))
    if len(manifests) < 2:
        p.error('at least two matched roles are required')
    if a.server_manifest_format == 'session-b':
        if len({json.dumps(value, sort_keys=True) for value in server_contracts.values()}) != 1:
            p.error('session-b roles differ in full-service compiler/features/source-configuration contract')
        native_shards = None
        native_shards_status = dict(status='not_measured',
            reason='TCP-only session B receipts have no compatible performance Native driver')
    else:
        # Preserve the original manifest's source-driver and compiler comparison.
        for key in ('profile','checked_in_release_profile','rustc','driver_source_sha256','wrapper_sha256'):
            if len({json.dumps(m[key], sort_keys=True) for m in manifests.values()}) != 1:
                p.error('roles differ in compilation contract: '+key)
        ignored = {'CARGO_TARGET_DIR','CARGO_BUILD_JOBS','CARGO_INCREMENTAL','RUSTC','RUSTC_WRAPPER'}
        # Every measured binary is compiled with --release. Prior dev/test gate
        # settings cannot affect these artifacts; preserve them in the manifests,
        # but compare only environment overrides applicable to this build.
        environments = [{k:v for k,v in m['environment'].items()
                         if k not in ignored and not k.startswith(('CARGO_PROFILE_DEV_', 'CARGO_PROFILE_TEST_'))}
                        for m in manifests.values()]
        if len({json.dumps(v,sort_keys=True) for v in environments}) != 1:
            p.error('roles have different compiler environment overrides')
        for surface in a.surfaces:
            need = 'native-driver' if surface == 'native' else 'commands-driver' if surface in ('commands','request') else 'server'
            if any(need not in m['binaries'] for m in manifests.values()):
                p.error('surface unavailable on a measured revision: '+surface)
        native_shards = {name: int(subprocess.check_output([m['binaries']['native-driver']['path'], 'shards'],
                         preexec_fn=lambda: os.sched_setaffinity(0,a.server_cpus))) for name,m in manifests.items()}
        assert len(set(native_shards.values())) == 1
        native_shards_status = dict(status='measured')
    attachment = wire_attachment(a.wire_driver_manifest, server_contracts if a.server_manifest_format == 'session-b' else manifests) if a.wire_driver_manifest else None
    shared_wire = (attachment['manifest']['binary']['path'] if attachment else
                   next(iter(manifests.values()))['binaries']['wire-driver']['path']
                   if any(s.startswith('tcp') for s in a.surfaces) else None)
    cases = [(s,m,w) for s,m,w in itertools.product(a.surfaces,a.modes,a.workloads)
             if (w != 'queue8192' or m == 'memory') and (s != 'tcp4' or w not in ('push','queue8','queue8192'))]
    meta = dict(harness_sha256={name:digest(HERE/name) for name in ('run.py', 'summary.py', 'build_wire.py', 'session_b.py', 'tracking_control.py')},
                arguments={k:str(v) if isinstance(v,Path) else v for k,v in vars(a).items()},
                manifests=manifests, manifest_files=manifest_files, native_shards=native_shards,
                native_shards_status=native_shards_status, server_contracts=server_contracts,
                server_manifest_verification=server_verification, session_b_builder=builder_identity,
                wire_driver_attachment=attachment,
                tracking_contract=dict(state=a.tracking_state,spectators=0 if a.tracking_state=='disabled' else 1,
                    server_maxclients=a.effective_server_maxclients,server_cpu_affinity=a.server_cpus,
                    all_clients_setup_barrier=a.tracking_state!='disabled',
                    spectator_checks='CLIENT ID/TRACKINGINFO/CONFIG GET maxclients outside CPU/wall measurement; no PING or CACHING',
                    self_workload='GET only, tracking enabled after every setup writer has finished'),
                shared_wire_sha256=digest(shared_wire) if shared_wire else None,
                filesystem=json.loads(subprocess.check_output(['findmnt','--target',str(a.storage),'--json','--output','FSTYPE,SOURCE,TARGET'])),
                platform=dict(zip(('sysname','nodename','release','version','machine'),os.uname())), cases=cases,
                contract='same source driver, CPU masks, native Memory/Write/Sync contract; TCP4 uses group variants. TCP RESP3 validates HELLO 3 before setup. MGET counts one command per request, not per returned key; PIPELINE is commands per batch. Whole-batch latency includes reply checks. Native/commands/request CPU and memory include the driver. TCP CPU and memory cover only the service. No power-loss claim.',
                p99_note='Nearest-rank upper histogram bounds, error below 0.1%; >=1000 samples is a minimum reporting condition, not a precision/confidence claim.')
    (output/'metadata.json').write_text(json.dumps(meta,indent=2)+'\n')
    rng = random.Random(a.seed)
    with (output/'runs.jsonl').open('w') as log:
        for block in range(a.blocks):
            rng.shuffle(cases)
            for case in cases:
                for role in rng.sample(list(manifests), len(manifests)):
                    row = run_cell(a,manifests[role],shared_wire,case,role,block,output)
                    print(json.dumps(row), file=log, flush=True)
                    print(block,role,*case,round(row['commands_per_second']),row['p99_us'],row['batches'],row['minimum_batches_met'],flush=True)
    subprocess.run([os.sys.executable,str(HERE/'summary.py'),str(output)],check=True)


if __name__ == '__main__':
    main()
