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
import subprocess
import tempfile
import time

from service_launch import server, save as save_evidence

HERE = Path(__file__).resolve().parent
ADAPTER = 'pr158-unified-measure-r1'


def digest(path):
    with Path(path).open('rb') as f:
        return hashlib.file_digest(f, 'sha256').hexdigest()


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
    for line in Path(f'/proc/{pid}/smaps_rollup').read_text().splitlines():
        if line.startswith('Pss:'):
            row['pss_kib'] = int(line.split()[1])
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


@contextlib.contextmanager
def cell_directory(storage, evidence, state):
    """Keep failed state until known writers stop; unknown ownership stays in storage."""
    directory = Path(tempfile.mkdtemp(dir=storage))
    remove = False
    try:
        yield directory
        remove = True
    except BaseException as error:
        quiet = (state['driver_launch_attempts'] == state['driver_count']
                 and state['drivers_waited'] and not state['reopen_in_progress'])
        server_states = []
        for path in state['server_records']:
            try:
                record = json.loads(Path(path).read_text())
                server_states.append(record)
                quiet = quiet and record['pid'] is not None and record['cleanup']['waited']
            except (OSError, ValueError, KeyError):
                quiet = False
        failure = dict(schema=ADAPTER, complete=False,
                       failure=dict(type=type(error).__name__, message=str(error)),
                       temporary_directory=str(directory), known_writers_waited=quiet,
                       state=state, server_states=server_states,
                       outer_owned_group_quiescence_required=True)
        save_evidence(evidence/'failure.json', failure)
        if quiet:
            # Initial and reopen servers have already exited their context managers.
            shutil.copytree(directory, evidence/'failed-state')
            remove = True
        # If the launch identity or cleanup is unknown, leave the original directory.
        # The root owner must prove group quiescence before hashing or archiving it.
        raise
    finally:
        if remove:
            shutil.rmtree(directory)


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
                  'get':0, 'nx_fail':0}[workload]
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
    evidence = output/'cells'/f'{block:03d}-{role}-{surface}-{mode}-{workload}'
    evidence.mkdir(parents=True, exist_ok=False)
    state = dict(driver_launch_attempts=0, driver_count=0, drivers_waited=False,
                 reopen_in_progress=False, server_records=[])
    if tcp:
        state['server_records'].append(str(evidence/'server-initial.json'))
    with cell_directory(a.storage, evidence, state) as directory:
        rows, envs, cmds = [], [], []
        hist = directory/'hist'; hist.mkdir()
        for i in range(clients):
            owner = '' if clients == 1 or a.shared_reads else f'c{i}:'
            envs.append(dict(os.environ, OWNER=owner, VALUE_BYTES=str(width), KEYS=str(keys),
                             RESIDENT_KEYS=str(resident), KEY_BYTES=str(a.key_bytes), PIPELINE=str(a.pipeline),
                             BATCH_LIMIT=str(cap), MIN_BATCHES=str(a.min_batches), MAX_MS=str(a.max_ms),
                             COMMAND_API='request' if surface == 'request' else 'command', HISTOGRAM=str(hist/str(i))))
        with (server(manifest['binaries']['server']['path'], mode, a.server_cpus, directory, clients,
                     evidence/'server-initial.json')
              if tcp else contextlib.nullcontext((None, None, mode))) as (port, pid, effective):
            children = []
            logs = []
            readiness, observed_results = [], []
            try:
                for i in range(clients):
                    cmd = [str(binary), 'tcp' if tcp else mode, str(port) if tcp else str(directory), workload, str(a.ms)]
                    cmds.append(cmd)
                    log = (directory/f'driver-{i}.log').open('w'); logs.append(log)
                    pins = [a.client_cpus[i % len(a.client_cpus)]] if tcp else a.server_cpus
                    state['driver_launch_attempts'] += 1
                    children.append(subprocess.Popen(cmd, env=envs[i], stdin=subprocess.PIPE,
                        stdout=subprocess.PIPE, stderr=log, text=True, bufsize=1,
                        preexec_fn=lambda pins=pins: os.sched_setaffinity(0, pins)))
                    state['driver_count'] = len(children)
                for index, child in enumerate(children):
                    value = read_result(child, a.timeout)
                    readiness.append(dict(client=index, value=value))
                    assert value == {'phase': 'ready'}
                before = sample(pid or children[0].pid)
                start = time.monotonic_ns()
                for child in children:
                    child.stdin.write('run\n'); child.stdin.flush()
                for child in children:
                    assert read_result(child, a.timeout) == {'phase': 'measured'}
                wall = (time.monotonic_ns()-start)/1e9
                after = sample(pid or children[0].pid)
                for child in children:
                    child.stdin.write('finish\n'); child.stdin.flush()
                for child in children:
                    row = read_result(child, a.timeout)
                    observed_results.append(row)
                    assert child.wait(timeout=a.timeout) == 0
                    assert row['batches'] > 0 and row['final_state_verified'] and not row['debug_assertions']
                    rows.append(row)
            finally:
                exits = []
                for index, child in enumerate(children):
                    before_cleanup = child.poll()
                    if before_cleanup is None:
                        child.kill()
                    child.wait()
                    exits.append(dict(client=index, pid=child.pid, waited=True,
                        exit_code_before_cleanup=before_cleanup,
                        kill_requested=before_cleanup is None,
                        exit_code_after_wait=child.returncode))
                    child.stdin.close(); child.stdout.close()
                state['drivers_waited'] = True
                save_evidence(evidence/'commands.json', cmds)
                save_evidence(evidence/'driver-protocol.json', dict(
                    ready=readiness, result=observed_results,
                    scope='Parsed stdout outside the original measured interval; measured barrier checks are unchanged.'))
                save_evidence(evidence/'driver-exits.json', exits)
                for log in logs:
                    log.close()
                if state['driver_launch_attempts'] == state['driver_count']:
                    for file in directory.glob('driver-*.log'):
                        shutil.copy2(file, evidence/file.name)
        sizes = file_bytes(directory)
        wal = directory/'state.wal'
        wal_size = wal.stat().st_size if wal.exists() else None
        reopened = False
        if mode != 'memory':
            assert (directory/'state.wal').is_file(), 'ordinary native WAL expected'
            if tcp:
                state['server_records'].append(str(evidence/'server-reopen.json'))
            with (server(manifest['binaries']['server']['path'], mode, a.server_cpus, directory, clients,
                         evidence/'server-reopen.json')
                  if tcp else contextlib.nullcontext((None, None, mode))) as (port, _, _):
                for i, row in enumerate(rows):
                    cmd = [str(binary), 'tcp' if tcp else mode, str(port) if tcp else str(directory),
                           workload, '1', str(row['phase'])]
                    pins = a.client_cpus if tcp else a.server_cpus
                    state['reopen_in_progress'] = True
                    raw = subprocess.check_output(cmd, env=envs[i], timeout=a.timeout,
                                    preexec_fn=lambda: os.sched_setaffinity(0, pins), stderr=subprocess.STDOUT)
                    state['reopen_in_progress'] = False
                    (evidence/f'reopen-{i}.stdout.log').write_bytes(raw)
                    save_evidence(evidence/f'reopen-{i}.json', dict(command=cmd, exit_code=0,
                        requested_affinity=list(pins), successful_check_output_waited=True))
                    got = json.loads(raw)
                    assert got == {'reopen_verified': True}
            reopened = True
        histogram = Counter()
        for file in hist.iterdir():
            for line in file.read_text().splitlines():
                ns, count = map(int, line.split()); histogram[ns] += count
        batches = sum(row['batches'] for row in rows)
        assert sum(histogram.values()) == batches
        # Preserve the already-written raw histograms after the timed window and
        # all correctness/reopen checks. The Rust driver and measured work do not change.
        saved_histograms = output/'histograms'/f'{block:03d}-{role}-{surface}-{mode}-{workload}'
        saved_histograms.mkdir(parents=True, exist_ok=False)
        histogram_receipt = []
        for file in sorted(hist.iterdir()):
            destination = saved_histograms/file.name
            shutil.copy2(file, destination)
            assert digest(destination) == digest(file)
            histogram_receipt.append(dict(path=str(destination), sha256=digest(destination), bytes=destination.stat().st_size))
        commands = sum(row['commands'] for row in rows)
        elapsed = rows[0]['seconds'] if clients == 1 else wall
        result = dict(block=block, role=role, surface=surface, mode=mode, effective_mode=effective,
                      workload=workload, clients=clients, value_bytes=width, keys_per_client=keys,
                      resident_keys_per_client=resident, key_bytes=a.key_bytes,
                      pipeline=a.pipeline if scalar else (33 if workload == 'push' else 64),
                      seconds=elapsed, commands=commands, batches=batches,
                      commands_per_second=commands/elapsed, p50_us=quantile(histogram,50), p99_us=quantile(histogram,99),
                      cpu_ns=(after['cpu_ns']-before['cpu_ns'])/commands,
                      **{k: after[k] for k in ('rss_kib','pss_kib','peak_rss_kib')},
                      final_state_verified=True, reopen_verified=reopened,
                      reopen_kind='service SIGKILL then open' if tcp and reopened else ('driver normal exit then open' if reopened else None),
                      minimum_batches_met=all(r['minimum_batches_met'] for r in rows),
                      time_target_met=all(r['seconds'] >= a.ms/1000 for r in rows),
                      batch_cap_per_client=cap, wal_file_bytes=wal_size, storage_bytes=sizes,
                      wal_bound_per_batch_per_client=estimated,
                      wal_setup_bound_per_client=setup_bytes,
                      # Keep all per-client counts and percentiles. The pooled P99 is above.
                      samples=rows, histograms=histogram_receipt,
                      process_before=before, process_after=after,
                      process_evidence_directory=str(evidence), measurement_adapter=ADAPTER)
        return result


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('--role', action='append', required=True, metavar='NAME=MANIFEST')
    p.add_argument('--output', required=True, type=Path)
    p.add_argument('--storage', required=True, type=Path)
    p.add_argument('--surfaces', nargs='+', choices=['native','tcp','tcp4','commands','request'], default=['native','tcp','tcp4'])
    p.add_argument('--modes', nargs='+', choices=['memory','write','sync'], default=['memory','write','sync'])
    p.add_argument('--workloads', nargs='+', choices=['push','mixed20','mixed50','queue8','queue8192','get','set','nx_fail','hash50'], default=['push','mixed20','mixed50','queue8','queue8192'])
    p.add_argument('--server-cpus', type=cpu_set)
    p.add_argument('--client-cpus', type=cpu_set)
    p.add_argument('--blocks', type=int, default=3)
    p.add_argument('--ms', type=int, default=1000)
    p.add_argument('--max-ms', type=int, default=15000)
    p.add_argument('--timeout', type=int, default=120)
    p.add_argument('--min-batches', type=int, default=1000)
    p.add_argument('--max-batches', type=int, default=10000000)
    p.add_argument('--max-wal-mib', type=int, default=1024)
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
    for key in ('blocks','ms','max_ms','timeout','min_batches','max_batches','max_wal_mib','keys','tcp4_keys','value_bytes','tcp4_value_bytes','pipeline'):
        if getattr(a,key) <= 0:
            p.error(key+' must be positive')
    if a.keys % a.pipeline or a.tcp4_keys % a.pipeline or a.max_ms < a.ms:
        p.error('KEYS must be divisible by pipeline, max-ms must cover ms')
    if a.resident_keys and a.modes != ['memory']:
        p.error('resident-key control uses Memory only')
    a.storage = a.storage.resolve(); a.storage.mkdir(exist_ok=True, parents=True)
    output = a.output.resolve(); output.mkdir(parents=True, exist_ok=False)
    manifests = {}
    for value in a.role:
        name, filename = value.split('=', 1)
        if not name.replace('_','').replace('-','').isalnum() or name in manifests:
            p.error('role names must be unique alphanumeric labels')
        manifest = json.loads(Path(filename).read_text())
        assert manifest['complete'] and manifest['driver_source_sha256'] == digest(HERE/'driver.rs')
        for binary in manifest['binaries'].values():
            assert digest(binary['path']) == binary['sha256'], 'binary changed after its build manifest'
        manifests[name] = manifest
    if len(manifests) < 2:
        p.error('at least two matched roles are required')
    # Stop profile/source-driver drift rather than silently compare unlike builds.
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
    shared_wire = (next(iter(manifests.values()))['binaries']['wire-driver']['path']
                   if any(s.startswith('tcp') for s in a.surfaces) else None)
    cases = [(s,m,w) for s,m,w in itertools.product(a.surfaces,a.modes,a.workloads)
             if (w != 'queue8192' or m == 'memory') and (s != 'tcp4' or w not in ('push','queue8','queue8192'))]
    meta = dict(measurement_adapter=ADAPTER,
                harness_sha256={name:digest(HERE/name) for name in ('run.py', 'summary.py', 'service_launch.py')},
                arguments={k:str(v) if isinstance(v,Path) else v for k,v in vars(a).items()},
                manifests=manifests, native_shards=native_shards,
                shared_wire_sha256=digest(shared_wire) if shared_wire else None,
                filesystem=json.loads(subprocess.check_output(['findmnt','--target',str(a.storage),'--json','--output','FSTYPE,SOURCE,TARGET'])),
                platform=dict(zip(('sysname','nodename','release','version','machine'),os.uname())), cases=cases,
                contract='same source driver, CPU masks, native Memory/Write/Sync contract; TCP4 uses group variants. Whole-batch latency includes reply checks. Native/commands/request CPU and memory include the driver. TCP CPU and memory cover only the service. No power-loss claim.',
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
