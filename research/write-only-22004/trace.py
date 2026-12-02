#!/usr/bin/env python3
"""Per-inode syscall selection controls, excluded from timing comparisons."""
import argparse
import hashlib
import json
from pathlib import Path
import re
import subprocess
import tempfile

p = argparse.ArgumentParser()
p.add_argument('directory', type=Path)
p.add_argument('--cpu', required=True)
a = p.parse_args()
rows = []
for mode, work, cycles, maintain in [('write', 'write', 1, False),
                                     ('sync', 'write', 1, False),
                                     ('write', 'mixed20', 2, True),
                                     ('memory', 'mixed20', 1, False)]:
    for variant in ['baseline', 'candidate']:
        binary = a.directory / variant
        with tempfile.TemporaryDirectory(prefix='write-only-trace-') as tmp:
            trace = Path(tmp) / 'trace'
            args = ['strace', '-f', '-yy', '-s', '8', '-e', 'trace=write,writev,fdatasync,fsync',
                    '-o', str(trace), 'taskset', '-c', a.cpu, str(binary), mode, work,
                    'throughput', '1', '64', '16', '47001', str(cycles),
                    'yes' if maintain else 'no', str(Path(tmp) / 'state')]
            proc = subprocess.run(args, capture_output=True, text=True, check=True, timeout=90)
            counts, samples = {}, {}
            for line in trace.read_text().splitlines():
                m = re.search(r'\b(writev|write|fdatasync|fsync)\(\d+<([^>]+)>', line)
                if not m:
                    continue
                call, name = m.groups()
                kind = Path(name).name
                if kind not in ['state.wal', 'checkpoint.tmp']:
                    kind = 'other'
                key = kind + ':' + call
                counts[key] = counts.get(key, 0) + 1
                if len(samples.setdefault(key, [])) < 3:
                    samples[key].append(line)
            if mode == 'memory':
                assert not any(k.startswith(('state.wal:', 'checkpoint.tmp:')) for k in counts)
            elif variant == 'baseline' or mode == 'sync':
                assert counts.get('state.wal:writev', 0) == 0
                if work == 'write':
                    assert counts['state.wal:write'] == 1 + 2 * (1024 + 16)
            else:
                assert counts['state.wal:writev'] >= 1024
                assert counts['state.wal:write'] == 1
            assert counts.get('checkpoint.tmp:writev', 0) == 0
            if maintain:
                assert counts['checkpoint.tmp:write'] == 3 * cycles
            rows.append({'variant': variant, 'mode': mode, 'maintenance': maintain,
                         'argv': args, 'elf_sha256': hashlib.sha256(binary.read_bytes()).hexdigest(),
                         'probe': json.loads(proc.stdout), 'counts': counts, 'samples': samples})
            print(mode, variant, counts, flush=True)
(a.directory / 'syscalls.json').write_text(json.dumps(rows, indent=2)+'\n')
