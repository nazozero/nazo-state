"""Narrow runtime adapters around the byte-exact inherited Memory run_cell."""
import contextlib
import os
from pathlib import Path
import selectors
import signal
import subprocess
import tempfile
import time
import traceback

from owned import require, save
from perf_parse import (callchain_quality, control_ack_complete, parse_data_header,
                        parse_samples, record_stop_contract)


def stamp():
    return dict(monotonic_ns=time.monotonic_ns(), realtime_ns=time.time_ns())


def proc_evidence(pid):
    root = Path('/proc') / str(pid)
    raw = (root / 'stat').read_text()
    fields = raw.rsplit(')', 1)[1].split()
    status = (root / 'status').read_text()
    exe = root / 'exe'
    info = exe.stat()
    threads = {}
    for task in sorted((root / 'task').iterdir(), key=lambda p: int(p.name)):
        try:
            threads[task.name] = {name: (task / name).read_text() for name in ('stat', 'status')}
            threads[task.name]['affinity'] = sorted(os.sched_getaffinity(int(task.name)))
        except FileNotFoundError:
            threads[task.name] = {'exited_during_snapshot': True}
    return dict(pid=pid, ppid=int(fields[1]), pgrp=int(fields[2]), start_ticks=int(fields[19]),
                uid=next(line.split()[1:] for line in status.splitlines() if line.startswith('Uid:')),
                stat=raw, status=status, maps=(root / 'maps').read_text(),
                executable=os.readlink(exe), executable_stat=dict(device=info.st_dev, inode=info.st_ino,
                     bytes=info.st_size, mtime_ns=info.st_mtime_ns),
                affinity=sorted(os.sched_getaffinity(pid)), threads=threads, **stamp())


def remaining_group_members():
    """The current cell worker remains the unreaped group leader throughout this check."""
    group, own = os.getpgrp(), os.getpid()
    require(group == own, 'cell worker must own a fresh process group')
    found = []
    for directory in Path('/proc').iterdir():
        if not directory.name.isdigit() or int(directory.name) == own:
            continue
        try:
            fields = (directory / 'stat').read_text().rsplit(')', 1)[1].split()
        except FileNotFoundError:
            continue
        if int(fields[2]) == group:
            found.append(dict(pid=int(directory.name), state=fields[0], ppid=int(fields[1])))
    return sorted(found, key=lambda row: row['pid'])


class Children:
    def __init__(self, directory):
        self.directory = directory
        self.known = []
        self.attempts = []

    def spawn(self, command, *, label, **kwargs):
        require(not kwargs.get('start_new_session', False) and 'process_group' not in kwargs,
                'nested sessions/groups are forbidden')
        row = dict(label=label, command=list(map(str, command)), spawn_attempted=True, pid=None, **stamp())
        self.attempts.append(row)
        save(self.directory / 'children.json', self.attempts)
        child = subprocess.Popen(command, **kwargs)
        self.known.append((child, row))
        row['pid'] = child.pid
        require(os.getpgid(child.pid) == os.getpgrp(), 'child left the owned group')
        save(self.directory / 'children.json', self.attempts)
        return child

    def child(self, pid):
        matches = [child for child, _ in self.known if child.pid == pid]
        require(len(matches) == 1 and matches[0].poll() is None, 'profile target is not a live direct child')
        return matches[0]

    def capture(self, command, label, seconds=60):
        out, err = self.directory / (label + '.stdout.txt'), self.directory / (label + '.stderr.txt')
        child = None
        with out.open('x') as stdout, err.open('x') as stderr:
            try:
                child = self.spawn(command, label=label, stdout=stdout, stderr=stderr)
                code = child.wait(timeout=seconds)
                require(code == 0, 'diagnostic tool failed: ' + label)
            finally:
                if child is not None and child.poll() is None:
                    child.kill()
                    child.wait(timeout=5)
        return out

    def retire(self):
        errors = []
        for child, row in self.known:
            try:
                if child.poll() is None:
                    row['cleanup_signal'] = 'SIGKILL'
                    child.kill()
                child.wait(timeout=5)
                row['exit_code'] = child.returncode
                row['reaped'] = True
            except BaseException as error:
                errors.append(dict(pid=child.pid, type=type(error).__name__, message=str(error)))
        deadline = time.monotonic() + 3
        remaining = remaining_group_members()
        while remaining and time.monotonic() < deadline:
            time.sleep(0.05)
            remaining = remaining_group_members()
        state = dict(complete=not errors and not remaining, children=self.attempts,
                     errors=errors, remaining_group_members=remaining, **stamp())
        save(self.directory / 'cleanup.json', state)
        return state


class MeasurementProcesses:
    """Only Popen is intercepted; Memory does not invoke the durable reopen subprocess.run."""
    def __init__(self, children):
        self.children = children

    def Popen(self, command, **kwargs):
        return self.children.spawn(command, label='original-measurement-product', **kwargs)

    def run(self, *args, **kwargs):
        raise ValueError('unexpected durable/reopen subprocess in a Memory-only profile')

    def __getattr__(self, name):
        return getattr(subprocess, name)


