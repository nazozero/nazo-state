#!/usr/bin/env python3
"""Actual WAL write/sync interposition; no performance data is produced."""
import argparse
import fcntl
import hashlib
import json
import os
from pathlib import Path
import subprocess

p = argparse.ArgumentParser()
p.add_argument('--binary', type=Path, required=True)
p.add_argument('--out', type=Path, required=True)
a = p.parse_args()
a.out.mkdir(parents=True, exist_ok=False)
source = Path(__file__).with_name('interpose.c').resolve()
library = a.out.resolve() / 'interpose.so'
rows = []
with open('/tmp/nazo-state-round5-timing.lock', 'a') as lock:
    fcntl.flock(lock, fcntl.LOCK_EX)
    subprocess.run(['cc', '-shared', '-fPIC', '-O2', '-Wall', '-Wextra', str(source), '-o', str(library), '-ldl', '-pthread'], check=True)
    for mode in ['block-write', 'write-eio', 'partial-enospc', 'sync-eio']:
        case = a.out.resolve() / mode
        case.mkdir()
        env = dict(os.environ, LD_PRELOAD=str(library), NAZO_FAULT_CONTROL=str(case), NAZO_FAULT_MODE=mode)
        command = [str(a.binary.resolve()), str(case / 'data')]
        try:
            run = subprocess.run(command, env=env, text=True, capture_output=True, timeout=30)
            stdout, stderr, returncode = run.stdout, run.stderr, run.returncode
        except subprocess.TimeoutExpired as error:
            def decoded(value):
                return value.decode(errors='replace') if isinstance(value, bytes) else value or ''
            stdout, stderr, returncode = decoded(error.stdout), decoded(error.stderr), 'timeout'
        (case / 'stdout.txt').write_text(stdout)
        (case / 'stderr.txt').write_text(stderr)
        trace_path = case / 'syscalls.txt'
        trace = trace_path.read_text().splitlines() if trace_path.exists() else []
        rows.append({'mode': mode, 'command': command, 'returncode': returncode, 'syscalls': trace, 'stdout': stdout})
        (a.out / 'results.json').write_text(json.dumps({'source_sha256': hashlib.sha256(source.read_bytes()).hexdigest(), 'binary_sha256': hashlib.sha256(a.binary.read_bytes()).hexdigest(), 'cases': rows}, indent=2) + '\n')
        # Reopen fsync_all is outside the intercepted fdatasync/write hot path.
        assert trace and all(line.split()[2] == 'nazo-state-wal' for line in trace), trace
        assert returncode == 0, (mode, returncode, stdout, stderr)
        events = [line.split()[0] for line in trace]
        if mode == 'block-write': assert 'block_enter' in events
        if mode == 'partial-enospc':
            assert any(line.split()[0] == 'partial_return' and line.split()[3] == '10' for line in trace)
            assert 'injected_enospc' in events
        if mode == 'write-eio': assert 'injected_write_eio' in events
        if mode == 'sync-eio': assert 'injected_sync_eio' in events
        assert 'recovery_atomic true' in stdout
result = {'source_sha256': hashlib.sha256(source.read_bytes()).hexdigest(), 'binary_sha256': hashlib.sha256(a.binary.read_bytes()).hexdigest(), 'cases': rows}
(a.out / 'results.json').write_text(json.dumps(result, indent=2) + '\n')
print(json.dumps({'cases': len(rows), 'passed': len(rows)}))
