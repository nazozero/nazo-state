#!/usr/bin/env python3
"""Reuse the frozen real-peer oracle for transport AUTH/SELECT/named remote ACL."""
from pathlib import Path
import hashlib
import json
import os
import signal
import subprocess
import sys
import time

ROOT = Path('/workspace/scratch/9b095fa4a08b')
OUT = ROOT / 'ts-native-bbf-gates'
HELPERS = ROOT / 'timeseries-fairness-source/recovered'
KIND = sys.argv[1]
assert KIND in ('full', 'timeseries')
LABEL = KIND + '-green'
def pin(path):
    with path.open('rb') as stream:
        return {'bytes': path.stat().st_size, 'sha256': hashlib.file_digest(stream, 'sha256').hexdigest()}
expected = {
    'probe.py': '8c646daa4b85d4e84b304a1d2e1d81b434e8c75ec32ad26959ad79d5eb2c3837',
    'wire.py': 'b8734218f9935f72aa74e4d88b181bea90fcbf1f14b5433b8dbd8da4339cb622',
    'owned.py': '9da2226f74ce8655f21e0bc9ecf876a51de584ff4523337d04ce69b66dc83e0d',
}
helper_pins = {name: pin(HELPERS / name) for name in expected}
assert all(helper_pins[name]['sha256'] == sha for name, sha in expected.items())
gate = json.loads((OUT / f'{LABEL}.json').read_text())
assert gate['complete'], 'selected fresh service build/gates are not complete'
builds = [b for b in gate['builds'] if b['kind'] == 'tcp' and b['exit_code'] == 0]
service = builds[-1]['executables']['nazo-state-server']
binary = Path(service['executable'])
assert service['artifact']['fresh'] is False and pin(binary) == service['elf']
directory = OUT / f'{KIND}-real-peer'
assert not directory.exists(), 'do not overwrite earlier raw peer evidence'
command = [sys.executable, str(HELPERS / 'probe.py'), '--binary', str(binary),
           '--binary-sha256', service['elf']['sha256'], '--kind', KIND, '--output', str(directory)]
record = {'kind': KIND, 'command': command, 'helper_sources': helper_pins, 'service': service,
          'parent_gate_receipt': pin(OUT / f'{LABEL}.json'), 'complete': False}
destination = OUT / f'{KIND}-real-peer.json'
def checkpoint():
    destination.write_text(json.dumps(record, indent=2, sort_keys=True) + '\n')
checkpoint()
started = time.monotonic()
try:
    with (OUT / f'{KIND}-real-peer.stdout.log').open('w') as stdout, (OUT / f'{KIND}-real-peer.stderr.log').open('w') as stderr:
        child = subprocess.Popen(command, cwd=OUT, stdout=stdout, stderr=stderr, start_new_session=True)
        record['process_group'] = child.pid
        try:
            code = child.wait(timeout=180)
        except subprocess.TimeoutExpired:
            os.killpg(child.pid, signal.SIGTERM)
            try:
                child.wait(timeout=10)
            except subprocess.TimeoutExpired:
                os.killpg(child.pid, signal.SIGKILL)
                child.wait()
            record['timeout'] = True
            raise
    record.update(exit_code=code, elapsed_seconds=time.monotonic() - started)
    checkpoint()
    assert code == 0, 'peer process failed'
    result = json.loads((directory / 'results.json').read_text())
    record['result'] = result
    assert result['execution_complete'] and result['product_contract_passed']
    assert result['checks'] == 102 and result['failed_checks'] == [], result
    processes = [json.loads((directory / f'node-{n}/process.json').read_text()) for n in range(2)]
    assert all(x['complete'] and x['reaped'] for x in processes)
    record['processes'] = processes
    assert pin(binary) == service['elf'], 'service ELF changed during actual peer contract'
    record['complete'] = True
except BaseException as error:
    record['failure'] = repr(error)
    raise
finally:
    checkpoint()
print(json.dumps({'kind': KIND, 'complete': record['complete'], 'checks': record['result']['checks'],
                  'failed': record['result']['failed_checks'], 'owned_children_reaped': True}), flush=True)