class PerfWindow:
    def __init__(self, perf, plan, directory, children, expected_binary):
        self.perf, self.plan, self.directory = perf, plan, directory
        self.children, self.expected_binary = children, expected_binary
        self.child = None
        self.ctl = self.ack = None
        self.output = self.error = None
        self.record = dict(complete=False, controls=[], events=[], target=None,
                           event=plan['event'], clockid=plan['clockid'],
                           requested_frequency_hz=plan['sample_frequency_hz'], call_graph=plan['call_graph'])
        self.persist()

    def persist(self):
        save(self.directory / 'window.json', self.record)

    def event(self, name):
        self.record['events'].append(dict(name=name, **stamp()))
        self.persist()

    def control(self, command):
        require(self.child is not None and self.child.poll() is None, 'perf exited before control ACK')
        request = dict(command=command, sent=stamp(), ack=None)
        self.record['controls'].append(request)
        self.persist()
        encoded = (command + '\n').encode()
        require(os.write(self.ctl, encoded) == len(encoded), 'partial perf control command')
        deadline, data = time.monotonic() + 15, bytearray()
        try:
            with selectors.DefaultSelector() as selector:
                selector.register(self.ack, selectors.EVENT_READ)
                while not control_ack_complete(data):
                    require(self.child.poll() is None, 'perf exited without control ACK')
                    remaining = deadline - time.monotonic()
                    require(remaining > 0, 'perf control ACK timeout')
                    if not selector.select(min(remaining, 1)):
                        continue
                    piece = os.read(self.ack, 64)
                    require(piece, 'perf control ACK pipe closed')
                    data.extend(piece)
            request['ack'] = stamp()
            request['response'] = bytes(data).decode('ascii')
        finally:
            request['received_hex'] = data.hex()
            self.persist()

    def check_target(self, pid, boundary):
        self.children.child(pid)
        evidence = proc_evidence(pid)
        require(evidence['ppid'] == os.getpid() and evidence['pgrp'] == os.getpgrp(),
                'profile target is not the same direct measurement child')
        require(all(int(uid) == os.getuid() for uid in evidence['uid']) and os.getuid() != 0,
                'product must remain the ordinary runner user')
        actual = evidence['executable_stat']
        for field in ('device', 'inode', 'bytes', 'mtime_ns'):
            require(actual[field] == self.expected_binary[field], 'target executable identity changed')
        if self.record['target'] is not None:
            require(self.record['target']['pid'] == pid and
                    self.record['target']['start_ticks'] == evidence['start_ticks'], 'target PID identity changed')
        else:
            self.record['target'] = dict(pid=pid, start_ticks=evidence['start_ticks'],
                                         imported_binary=self.expected_binary)
        save(self.directory / ('target-' + boundary + '.json'), evidence)
        self.persist()

    def start(self, pid):
        require(self.child is None, 'multiple before boundaries are forbidden')
        self.check_target(pid, 'before')
        read_ctl, self.ctl = os.pipe()
        self.ack, write_ack = os.pipe()
        self.output = (self.directory / 'record.stdout.txt').open('x')
        self.error = (self.directory / 'record.stderr.txt').open('x')
        command = [self.perf, 'record', '--event', self.plan['event'], '--freq',
                   str(self.plan['sample_frequency_hz']), '--strict-freq', '--call-graph', self.plan['call_graph'],
                   '--clockid', self.plan['clockid'], '--timestamp', '--sample-cpu', '--inherit',
                   '--no-buildid-cache', '--delay=-1', '--control=fd:' + str(read_ctl) + ',' + str(write_ack),
                   '--pid', str(pid), '--output', str(self.directory / 'perf.data')]
        self.record['command'] = command
        self.event('spawn_disabled_perf')
        try:
            self.child = self.children.spawn(command, label='perf-record', stdout=self.output,
                                             stderr=self.error, pass_fds=(read_ctl, write_ack))
        finally:
            os.close(read_ctl)
            os.close(write_ack)
        self.record['recorder_pid'] = self.child.pid
        self.control('ping')
        recorder = proc_evidence(self.child.pid)
        require(Path(recorder['executable']).samefile(self.perf) and
                all(int(uid) == os.getuid() for uid in recorder['uid']), 'recorder ELF or UID differs')
        save(self.directory / 'recorder-before-enable.json', recorder)
        self.control('enable')
        self.event('enabled_before_original_before_snapshot')

    def disable(self, pid):
        require(self.child is not None, 'after boundary without profiler')
        self.event('all_original_measured_messages_received')
        self.control('disable')
        self.event('disabled_before_original_after_snapshot')
        self.check_target(pid, 'after')
        save(self.directory / 'recorder-after-disable.json', proc_evidence(self.child.pid))

    def stop(self, normal):
        if self.record.get('reaped'):
            return
        failure = None
        try:
            if self.child is not None:
                signals = []
                for sig, timeout in ((signal.SIGINT, 15), (signal.SIGTERM, 5), (signal.SIGKILL, 5)):
                    # A reaped numeric PID is never signalled again.
                    if self.child.poll() is not None:
                        break
                    signals.append(dict(signal=sig.name, **stamp()))
                    self.child.send_signal(sig)
                    try:
                        self.child.wait(timeout=timeout)
                    except subprocess.TimeoutExpired:
                        continue
                self.record['stop_signals'] = signals
                require(self.child.poll() is not None, 'perf could not be reaped')
                self.child.wait()
                self.record['reaped'] = True
                self.record['exit_code'] = self.child.returncode
                if normal:
                    self.record['stop_contract'] = record_stop_contract(
                        self.child.returncode, [s['signal'] for s in signals], self.record['controls'])
                    self.record['complete'] = True
        except BaseException as error:
            failure = error
            self.record['stop_failure'] = dict(type=type(error).__name__, message=str(error))
        finally:
            for name in ('ctl', 'ack'):
                fd = getattr(self, name)
                if fd is not None:
                    os.close(fd)
                    setattr(self, name, None)
            for stream in (self.output, self.error):
                if stream is not None and not stream.closed:
                    stream.close()
            self.persist()
        if failure is not None:
            raise failure

    def reports(self):
        data = str(self.directory / 'perf.data')
        require(self.record['complete'], 'reports require a complete sampling window')
        with open(data, 'rb') as stream:
            header = parse_data_header(stream.read(104), os.fstat(stream.fileno()).st_size)
        save(self.directory / 'data-header.json', header)
        self.children.capture([self.perf, 'evlist', '--input', data, '-v'], 'evlist')
        self.children.capture([self.perf, 'buildid-list', '--input', data], 'buildids')
        shared = [self.perf, 'report', '--input', data, '--stdio', '--stdio-color', 'never', '--header',
                  '--percent-limit', '0', '--sort', 'comm,dso,symbol,srcline', '-F', '+period,sample']
        self.children.capture(shared + ['--no-children', '--call-graph', 'none'], 'self-report', 120)
        self.children.capture(shared + ['--children', '--call-graph', 'graph,0,0,caller,function'],
                              'inclusive-report', 120)
        self.children.capture([self.perf, 'script', '--input', data, '--ns', '--full-source-path',
                               '--show-lost-events', '--show-task-events', '--show-mmap-events',
                               '-F', 'comm,pid,tid,time,event,ip,sym,dso,srcline,period'], 'stacks', 120)
        index = self.children.capture([self.perf, 'script', '--input', data, '--ns',
                                       '-F', 'pid,tid,time,event,period'], 'sample-index', 120)
        enabled = next(row for row in self.record['controls'] if row['command'] == 'enable')
        disabled = next(row for row in self.record['controls'] if row['command'] == 'disable')
        samples = parse_samples(index.read_text(), self.record['target']['pid'],
                                enabled['sent']['monotonic_ns'], disabled['ack']['monotonic_ns'])
        stacks = (self.directory / 'stacks.stdout.txt').read_text()
        # Every callchain frame is retained, including unresolved and truncated stacks.
        quality = dict(**samples, **callchain_quality(stacks), data_header=header,
                       note='Nonempty source attribution is required; this does not prove every stack is complete. '
                            'DWARF collection is bounded to 8192 bytes. Raw self/inclusive/stacks and all warnings remain.')
        save(self.directory / 'quality.json', quality)
        require(quality['complete'], 'profile lacks source/callchain evidence or reports lost records')
        self.record['data_reports_complete'] = True
        self.persist()
        return quality


