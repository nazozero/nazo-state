#!/usr/bin/env python3
"""Build a standalone control against the frozen candidate rlib, keep small receipts."""
import argparse
import hashlib
import json
from pathlib import Path
import subprocess
import tempfile

p = argparse.ArgumentParser()
p.add_argument('checkout', type=Path)
p.add_argument('output', type=Path)
a = p.parse_args()
root = a.checkout.resolve()
source = Path(__file__).with_suffix('.rs')
rlibs = list((root / 'target/release').rglob('libnazo_state-*.rlib'))
assert len(rlibs) == 1, rlibs
with tempfile.TemporaryDirectory(prefix='write-only-boundary-') as tmp:
    binary = Path(tmp) / 'boundary'
    dependency_dirs = sorted({p.parent for p in (root/'target/release').rglob('*')
                              if p.suffix in ['.rlib', '.so']})
    args = ['rustc', '+1.100.0', '--edition=2024', '-O', str(source), '--extern',
            f'nazo_state={rlibs[0]}', '-o', str(binary)]
    for directory in dependency_dirs:
        args += ['-L', f'dependency={directory}']
    subprocess.run(args, check=True)
    receipt = {'compile': args, 'rlib': hashlib.sha256(rlibs[0].read_bytes()).hexdigest(),
               'elf': hashlib.sha256(binary.read_bytes()).hexdigest(),
               'source': hashlib.sha256(source.read_bytes()).hexdigest(), 'cases': []}
    for mode in ['write', 'sync', 'checkpoint']:
        trace = Path(tmp) / (mode + '.trace')
        proc = subprocess.run(['strace', '-f', '-yy', '-s', '8', '-e',
                               'trace=write,writev,prlimit64,setrlimit', '-o', str(trace),
                               str(binary), mode, str(Path(tmp)/mode)],
                              capture_output=True, text=True, check=True)
        lines = trace.read_text().splitlines()
        faults = [i for i, line in enumerate(lines) if 'EFBIG' in line]
        assert len(faults) == 1
        i = faults[0]
        events = lines[max(0, i-4):i+2]
        assert any(' = 23' in line and 'writev(' in line for line in events) if mode == 'write' else any(' = 3' in line and 'write(' in line for line in events)
        receipt['cases'].append({'mode': mode, 'passed': True, 'output': proc.stdout,
                                 'events': events})
    a.output.write_text(json.dumps(receipt, indent=2)+'\n')
print('3 real-kernel boundary controls passed')
