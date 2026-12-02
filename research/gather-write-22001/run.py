#!/usr/bin/env python3
"""Balanced, fixed-work public-API pairs. No preload or strace in measurements."""
import argparse
import hashlib
import itertools
import json
import os
from pathlib import Path
import subprocess
import tempfile
import time

p = argparse.ArgumentParser()
p.add_argument('panel', choices=['write', 'sync', 'controls'])
p.add_argument('--baseline', type=Path, required=True)
p.add_argument('--candidate', type=Path, required=True)
p.add_argument('--cpus', required=True)
p.add_argument('--output', type=Path, required=True)
a = p.parse_args()
cpus = list(map(int, a.cpus.split(',')))
assert len(cpus) >= 4 and set(cpus) <= os.sched_getaffinity(0)
binary = {k: getattr(a, k).resolve() for k in ['baseline', 'candidate']}
identity = {k: hashlib.sha256(v.read_bytes()).hexdigest() for k, v in binary.items()}
a.output.parent.mkdir(parents=True, exist_ok=True)
a.output.with_suffix('.identity.json').write_text(json.dumps({'elf': identity,
    'cpus': cpus, 'uname': list(os.uname()), 'runner': hashlib.sha256(Path(__file__).read_bytes()).hexdigest(),
    'driver': 'unchanged examples/reliability_probe.rs; throughput/latency/alloc separate; final barrier included'}, indent=2)+'\n')
if a.panel in ['write', 'sync']:
    cases = [(a.panel, 'write', size, callers, mode, 1, False)
        for size, callers, mode in itertools.product([64, 4096], [1, 4], ['throughput', 'latency'])]
else:
    cases = [('memory', 'mixed20', size, callers, 'throughput', 1, False)
        for size, callers in itertools.product([64, 4096], [1, 4])]
    cases += [(mode, 'write', size, callers, 'alloc', 1, False)
        for mode, size, callers in itertools.product(['write', 'sync'], [64, 4096], [1, 4])]
    cases += [(mode, 'mixed20', 4096, 4, 'throughput', 4, True) for mode in ['write', 'sync']]
with a.output.open('w') as out:
    for case_index, (mode, work, size, callers, measure, cycles, maintenance) in enumerate(cases):
        rounds = 2 if measure == 'alloc' else 6
        ops = 131072 if mode == 'write' and not maintenance and measure != 'alloc' else 4096 if mode == 'sync' or maintenance or measure == 'alloc' else 1048576
        for r in range(rounds):
            for variant in (['baseline', 'candidate'] if (r + case_index) % 2 == 0 else ['candidate', 'baseline']):
                with tempfile.TemporaryDirectory(prefix='gather-pair-') as tmp:
                    args = ['taskset', '-c', ','.join(map(str, cpus[:callers])), str(binary[variant]),
                        mode, work, measure, str(callers), str(size), str(ops), str(37001+r),
                        str(cycles), 'yes' if maintenance else 'no', str(Path(tmp)/'state')]
                    start = time.time()
                    proc = subprocess.run(args, capture_output=True, text=True, timeout=180)
                    assert proc.returncode == 0, (args, proc.stdout, proc.stderr)
                    row = json.loads(proc.stdout)
                    row.update(variant=variant, round=r, case=case_index, argv=args,
                        elapsed_process_seconds=time.time()-start, elf_sha256=identity[variant])
                    out.write(json.dumps(row)+'\n'); out.flush()
                print(a.panel, case_index, r, variant, flush=True)
