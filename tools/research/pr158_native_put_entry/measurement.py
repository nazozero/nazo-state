"""Paired Linux TCP, Native and optional EmbeddedCommands regression experiment."""
import contextlib
from collections import Counter
import hashlib
import json
import os
from pathlib import Path
import selectors
import signal
import shutil
import socket
import subprocess
import tempfile
import time
import traceback
import weakref
import process_metrics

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


_STDOUT_BUFFERS = weakref.WeakKeyDictionary()


def read_line(child, timeout, transcript=None, tick=None):
    """A deadline covers the complete line, including a stalled partial JSON."""
    deadline = time.monotonic() + timeout
    buffer = _STDOUT_BUFFERS.setdefault(child, bytearray())
    try:
        with selectors.DefaultSelector() as selector:
            selector.register(child.stdout, selectors.EVENT_READ)
            while b'\n' not in buffer:
                remaining = deadline - time.monotonic()
                if remaining <= 0:
                    raise TimeoutError('complete stdout line deadline expired')
                if tick is not None:
                    tick()
                if not selector.select(min(remaining, 0.01) if tick else remaining):
                    continue
                chunk = os.read(child.stdout.fileno(), 65536)
                if not chunk:
                    raise RuntimeError(f'process exited at a line barrier: {child.poll()}')
                buffer.extend(chunk)
        end = buffer.index(b'\n') + 1
        line = bytes(buffer[:end]).decode('utf-8')
        del buffer[:end]
        if transcript is not None:
            transcript.append(line)
        return line
    except BaseException:
        if buffer and transcript is not None:
            transcript.append(bytes(buffer).decode('utf-8', errors='replace'))
            buffer.clear()
        raise


def read_result(child, timeout, transcript=None, tick=None):
    return json.loads(read_line(child, timeout, transcript, tick))


DRIVER_ENV = ('OWNER', 'VALUE_BYTES', 'KEYS', 'RESIDENT_KEYS', 'KEY_BYTES', 'PIPELINE',
              'BATCH_LIMIT', 'MIN_BATCHES', 'MAX_MS', 'COMMAND_API', 'HISTOGRAM',
              'REQUEST_BYTE_LIMIT', 'HOLD_AFTER_VERIFY', 'WAL_BUDGET_SIGNAL')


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


def terminate_server(child, directory, label, completed):
    before = child.poll()
    sent, code, error = False, None, None
    try:
        if before is None:
            child.kill()
            sent = True
        code = child.wait(timeout=10)
        if completed and not (sent and code == -signal.SIGKILL):
            raise RuntimeError('service did not reach the verified SIGKILL boundary')
    except BaseException as failure:
        error = repr(failure)
        raise
    finally:
        (directory/(label+'-exit.json')).write_text(json.dumps(dict(
            pid=child.pid, boundary_completed=completed, exit_before_signal=before,
            sigkill_sent=sent, exit=code, exit_after_attempt=child.poll(), error=error,
            sigkill_verified=completed and sent and code == -signal.SIGKILL))+'\n')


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
        completed = False
        failed = False
        startup = []
        try:
            line = read_line(child, 90, startup).strip()
            if child.poll() is not None:
                raise RuntimeError('server failed: '+(directory/(label+'.log')).read_text()[-2000:])
            port = int(line.rsplit(':', 1)[1])
            with socket.create_connection(('127.0.0.1', port), timeout=5):
                pass
            yield port, child.pid, effective
            completed = True
        except BaseException:
            failed = True
            raise
        finally:
            (directory/(label+'-startup.txt')).write_text(''.join(startup))
            try:
                terminate_server(child, directory, label, completed)
            except BaseException:
                if not failed:
                    raise
            finally:
                child.stdout.close()


def quantile(histogram, percent):
    rank = (sum(histogram.values())*percent+99)//100
    for ns, count in sorted(histogram.items()):
        rank -= count
        if rank <= 0:
            return ns/1000
    raise ValueError('empty histogram')


def file_bytes(directory):
    logical = allocated = 0
    for path in directory.rglob('*'):
        try:
            if not path.is_file():
                continue
            stat = path.stat()
        except FileNotFoundError:
            # Concurrently removed owned files no longer consume this budget.
            continue
        logical += stat.st_size
        allocated += stat.st_blocks * 512
    return dict(logical=logical, allocated=allocated)


