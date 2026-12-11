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
import traceback

HERE = Path(__file__).resolve().parent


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


def read_result(child, timeout, transcript=None):
    with selectors.DefaultSelector() as selector:
        selector.register(child.stdout, selectors.EVENT_READ)
        if not selector.select(timeout):
            raise TimeoutError('driver barrier timed out')
    line = child.stdout.readline()
    if transcript is not None:
        transcript.append(line)
    if not line:
        raise RuntimeError(f'driver exited at a barrier: {child.poll()}')
    return json.loads(line)


DRIVER_ENV = ('OWNER', 'VALUE_BYTES', 'KEYS', 'RESIDENT_KEYS', 'KEY_BYTES', 'PIPELINE',
              'BATCH_LIMIT', 'MIN_BATCHES', 'MAX_MS', 'COMMAND_API', 'HISTOGRAM',
              'REQUEST_BYTE_LIMIT')


def record_process(directory, stage, command, cores, env=None):
    with (directory/'processes.jsonl').open('a') as log:
        print(json.dumps(dict(stage=stage, command=command, cpus=list(cores),
                              driver_environment={key: (env or os.environ).get(key)
                                                  for key in DRIVER_ENV})), file=log)


def archive_cell(directory, destination, failed):
    destination.mkdir(parents=True, exist_ok=False)
    inventory = dict(failed=failed, complete=False, files={}, retention_errors={})
    files = [source for source in sorted(directory.rglob('*')) if source.is_file()]
    compact = [source for source in files if source.relative_to(directory).parts[0] == 'hist'
               or source.suffix in ('.log', '.txt', '.json', '.jsonl')]

    def save():
        (destination/'files.json').write_text(json.dumps(inventory, indent=2)+'\n')

    def small_files():
        for source in compact:
            relative = source.relative_to(directory)
            try:
                target = destination/relative
                target.parent.mkdir(parents=True, exist_ok=True)
                shutil.copyfile(source, target)
                stat = source.stat()
                inventory['files'][str(relative)] = dict(bytes=stat.st_size,
                    allocated_bytes=stat.st_blocks*512, sha256=digest(target), payload_retained=True)
            except OSError as error:
                inventory['retention_errors'][str(relative)] = repr(error)

    save()
    interrupted = None
    try:
        # Freeze all small raw output before potentially long WAL hashing. If a
        # deadline interrupts hashing, it cannot erase the measured evidence.
        small_files()
        save()
        for source in files:
            if source in compact:
                continue
            relative = str(source.relative_to(directory))
            try:
                stat = source.stat()
                record = dict(bytes=stat.st_size, allocated_bytes=stat.st_blocks*512,
                              sha256=None, payload_retained=False)
                inventory['files'][relative] = record
                record['sha256'] = digest(source)
            except OSError as error:
                inventory['retention_errors'][relative] = repr(error)
        inventory['complete'] = not inventory['retention_errors']
    except BaseException as error:
        interrupted = error
        inventory['archive_interrupted'] = repr(error)
        # The one-shot study deadline may also arrive during the first compact
        # copy. Finish only the compact evidence before TemporaryDirectory exits.
        small_files()
    finally:
        save()
    if not failed:
        if interrupted is not None:
            raise interrupted
        if inventory['retention_errors']:
            raise RuntimeError('cell raw retention incomplete: '+str(destination))


@contextlib.contextmanager
def cell_directory(a, output, label):
    """Keep compact evidence for every phase, including successful/reopen runs."""
    with tempfile.TemporaryDirectory(dir=a.storage) as path:
        directory = Path(path)
        failed = False
        try:
            yield directory
        except BaseException:
            failed = True
            (directory/'failure.txt').write_text(traceback.format_exc())
            raise
        finally:
            if getattr(a, 'retain_raw', False):
                archive_cell(directory, output/'raw'/label, failed)


