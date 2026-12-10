#!/usr/bin/env python3
"""Run the unchanged release command with bounded, read-only resource samples."""
import datetime
import json
import os
from pathlib import Path
import signal
import subprocess
import sys
import threading


def read(path):
    try:
        return path.read_text().strip()
    except OSError as error:
        return str(error)


def run(command):
    try:
        result = subprocess.run(command, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                                text=True, timeout=3, check=False)
        return result.stdout.strip()
    except (OSError, subprocess.TimeoutExpired) as error:
        return str(error)


def sample(phase, child):
    rows = run(['ps', '-eo', 'pid=,ppid=,pgid=,stat=,rss=,vsz=,etime=,comm=']).splitlines()
    processes = []
    for row in rows:
        fields = row.split(None, 7)
        if len(fields) == 8 and (fields[7] in ('rustc', 'cargo', 'Runner.Worker', 'Runner.Listener')
                                or fields[0] in (str(child.pid), str(os.getpid()), str(os.getppid()))):
            processes.append(dict(zip(('pid', 'ppid', 'pgid', 'state', 'rss_kib', 'vsz_kib', 'elapsed', 'command'), fields)))
            processes[-1]['status'] = '\n'.join(line for line in read(Path('/proc')/fields[0]/'status').splitlines()
                                               if line.startswith(('State:', 'VmPeak:', 'VmHWM:', 'VmRSS:', 'Threads:')))
    membership = read(Path('/proc/self/cgroup'))
    roots = {Path('/sys/fs/cgroup'), Path('/sys/fs/cgroup/memory')}
    for line in membership.splitlines():
        parts = line.split(':', 2)
        if len(parts) == 3 and (not parts[1] or 'memory' in parts[1].split(',')):
            base = Path('/sys/fs/cgroup') if not parts[1] else Path('/sys/fs/cgroup/memory')
            roots.add(base/parts[2].lstrip('/'))
    memory = {str(root/name):read(root/name) for root in sorted(roots) for name in (
        'memory.current', 'memory.peak', 'memory.max', 'memory.events', 'memory.events.local',
        'memory.swap.current', 'memory.swap.max', 'memory.usage_in_bytes',
        'memory.max_usage_in_bytes', 'memory.limit_in_bytes', 'memory.failcnt') if (root/name).exists()}
    print('release-observe ' + json.dumps(dict(phase=phase, utc=datetime.datetime.now(datetime.timezone.utc).isoformat(),
                                              processes=processes, cgroup_membership=membership, memory=memory,
                                              disk=run(['df', '-B1', '.']))), flush=True)


def main():
    if len(sys.argv) < 2:
        raise SystemExit('usage: release_observe.py command [arguments...]')
    child = subprocess.Popen(sys.argv[1:])
    stop = threading.Event()

    def monitor():
        while not stop.is_set():
            try:
                sample('running', child)
            except Exception as error:
                print('release-observe sampler-error: ' + str(error), flush=True)
            if stop.wait(15):
                break

    def forward(signum, _frame):
        if child.poll() is None:
            try:
                child.send_signal(signum)
            except ProcessLookupError:
                pass

    signal.signal(signal.SIGTERM, forward)
    signal.signal(signal.SIGINT, forward)
    thread = threading.Thread(target=monitor, name='release-resource-observer', daemon=True)
    thread.start()
    try:
        result = child.wait()
    finally:
        stop.set()
        thread.join(timeout=8)
    try:
        sample('finished', child)
    except Exception as error:
        print('release-observe final-sampler-error: ' + str(error), flush=True)
    # subprocess uses negative signal numbers; shells report 128 + signal.
    status = result if result >= 0 else 128 - result
    print(f'release-observe command-returncode={result} shell-status={status}', flush=True)
    raise SystemExit(status)


if __name__ == '__main__':
    main()
