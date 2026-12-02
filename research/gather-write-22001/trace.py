#!/usr/bin/env python3
"""Separate syscall controls; these timings never enter the performance table."""
import argparse
import hashlib
import json
from pathlib import Path
import subprocess
import tempfile

p = argparse.ArgumentParser()
p.add_argument('--directory', type=Path, required=True)
p.add_argument('--cpus', required=True)
a = p.parse_args()
rows = []
for mode in ['write', 'sync']:
    for callers in [1, 4]:
        for variant in ['baseline', 'candidate']:
            with tempfile.TemporaryDirectory(prefix='gather-trace-') as tmp:
                summary = Path(tmp) / 'trace.txt'
                binary = a.directory / variant
                args = ['strace', '-f', '-c', '-e', 'trace=write,writev,fdatasync,fsync', '-o', str(summary),
                    'taskset', '-c', ','.join(a.cpus.split(',')[:callers]), str(binary), mode,
                    'write', 'throughput', str(callers), '4096', '4096', '47001', '1', 'no', str(Path(tmp)/'state')]
                proc = subprocess.run(args, capture_output=True, text=True, timeout=180)
                assert proc.returncode == 0, proc.stderr
                rows.append({'mode': mode, 'callers': callers, 'variant': variant,
                    'argv': args, 'elf_sha256': hashlib.sha256(binary.read_bytes()).hexdigest(),
                    'probe': json.loads(proc.stdout), 'strace': summary.read_text()})
            print(mode, callers, variant, flush=True)
(a.directory / 'syscalls.json').write_text(json.dumps(rows, indent=2)+'\n')
