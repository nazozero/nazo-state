"""Serial108 fixed-call TCP cells; no product builds and no warm throughput loop."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import resource
import selectors
import signal
import subprocess
import sys
import time

from service_launch import server
from verify import (check_checkpoint, check_snapshot, configuration, phase_names,
                    proc_start_ticks, raw_kib, read, require, strict_json)

HERE = Path(__file__).resolve().parent


def save(path, value):
    pending = path.with_name(path.name + '.pending')
    pending.write_text(json.dumps(value, indent=2, sort_keys=True, allow_nan=False) + '\n')
    pending.replace(path)


def append(stream, value):
    stream.write(json.dumps(value, sort_keys=True, allow_nan=False) + '\n')
    stream.flush()


def stat_identity(path):
    item = Path(path).stat()
    return dict(device=item.st_dev, inode=item.st_ino, bytes=item.st_size,
                mtime_ns=item.st_mtime_ns, ctime_ns=item.st_ctime_ns)


def children_usage():
    value = resource.getrusage(resource.RUSAGE_CHILDREN)
    return dict(utime=value.ru_utime, stime=value.ru_stime,
                minor_faults=value.ru_minflt, major_faults=value.ru_majflt,
                voluntary_context_switches=value.ru_nvcsw,
                involuntary_context_switches=value.ru_nivcsw,
                cumulative_maxrss_kib=value.ru_maxrss,
                scope='All children reaped by this serial runner. Exactly the client is reaped between before_client/after_client, then the server between after_client/after_server. maxrss is cumulative and is not a per-cell balance.')


def snapshot(pid, cpus):
    started = time.monotonic_ns()
    root = Path('/proc') / str(pid)
    clock = (~pid << 3) | 2
    cpu = time.clock_gettime_ns(clock)
    cpu_at = time.monotonic_ns()
    stat = (root / 'stat').read_text()
    status = (root / 'status').read_text()
    smaps = (root / 'smaps_rollup').read_text()
    task_root = root / 'task'
    before = sorted(int(path.name) for path in task_root.iterdir())
    tasks = []
    for tid in before:
        task = task_root / str(tid)
        entry = dict(tid=tid, disappeared=False)
        try:
            entry.update(comm_raw=(task / 'comm').read_text(),
                         status_raw=(task / 'status').read_text(),
                         stat_raw=(task / 'stat').read_text(),
                         schedstat_raw=(task / 'schedstat').read_text(),
                         affinity=sorted(os.sched_getaffinity(tid)))
            entry['start_ticks'] = proc_start_ticks(entry['stat_raw'])
        except (FileNotFoundError, ProcessLookupError) as error:
            entry.update(disappeared=True, error=dict(type=type(error).__name__, message=str(error)))
        tasks.append(entry)
    after = sorted(int(path.name) for path in task_root.iterdir())
    result = dict(pid=pid, started_ns=started, cpu_observed_ns=cpu_at,
        cpu_ns=cpu, clock_id=clock, clock_resolution_seconds=time.clock_getres(clock),
        stat_raw=stat, start_ticks=proc_start_ticks(stat), status_raw=status, smaps_raw=smaps,
        rss_kib=raw_kib(status, 'VmRSS'), hwm_kib=raw_kib(status, 'VmHWM'),
        pss_kib=raw_kib(smaps, 'Pss'),
        threads=int(next(line.split()[1] for line in status.splitlines() if line.startswith('Threads:'))),
        leader_affinity=sorted(os.sched_getaffinity(pid)), tasks=tasks,
        task_ids_before=before, task_ids_after=after, task_roster_stable=before == after,
        ended_ns=time.monotonic_ns(),
        atomic_snapshot=False, transient_task_scope='Disappearing task retained; no live-thread CPU sum substitutes the process CPU clock.')
    check_snapshot(result, cpus)
    return result


class Lines:
    """A bounded nonblocking reader: readiness never leads to an unbounded readline."""
    def __init__(self, pipe, raw):
        self.pipe = pipe
        self.raw = raw
        self.buffer = bytearray()
        self.eof = False
        self.selector = selectors.DefaultSelector()
        os.set_blocking(pipe.fileno(), False)
        self.selector.register(pipe, selectors.EVENT_READ)

    def pump(self, deadline):
        remaining = deadline - time.monotonic()
        if remaining <= 0 or not self.selector.select(remaining):
            raise TimeoutError('client checkpoint/EOF deadline')
        data = os.read(self.pipe.fileno(), 65536)
        if data:
            self.raw.write(data)
            self.raw.flush()
            self.buffer.extend(data)
            require(len(self.buffer) <= 2 * 1024 * 1024, 'client line buffer exceeds declared evidence bound')
        else:
            self.eof = True

    def line(self, deadline):
        while b'\n' not in self.buffer:
            if self.eof:
                raise EOFError('client exited before a complete checkpoint; raw partial bytes retained')
            self.pump(deadline)
        end = self.buffer.index(b'\n') + 1
        result = bytes(self.buffer[:end])
        del self.buffer[:end]
        return result

    def finish(self, deadline):
        require(not self.buffer, 'extra client output after terminal checkpoint')
        while not self.eof:
            self.pump(deadline)
            require(not self.buffer, 'extra client output after terminal checkpoint')
        return True

    def close(self):
        self.selector.close()


def run_cell(panel, cell, case, ref, roles, service_cpus, client_cpu, spec):
    directory = panel / ('cell-' + format(cell['sequence'], '03d'))
    directory.mkdir()
    storage = directory / 'storage'
    storage.mkdir()
    result = dict(cell=cell, directory=directory.name, complete=False, failure=None,
                  started_unix=time.time(), client_exit=dict(waited=False, killed=False, exit_code=None), client_stdout_eof=False,
                  children_usage={}, compiled_branch_observed=False, p99_reportable=False)
    command_server = Path(roles[cell['role']]['server'])
    binary = Path(roles[cell['role']]['driver'])
    result['before_stat'] = dict(server=stat_identity(command_server), driver=stat_identity(binary))
    require(result['before_stat'] == roles[cell['role']]['stat'], 'role ELF changed before cell')
    previous_handler = signal.getsignal(signal.SIGALRM)

    def expired(_number, _frame):
        raise TimeoutError('fixed cell exceeded predeclared180 second deadline')

    signal.signal(signal.SIGALRM, expired)
    signal.setitimer(signal.ITIMER_REAL, spec['timeouts']['cell_seconds'])
    end = time.monotonic() + spec['timeouts']['cell_seconds']
    try:
        with server(command_server, 'memory', service_cpus, storage, 1,
                    directory / 'server-launch.json') as (port, server_pid, effective):
            require(effective == 'memory', 'unexpected effective storage mode')
            result['server_ready'] = snapshot(server_pid, service_cpus)
            result['children_usage']['before_client'] = children_usage()
            command = [str(binary), 'tcp', str(port), case['scenario'], case['method']]
            result['client_command'] = command
            result['client_spawn_attempted'] = False
            child = None
            line_reader = None
            try:
                with (directory / 'client.stderr.log').open('xb') as stderr, \
                     (directory / 'client.stdout.jsonl').open('xb') as raw, \
                     (directory / 'protocol.jsonl').open('x') as protocol, \
                     (directory / 'resources.jsonl').open('x') as resources:
                    try:
                        result['client_spawn_attempted'] = True
                        save(directory / 'result.json', result)
                        child = subprocess.Popen(command, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                            stderr=stderr, cwd=storage, bufsize=0,
                            preexec_fn=lambda: os.sched_setaffinity(0, [client_cpu]))
                        result['client_pid'] = child.pid
                        result['client_observed_affinity'] = sorted(os.sched_getaffinity(child.pid))
                        result['client_exit'] = dict(waited=False, killed=False, exit_code=None)
                        require(os.getpgid(child.pid) == os.getpgrp()
                                and os.getpgid(server_pid) == os.getpgrp(),
                                'owned child escaped the measurement process group')
                        save(directory / 'result.json', result)
                        line_reader = Lines(child.stdout, raw)
                        previous = None
                        for index, phase in enumerate(phase_names(ref)):
                            line = line_reader.line(min(end, time.monotonic() + spec['timeouts']['phase_receive_seconds']))
                            received = dict(event='received', index=index, expected_phase=phase,
                                            observed_ns=time.monotonic_ns(), bytes=len(line),
                                            sha256=hashlib.sha256(line).hexdigest())
                            append(protocol, received)
                            value = strict_json(line.decode('utf-8'))
                            check_checkpoint(value, ref, index, previous)
                            previous = value
                            if phase == 'complete':
                                continue
                            capture = dict(index=index, phase=phase,
                                server=snapshot(server_pid, service_cpus),
                                client=snapshot(child.pid, [client_cpu]))
                            append(resources, capture)
                            require(child.poll() is None, 'client exited while awaiting ACK')
                            append(protocol, dict(event='ack_begin', index=index, phase=phase,
                                                  bytes=3, observed_ns=time.monotonic_ns()))
                            written = child.stdin.write(b'go\n')
                            require(written == 3, 'partial checkpoint ACK write')
                            child.stdin.flush()
                            append(protocol, dict(event='ack_end', index=index, phase=phase,
                                                  bytes=3, observed_ns=time.monotonic_ns()))
                        result['client_stdout_eof'] = line_reader.finish(min(end, time.monotonic() + 30))
                        child.wait(timeout=max(0.01, end - time.monotonic()))
                        require(child.returncode == 0, 'client terminal checkpoint followed by failure')
                        result['terminal'] = previous
                    finally:
                        if child is not None:
                            if child.poll() is None:
                                result['client_exit']['killed'] = True
                                child.kill()
                            child.wait()
                            result['client_exit'].update(waited=True, exit_code=child.returncode)
                            if line_reader is not None:
                                line_reader.close()
                            if child.stdin is not None:
                                child.stdin.close()
                            if child.stdout is not None:
                                child.stdout.close()
                            save(directory / 'result.json', result)
            finally:
                result['children_usage']['after_client'] = children_usage()
            result['server_after_client_exit'] = snapshot(server_pid, service_cpus)
        result['children_usage']['after_server'] = children_usage()
        result['after_stat'] = dict(server=stat_identity(command_server), driver=stat_identity(binary))
        require(result['after_stat'] == result['before_stat'], 'ELF file identity changed during cell')
        result['complete'] = True
    except BaseException as error:
        result['failure'] = dict(type=type(error).__name__, message=str(error))
        raise
    finally:
        signal.setitimer(signal.ITIMER_REAL, 0)
        signal.signal(signal.SIGALRM, previous_handler)
        result['ended_unix'] = time.time()
        result['children_usage'].setdefault('after_server', children_usage())
        save(directory / 'result.json', result)
        with (panel / 'runs.jsonl').open('a') as stream:
            append(stream, result)
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--roles', type=Path, required=True)
    parser.add_argument('--output', type=Path, required=True)
    parser.add_argument('--service-cpus', required=True)
    parser.add_argument('--client-cpu', type=int, required=True)
    args = parser.parse_args()
    panel = args.output.resolve()
    panel.mkdir(parents=True, exist_ok=False)
    state = dict(schema='pr158-compiled-body-fixed-phase-tcp-run-r1', complete=False,
                 cells_completed=0, failure=None, product_builds=False, started_unix=time.time())

    def interrupted(number, _frame):
        raise InterruptedError('fixed-call runner interrupted by signal ' + str(number))

    signal.signal(signal.SIGINT, interrupted)
    signal.signal(signal.SIGTERM, interrupted)
    try:
        require(os.getpid() == os.getpgrp(), 'runner must be the leader of its owned session/group')
        spec, refs, order = configuration()
        raw_roles = read(args.roles)
        require(set(raw_roles) == {'p0', 'c0', 'p1'}, 'role map differs')
        roles = {role: raw_roles[role] for role in spec['role_order']}
        cpus = [int(value) for value in args.service_cpus.split(',')]
        require(cpus and len(cpus) == len(set(cpus)) and args.client_cpu not in cpus,
                'service/client CPU masks overlap or are empty')
        require(set(cpus + [args.client_cpu]) <= set(os.sched_getaffinity(0)),
                'declared CPU is unavailable')
        plan = dict(specification=spec, order=order, roles=roles,
                    service_cpus=cpus, client_cpu=args.client_cpu,
                    PID_scope='All children stay in this one owned outer process group. No nested setsid.',
                    destructor_scope='Client transport Drop and waited-child CPU retained. Service is killed/reaped after successful client exit; no service destructor balance claim.')
        save(panel / 'plan.json', plan)
        save(panel / 'run.json', state)
        cases = {case['id']: case for case in spec['cases']}
        for cell in order:
            case = cases[cell['case_id']]
            run_cell(panel, cell, case, refs[(case['scenario'], case['method'])],
                     roles, cpus, args.client_cpu, spec)
            state['cells_completed'] += 1
            save(panel / 'run.json', state)
            print(json.dumps(dict(sequence=cell['sequence'], role=cell['role'],
                                  block=cell['block'], case_id=cell['case_id'], complete=True)), flush=True)
        state['complete'] = True
    except BaseException as error:
        state['failure'] = dict(type=type(error).__name__, message=str(error))
        raise
    finally:
        state['ended_unix'] = time.time()
        save(panel / 'run.json', state)


if __name__ == '__main__':
    main()