class WalBudget:
    """Watch actual owned bytes; no candidate-specific encoding prediction."""
    interval = 0.01
    reserve = 512 * 1024 * 1024

    def __init__(self, directory, limit, children, enabled):
        self.directory, self.limit, self.children = directory, limit, children
        self.enabled = enabled
        self.next = 0.0
        self.samples = []
        self.stop = None

    def __call__(self, force=False):
        now = time.monotonic()
        if not self.enabled or self.stop is not None or (not force and now < self.next):
            return
        self.next = now + self.interval
        sizes = file_bytes(self.directory)
        free = shutil.disk_usage(self.directory).free
        sample = dict(monotonic_ns=time.monotonic_ns(), **sizes, free_bytes=free)
        self.samples.append(sample)
        if max(sizes.values()) >= self.limit or free < self.reserve:
            self.stop = dict(sample, reason='owned bytes' if max(sizes.values()) >= self.limit else 'free reserve',
                             signaled=[], already_exited=[])
            for child in self.children:
                if child.poll() is None:
                    child.send_signal(signal.SIGUSR1)
                    self.stop['signaled'].append(child.pid)
                else:
                    self.stop['already_exited'].append(child.pid)

    def save(self):
        (self.directory/'wal-budget.json').write_text(json.dumps(dict(
            enabled=self.enabled, limit_bytes=self.limit, free_reserve_bytes=self.reserve,
            interval_seconds=self.interval, samples=self.samples, stop=self.stop), indent=2)+'\n')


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
    # Keep the old encoding estimate for review, not as an operation cap. Both
    # arms receive the same actual byte budget and the same boundary monitor.
    cap = a.max_batches
    if mode != 'memory' and shutil.disk_usage(a.storage).free < budget + WalBudget.reserve:
        raise RuntimeError('not enough free storage for the selected WAL budget')
    with cell_directory(a, output, f'{block}-{role}-{surface}-{mode}-{workload}') as directory:
        rows, envs, cmds = [], [], []
        hist = directory/'hist'; hist.mkdir()
        for i in range(clients):
            owner = '' if clients == 1 or a.shared_reads else f'c{i}:'
            envs.append(dict(os.environ, OWNER=owner, VALUE_BYTES=str(width), KEYS=str(keys),
                             RESIDENT_KEYS=str(resident), KEY_BYTES=str(a.key_bytes), PIPELINE=str(a.pipeline),
                             BATCH_LIMIT=str(cap), MIN_BATCHES=str(a.min_batches), MAX_MS=str(a.max_ms),
                             COMMAND_API='request' if surface == 'request' else 'command', HISTOGRAM=str(hist/str(i)),
                             WAL_BUDGET_SIGNAL='1'))
            envs[-1].pop('HOLD_AFTER_VERIFY', None)
            envs[-1].pop('REQUEST_BYTE_LIMIT', None)
            if not tcp and mode != 'memory':
                envs[-1]['HOLD_AFTER_VERIFY'] = '1'
        with (server(manifest['binaries']['server']['path'], mode, a.server_cpus, directory, clients)
              if tcp else contextlib.nullcontext((None, None, mode))) as (port, pid, effective):
            children = []
            logs = []
            transcripts = [[] for _ in range(clients)]
            operation_failed = False
            wal_watch = WalBudget(directory, budget, children, mode != 'memory')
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
                process_ids = ({'server': pid, **{f'client-{i}': child.pid for i, child in enumerate(children)}}
                               if tcp else {'embedded': children[0].pid})
                boundary_before = process_metrics.snapshot(process_ids, before=True)
                system_before = process_metrics.system_snapshot()
                before = boundary_before['server' if tcp else 'embedded']
                controller_before = time.process_time_ns()
                start = time.monotonic_ns()
                for child in children:
                    child.stdin.write('run\n'); child.stdin.flush()
                for i, child in enumerate(children):
                    assert read_result(child, a.timeout, transcripts[i], wal_watch) == {'phase': 'measured'}
                wall = (time.monotonic_ns()-start)/1e9
                wal_watch(force=True)
                controller_after = time.process_time_ns()
                boundary_after = process_metrics.snapshot(process_ids, before=False)
                system_after = process_metrics.system_snapshot()
                after = boundary_after['server' if tcp else 'embedded']
                (directory/'measurement.json').write_text(json.dumps(dict(
                    before=before, after=after, process_before=boundary_before, process_after=boundary_after,
                    system_before=system_before, system_after=system_after,
                    controller_wall_seconds=wall,
                    requested_ms=a.ms, max_ms=a.max_ms, min_batches=a.min_batches,
                    batch_cap_per_client=cap, wal_budget_bytes=budget), indent=2)+'\n')
                for child in children:
                    child.stdin.write('finish\n'); child.stdin.flush()
                for i, child in enumerate(children):
                    row = read_result(child, a.timeout, transcripts[i])
                    if not tcp and mode != 'memory':
                        assert child.poll() is None, 'driver exited before ACK crash boundary'
                        child.kill()
                        code = child.wait(timeout=a.timeout)
                        assert code == -signal.SIGKILL
                        (directory/f'ack-crash-{i}.json').write_text(json.dumps(dict(
                            pid=child.pid, exit=code, final_state_verified=row['final_state_verified'],
                            phase=row['phase'], store_destructor_ran=False))+'\n')
                    else:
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
                try:
                    wal_watch.save()
                except OSError as error:
                    cleanup_errors.append('WAL monitor evidence: '+repr(error))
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
        resources = process_metrics.summarize(boundary_before, boundary_after, commands, tcp)
        result = dict(block=block, role=role, surface=surface, mode=mode, effective_mode=effective,
                      workload=workload, clients=clients, value_bytes=width, keys_per_client=keys,
                      resident_keys_per_client=resident, key_bytes=a.key_bytes,
                      pipeline=a.pipeline if scalar else (33 if workload == 'push' else 64),
                      seconds=elapsed, commands=commands, batches=batches,
                      timed_ack_commands=commands+(batches if workload == 'push' else 0),
                      counted_operation_note=('32 LPUSH per batch; timing/CPU include one reset DEL'
                                              if workload == 'push' else 'all timed acknowledged commands'),
                      commands_per_second=commands/elapsed, p50_us=quantile(histogram,50), p99_us=quantile(histogram,99),
                      cpu_ns=(after['cpu_ns']-before['cpu_ns'])/commands,
                      **{k: after[k] for k in ('rss_kib','pss_kib','peak_rss_kib')},
                      final_state_verified=True, reopen_verified=reopened,
                      reopen_kind='service SIGKILL after verified ACKs then open' if tcp and reopened else ('embedded SIGKILL after verified ACKs and final state then open' if reopened else None),
                      resource_scopes=resources,
                      system_before=system_before, system_after=system_after,
                      controller_cpu_total_ns=controller_after-controller_before,
                      controller_cpu_ns=(controller_after-controller_before)/commands,
                      wal_monitor_checks=len(wal_watch.samples),
                      hit_wal_budget=wal_watch.stop is not None or any(r['budget_stopped'] for r in rows),
                      resource_scope_note='server/clients/total exclude the separately reported measurement controller; aggregate peak RSS is the sum of independent process high-water marks, not a simultaneous peak',
                      tail_sample_target_met=all(r['batches'] >= a.tail_min_batches for r in rows),
                      hit_batch_cap=any(r['batches'] >= cap for r in rows),
                      minimum_batches_met=all(r['minimum_batches_met'] for r in rows),
                      time_target_met=all(r['seconds'] >= a.ms/1000 for r in rows),
                      batch_cap_per_client=cap, wal_file_bytes=wal_size, storage_bytes=sizes,
                      wal_bound_per_batch_per_client=estimated,
                      wal_setup_bound_per_client=setup_bytes,
                      # Keep all per-client counts and percentiles. The pooled P99 is above.
                      samples=rows)
        if tcp:
            for scope in ('clients', 'total'):
                for metric in ('cpu_ns', 'rss_kib', 'pss_kib'):
                    result[scope+'_'+metric] = resources[scope][metric]
        (directory/'result.json').write_text(json.dumps(result, indent=2)+'\n')
        return result
