#!/usr/bin/env python3
"""Existing public probe, balanced pairs; wait4 adds complete child lifecycle cost."""
import argparse
import fcntl
import hashlib
import itertools
import json
import os
from pathlib import Path
import subprocess
import tempfile
import time

p = argparse.ArgumentParser()
p.add_argument('panel', choices=['b', 'c', 'a'])
p.add_argument('--directory', type=Path, required=True)
p.add_argument('--cpus', required=True)
a = p.parse_args()
cpus = list(map(int, a.cpus.split(',')))
assert len(cpus) >= 4 and set(cpus) <= os.sched_getaffinity(0)
root = a.directory.resolve()
binary = {v: root / v for v in ['baseline', 'candidate']}
identity = {v: hashlib.sha256(path.read_bytes()).hexdigest() for v, path in binary.items()}
runner = hashlib.sha256(Path(__file__).read_bytes()).hexdigest()
lock = open('/tmp/nazo-phase2-93.lock', 'w')
fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
if a.panel == 'b':
    cases = [('write', 'write', n, t, m, 131072, 1, False, 6)
             for n, t, m in itertools.product([64, 4096], [1, 4], ['throughput', 'latency'])]
    cases += [('write', 'mixed20', 4096, 4, 'throughput', 4096, 4, True, 6)]
    cases += [('memory', 'mixed20', n, 4, 'throughput', 1048576, 1, False, 6) for n in [64, 4096]]
    cases += [('write', 'write', n, t, 'alloc', 4096, 1, False, 2)
              for n, t in itertools.product([64, 4096], [1, 4])]
elif a.panel == 'c':
    cases = [('write', 'mixed20', 4096, 4, 'throughput', 4096, 4, True, 6)]
else:
    cases = [('sync', 'write', 64, 1, m, 4096, 1, False, 6) for m in ['throughput', 'latency']]
receipt = {'panel': a.panel, 'elf': identity, 'runner': runner, 'cpus': cpus,
           'uname': list(os.uname()), 'cases': cases}
for name in ['cpu.max', 'cpu.stat', 'memory.max']:
    path = Path('/sys/fs/cgroup') / name
    if path.exists():
        receipt[name] = path.read_text()
(root / f'{a.panel}-identity.json').write_text(json.dumps(receipt, indent=2)+'\n')
output = root / f'{a.panel}-pairs.jsonl'
with output.open('x') as out:
    for ci, (mode, work, size, callers, measure, ops, cycles, maintain, rounds) in enumerate(cases):
        for r in range(rounds):
            for variant in (['baseline', 'candidate'] if (r+ci) % 2 == 0 else ['candidate', 'baseline']):
                with tempfile.TemporaryDirectory(prefix='write-only-pair-') as tmp:
                    args = ['taskset', '-c', ','.join(map(str, cpus[:callers])), str(binary[variant]),
                            mode, work, measure, str(callers), str(size), str(ops), str(37001+r),
                            str(cycles), 'yes' if maintain else 'no', str(Path(tmp)/'state')]
                    with tempfile.TemporaryFile() as stdout, tempfile.TemporaryFile() as stderr:
                        start = time.perf_counter_ns()
                        proc = subprocess.Popen(args, stdout=stdout, stderr=stderr)
                        pid, status, usage = os.wait4(proc.pid, 0)
                        elapsed = time.perf_counter_ns() - start
                        proc.returncode = os.waitstatus_to_exitcode(status)
                        stdout.seek(0); stderr.seek(0)
                        data, error = stdout.read(), stderr.read()
                        assert proc.returncode == 0, (args, data, error)
                    row = json.loads(data)
                    assert row['ops'] == ops * cycles
                    row.update(variant=variant, round=r, case=ci, panel=a.panel, argv=args,
                               elf_sha256=identity[variant], driver_sha256=runner,
                               process_wall_ns=elapsed,
                               process_cpu_ns=round((usage.ru_utime+usage.ru_stime)*1e9),
                               process_maxrss_kib=usage.ru_maxrss,
                               process_inblock=usage.ru_inblock, process_oublock=usage.ru_oublock,
                               process_nvcsw=usage.ru_nvcsw, process_nivcsw=usage.ru_nivcsw,
                               process_minflt=usage.ru_minflt, process_majflt=usage.ru_majflt)
                    out.write(json.dumps(row)+'\n'); out.flush()
                print(a.panel, ci, r, variant, flush=True)