class Adapter:
    def __init__(self, measurement, children, window, output):
        self.measurement, self.children, self.window, self.output = measurement, children, window, output
        self.original_snapshot = measurement.process_metrics.snapshot
        self.original_archive = measurement.archive_cell
        self.pending = []

    def install(self):
        self.measurement.subprocess = MeasurementProcesses(self.children)
        self.measurement.process_metrics.snapshot = self.snapshot
        self.measurement.cell_directory = self.cell_directory

    def snapshot(self, process_ids, before):
        target = process_ids['server'] if 'server' in process_ids else process_ids['embedded']
        if before:
            self.window.start(target)
            result = self.original_snapshot(process_ids, before=True)
            self.window.event('original_before_snapshot_complete')
            return result
        self.window.disable(target)
        result = self.original_snapshot(process_ids, before=False)
        self.window.event('original_after_snapshot_complete')
        self.window.stop(normal=True)
        return result

    @contextlib.contextmanager
    def cell_directory(self, a, output, label):
        # Preserve the temporary directory even on unproven cleanup. Archive only after every
        # known child is reaped and this still-live leader has verified group quiescence.
        directory = Path(tempfile.mkdtemp(dir=a.storage))
        entry = dict(directory=directory, destination=output / 'raw' / label, failed=False)
        self.pending.append(entry)
        try:
            yield directory
        except BaseException:
            entry['failed'] = True
            (directory / 'failure.txt').write_text(traceback.format_exc())
            raise

    def archive(self, cleanup):
        require(cleanup['complete'], 'refusing to hash/archive possibly live original logs')
        require(not remaining_group_members(), 'group changed before original raw retention')
        for entry in self.pending:
            self.original_archive(entry['directory'], entry['destination'], entry['failed'])
