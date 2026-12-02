#!/usr/bin/env python3
import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess

p = argparse.ArgumentParser()
p.add_argument('directory', type=Path)
p.add_argument('--checkout', type=Path)
a = p.parse_args()
def command(args):
    return subprocess.check_output(args, text=True).strip()
receipt = {'uname': list(os.uname()), 'affinity': sorted(os.sched_getaffinity(0)),
           'rustc': command(['rustc', '+1.100.0', '-vV']),
           'filesystem': command(['findmnt', '-n', '-o', 'SOURCE,FSTYPE,OPTIONS', '-T', '/tmp']),
           'elf': {v: hashlib.sha256((a.directory/v).read_bytes()).hexdigest() for v in ['baseline', 'candidate']}}
for path in ['/proc/pressure/cpu', '/sys/fs/cgroup/cpu/cpu.cfs_quota_us',
             '/sys/fs/cgroup/cpu/cpu.cfs_period_us', '/sys/fs/cgroup/cpu/cpu.stat',
             '/sys/fs/cgroup/memory/memory.limit_in_bytes']:
    if Path(path).exists():
        receipt[path] = Path(path).read_text()
if a.checkout:
    receipt['source'] = {p: hashlib.sha256((a.checkout/p).read_bytes()).hexdigest() for p in [
        'src/journal.rs', 'src/commit.rs', 'src/durable.rs', 'src/lib.rs',
        'examples/reliability_probe.rs', 'Cargo.lock', 'docs/convergence/source-manifest.json']}
    receipt['declared_source_commit'] = '960592ad329896634866ee1e3a3258058ad00b1b'
    for v in ['baseline', 'candidate']:
        elf = a.directory/v
        nm = command(['nm', '-S', '-C', str(elf)])
        symbols = [line for line in nm.splitlines() if 'nazo_state::journal::write_frame' in line]
        receipt[v+'_frame_symbols'] = symbols
        for i, line in enumerate(symbols):
            address, size = line.split()[:2]
            asm = command(['objdump', '-Cd', f'--start-address={int(address,16)}',
                           f'--stop-address={int(address,16)+int(size,16)}', str(elf)])
            (a.directory/f'{v}-frame-{i}.asm').write_text(asm+'\n')
(a.directory/'environment.json').write_text(json.dumps(receipt, indent=2)+'\n')
