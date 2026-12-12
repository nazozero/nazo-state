"""Linux process counters at the existing measurement barriers.

CPU is the high-resolution process clock (all threads). TCP exposes the server,
clients, and their sum separately; embedded measurements include their driver.
RSS sums can double-count shared pages, so PSS is retained alongside RSS.
"""
from pathlib import Path
import os
import time


def _sample(pid):
    proc = Path('/proc') / str(pid)
    stat = (proc / 'stat').read_text().rsplit(') ', 1)[1].split()
    row = dict(pid=pid, start_ticks=int(stat[19]),
               user_ticks=int(stat[11]), system_ticks=int(stat[12]),
               threads=int(stat[17]), clock_ticks_per_second=os.sysconf('SC_CLK_TCK'))
    # Linux MAKE_PROCESS_CPUCLOCK(pid, CPUCLOCK_SCHED), not a controller clock.
    row['cpu_ns'] = time.clock_gettime_ns((~pid << 3) | 2)
    for line in (proc / 'status').read_text().splitlines():
        name, _, value = line.partition(':')
        if name in ('VmRSS', 'VmHWM'):
            row[{'VmRSS': 'rss_kib', 'VmHWM': 'peak_rss_kib'}[name]] = int(value.split()[0])
        elif name in ('voluntary_ctxt_switches', 'nonvoluntary_ctxt_switches'):
            row[name] = int(value)
    memory = {}
    for line in (proc / 'smaps_rollup').read_text().splitlines():
        name, _, value = line.partition(':')
        fields = value.split()
        if len(fields) == 2 and fields[1] == 'kB':
            memory[name] = int(fields[0])
    row['memory_rollup_kib'] = memory
    row['pss_kib'] = memory['Pss']
    if not {'cpu_ns', 'rss_kib', 'peak_rss_kib', 'pss_kib'} <= row.keys():
        raise RuntimeError('incomplete process counters')
    return row


def snapshot(process_ids, *, before):
    """Sample each live process once; preserve order and process incarnation."""
    if not process_ids or len(set(process_ids.values())) != len(process_ids):
        raise ValueError('one distinct live PID is required for each resource scope')
    result = {}
    for name, pid in process_ids.items():
        row = _sample(pid)
        row['boundary'] = 'before' if before else 'after'
        row['sample_monotonic_ns'] = time.monotonic_ns()
        result[name] = row
    return result


def summarize(before, after, commands, tcp):
    if commands <= 0 or before.keys() != after.keys():
        raise ValueError('resource scopes or command count changed')
    scopes = {}
    for name, first in before.items():
        last = after[name]
        if (first['pid'], first['start_ticks']) != (last['pid'], last['start_ticks']):
            raise RuntimeError('process incarnation changed across measurement')
        elapsed = last['cpu_ns'] - first['cpu_ns']
        if elapsed < 0:
            raise RuntimeError('process CPU clock moved backwards')
        scopes[name] = dict(cpu_total_ns=elapsed, cpu_ns=elapsed / commands,
                            rss_kib=last['rss_kib'], pss_kib=last['pss_kib'],
                            peak_rss_kib=last['peak_rss_kib'],
                            ready_rss_kib=first['rss_kib'], ready_pss_kib=first['pss_kib'])

    def combined(names):
        return {field: sum(scopes[name][field] for name in names)
                for field in ('cpu_total_ns', 'cpu_ns', 'rss_kib', 'pss_kib',
                              'peak_rss_kib', 'ready_rss_kib', 'ready_pss_kib')}

    if tcp:
        clients = [name for name in scopes if name.startswith('client-')]
        if not clients or set(scopes) != {'server', *clients}:
            raise ValueError('TCP requires one server and its measured clients')
        scopes['clients'] = combined(clients)
        scopes['total'] = combined(['server', *clients])
    elif set(scopes) != {'embedded'}:
        raise ValueError('embedded scope includes exactly one process and its driver')
    return scopes


def system_snapshot():
    """Record guest CPU/steal and pressure; never subtract these from results."""
    stat = Path('/proc/stat').read_text().splitlines()
    cpu = next(line.split()[1:] for line in stat if line.startswith('cpu '))
    fields = ('user', 'nice', 'system', 'idle', 'iowait', 'irq', 'softirq',
              'steal', 'guest', 'guest_nice')
    result = dict(monotonic_ns=time.monotonic_ns(), cpu_ticks=dict(zip(fields, map(int, cpu))),
                  clock_ticks_per_second=os.sysconf('SC_CLK_TCK'))
    result['pressure'] = {name: path.read_text() for name in ('cpu', 'memory', 'io')
                          if (path := Path('/proc/pressure') / name).is_file()}
    return result