@contextlib.contextmanager
def server(binary, mode, cores, directory, clients):
    effective = mode if mode == 'memory' or clients == 1 else mode+'-group'
    # This positional argument is a connection limit, not a worker/CPU count.
    cmd = [str(binary), '127.0.0.1:0', str(max(8, clients+1, len(cores)))]
    if mode != 'memory':
        cmd += [str(directory), effective]
    label = 'server-'+str(len(list(directory.glob('server-*.log'))))
    record_process(directory, label, cmd, cores)
    with (directory/(label+'.log')).open('w') as log:
        child = subprocess.Popen(cmd, cwd=directory, stdout=subprocess.PIPE, stderr=log,
                                 text=True, preexec_fn=lambda: os.sched_setaffinity(0, cores))
        try:
            with selectors.DefaultSelector() as selector:
                selector.register(child.stdout, selectors.EVENT_READ)
                if not selector.select(90):
                    raise TimeoutError('server startup')
            line = child.stdout.readline().strip()
            (directory/(label+'-startup.txt')).write_text(line+'\n')
            if child.poll() is not None:
                raise RuntimeError('server failed: '+(directory/(label+'.log')).read_text()[-2000:])
            port = int(line.rsplit(':', 1)[1])
            with socket.create_connection(('127.0.0.1', port), timeout=5):
                pass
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
    with cell_directory(a, output, f'{block}-{role}-{surface}-{mode}-{workload}') as directory:
        rows, envs, cmds = [], [], []
        hist = directory/'hist'; hist.mkdir()
        for i in range(clients):
            owner = '' if clients == 1 or a.shared_reads else f'c{i}:'
            envs.append(dict(os.environ, OWNER=owner, VALUE_BYTES=str(width), KEYS=str(keys),
                             RESIDENT_KEYS=str(resident), KEY_BYTES=str(a.key_bytes), PIPELINE=str(a.pipeline),
                             BATCH_LIMIT=str(cap), MIN_BATCHES=str(a.min_batches), MAX_MS=str(a.max_ms),
                             COMMAND_API='request' if surface == 'request' else 'command', HISTOGRAM=str(hist/str(i))))
        with (server(manifest['binaries']['server']['path'], mode, a.server_cpus, directory, clients)
              if tcp else contextlib.nullcontext((None, None, mode))) as (port, pid, effective):
            children = []
            logs = []
            transcripts = [[] for _ in range(clients)]
            operation_failed = False
            try:
                for i in range(clients):
                    cmd = [str(binary), 'tcp' if tcp else mode, str(port) if tcp else str(directory), workload, str(a.ms)]
                    cmds.append(cmd)
                    log = (directory/f'driver-{i}.log').open('w'); logs.append(log)
                    pins = [a.client_cpus[i % len(a.client_cpus)]] if tcp else a.server_cpus
                    record_process(directory, f'driver-{i}', cmd, pins, envs[i])
                    children.append(subprocess.Popen(cmd, env=envs[i], stdin=subprocess.PIPE,
                        stdout=subprocess.PIPE, stderr=log, text=True, bufsize=1,
                        preexec_fn=lambda pins=pins: os.sched_setaffinity(0, pins)))
                for i, child in enumerate(children):
                    assert read_result(child, a.timeout, transcripts[i]) == {'phase': 'ready'}
                before = sample(pid or children[0].pid)
                start = time.monotonic_ns()
                for child in children:
                    child.stdin.write('run\n'); child.stdin.flush()
                for i, child in enumerate(children):
                    assert read_result(child, a.timeout, transcripts[i]) == {'phase': 'measured'}
                wall = (time.monotonic_ns()-start)/1e9
                after = sample(pid or children[0].pid)
                (directory/'measurement.json').write_text(json.dumps(dict(
                    before=before, after=after, controller_wall_seconds=wall,
                    requested_ms=a.ms, max_ms=a.max_ms, min_batches=a.min_batches,
                    batch_cap_per_client=cap, wal_budget_bytes=budget), indent=2)+'\n')
                for child in children:
                    child.stdin.write('finish\n'); child.stdin.flush()
                for i, child in enumerate(children):
                    row = read_result(child, a.timeout, transcripts[i])
                    assert child.wait(timeout=a.timeout) == 0
                    assert row['batches'] > 0 and row['final_state_verified'] and not row['debug_assertions']
                    rows.append(row)
            except BaseException:
                operation_failed = True
                # Save evidence before the temporary directory is cleaned.
                if not getattr(a, 'retain_raw', False):
                    dest = output/f'failed-{block}-{role}-{surface}-{mode}-{workload}'
                    shutil.copytree(directory, dest, dirs_exist_ok=True)
                raise
            finally:
                cleanup_errors = []
                # Retire every child before any pipe close can raise BrokenPipe.
                for child in children:
                    if child.poll() is None:
                        try:
                            child.kill()
                        except OSError as error:
                            cleanup_errors.append(repr(error))
                for child in children:
                    try:
                        child.wait(timeout=5)
                    except subprocess.TimeoutExpired as error:
                        cleanup_errors.append(repr(error))
                    for pipe in (child.stdin, child.stdout):
                        with contextlib.suppress(OSError):
                            pipe.close()
                for log in logs:
                    log.close()
                for i, transcript in enumerate(transcripts):
                    (directory/f'driver-{i}-stdout.jsonl').write_text(''.join(transcript))
                if cleanup_errors:
                    (directory/'cleanup-errors.json').write_text(json.dumps(cleanup_errors)+'\n')
                    if not operation_failed:
                        raise RuntimeError('driver cleanup did not complete')
        sizes = file_bytes(directory)
        wal = directory/'state.wal'
        wal_size = wal.stat().st_size if wal.exists() else None
        reopened = False
        if mode != 'memory':
            assert (directory/'state.wal').is_file(), 'ordinary native WAL expected'
            with (server(manifest['binaries']['server']['path'], mode, a.server_cpus, directory, clients)
                  if tcp else contextlib.nullcontext((None, None, mode))) as (port, _, _):
                for i, row in enumerate(rows):
                    cmd = [str(binary), 'tcp' if tcp else mode, str(port) if tcp else str(directory),
                           workload, '1', str(row['phase'])]
                    pins = a.client_cpus if tcp else a.server_cpus
                    record_process(directory, f'reopen-{i}', cmd, pins, envs[i])
                    log_path = directory/f'reopen-{i}.log'
                    with log_path.open('w') as log:
                        subprocess.run(cmd, env=envs[i], timeout=a.timeout, check=True,
                                       preexec_fn=lambda: os.sched_setaffinity(0, pins),
                                       stdout=log, stderr=subprocess.STDOUT)
                    got = json.loads(log_path.read_text())
                    assert got == {'reopen_verified': True}
            reopened = True
        histogram = Counter()
        for file in hist.iterdir():
            for line in file.read_text().splitlines():
                ns, count = map(int, line.split()); histogram[ns] += count
        batches = sum(row['batches'] for row in rows)
        assert sum(histogram.values()) == batches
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
                      samples=rows)
        (directory/'result.json').write_text(json.dumps(result, indent=2)+'\n')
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
    p.add_argument('--retain-raw', action='store_true', help='retain all cell logs/histograms and storage hashes, including reopen failures')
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
    meta = dict(harness_sha256={name:digest(HERE/name) for name in ('run.py', 'summary.py')},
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
