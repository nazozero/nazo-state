#!/usr/bin/env python3
"""Single-attempt fixed software-CPU profiles; every child inherits timing flock."""
import datetime
import fcntl
import gzip
import hashlib
import json
import lzma
import os
from pathlib import Path
import subprocess
import time

ROOT = Path(__file__).resolve().parent
ELF = Path('/workspace/scratch/8fc155a8ccb5/artifacts/bin/bench-coordination')
EXPECTED_SHA = 'dd6584fc801e25758501fe09fc68af32aeab5a24343fb7f0acc94755e3fa0df0'
PERF = '/workspace/scratch/f24e11454917/toolchain/packages/usr/bin/perf'
LIBS = '/workspace/scratch/f24e11454917/toolchain/packages/usr/lib/x86_64-linux-gnu'
LOCK = '/tmp/nazo-state-round5-timing.lock'


def utc():
    return datetime.datetime.now(datetime.timezone.utc).isoformat()


def digest(path):
    h = hashlib.sha256()
    with open(path, 'rb') as f:
        for block in iter(lambda: f.read(1024 * 1024), b''):
            h.update(block)
    return h.hexdigest()


def write_json(path, value):
    path.write_text(json.dumps(value, indent=2, ensure_ascii=False) + '\n')


jobs = []
for case, backend in [('ordinary-write20', 'f8'), ('ordinary-write20', 'candidate'),
                      ('same-shard-pair-point', 'candidate'), ('same-shard-pair-point', 'f8')]:
    args = (['bytes', backend, 'point', 'uniform', '8', '500000', '80', '64',
             'throughput', '65536', '256', 'vec'] if case == 'ordinary-write20' else
            ['native', backend, 'pair-point', 'shard', '8', '100000', '50', '64',
             'throughput', '65536', '256', 'vec'])
    name = f'{len(jobs):02d}-{case}-{backend}'
    jobs.append({'index': len(jobs), 'name': name, 'case': case, 'backend': backend,
                 'benchmark_argv': [str(ELF), *args],
                 'record_argv': [PERF, 'record', '-e', 'cpu-clock:u', '-F', '199',
                                 '--call-graph', 'dwarf,8192', '-o', str(ROOT / name / 'perf.data'),
                                 '--', str(ELF), *args],
                 'report_argv': [PERF, 'report', '--stdio', '--no-children', '--percent-limit', '0',
                                 '--sort', 'symbol,dso', '-i', str(ROOT / name / 'perf.data')],
                 'script_argv': [PERF, 'script', '--demangle', '-i', str(ROOT / name / 'perf.data')]})
plan = {'schema': 1, 'created_utc': utc(), 'elf': str(ELF), 'elf_sha256': EXPECTED_SHA,
        'perf': PERF, 'environment': {'LD_LIBRARY_PATH': LIBS}, 'shared_lock': LOCK,
        'jobs': jobs, 'job_count': len(jobs), 'sampling': {'event': 'cpu-clock:u',
        'frequency_hz': 199, 'call_graph': 'dwarf,8192'},
        'scope': 'entire perf child from benchmark setup through validation and teardown; not isolated timed loop',
        'policy': 'one attempt per fixed job; preserve all failures and empty profiles; stop unstarted suffix after first record capability failure',
        'interpretation': 'user CPU samples only, not off-CPU waits or per-P99 attribution'}
plan_path = ROOT / 'PLAN.json'
if plan_path.exists():
    raise SystemExit('PLAN already exists: refusing to restart a profile controller')
write_json(plan_path, plan)
print(json.dumps({'event': 'plan_frozen', 'sha256': digest(plan_path), 'jobs': len(jobs)}), flush=True)
state = {'started_utc': utc(), 'plan_sha256': digest(plan_path), 'jobs': [], 'complete': False}
write_json(ROOT / 'STATE.json', state)
env = dict(os.environ, LD_LIBRARY_PATH=LIBS)
stop_reason = None
for job in jobs:
    if stop_reason:
        state['jobs'].append({'index': job['index'], 'name': job['name'], 'status': 'not_executed', 'reason': stop_reason})
        write_json(ROOT / 'STATE.json', state)
        continue
    out = ROOT / job['name']
    out.mkdir()
    rec = {'index': job['index'], 'name': job['name'], 'status': 'waiting_for_common_lock',
           'queued_utc': utc(), 'argv': job['record_argv']}
    write_json(out / 'RECEIPT.json', rec)
    print(json.dumps({'event': 'waiting_for_common_lock', 'job': job['name']}), flush=True)
    fd = os.open(LOCK, os.O_RDWR | os.O_CREAT, 0o666)
    try:
        fcntl.flock(fd, fcntl.LOCK_EX)
        rec['lock_acquired_utc'] = utc()
        rec['elf_sha256_before'] = digest(ELF)
        if rec['elf_sha256_before'] != EXPECTED_SHA:
            rec.update(status='not_executed_identity_mismatch')
            stop_reason = 'ELF identity mismatch; no profile command executed'
        else:
            rec['started_utc'] = utc()
            rec['status'] = 'attempt_started'
            write_json(out / 'RECEIPT.json', rec)
            started = time.monotonic()
            with open(out / 'benchmark.stdout.json', 'wb') as stdout, open(out / 'record.stderr.log', 'wb') as stderr:
                try:
                    result = subprocess.run(job['record_argv'], env=env, stdout=stdout, stderr=stderr,
                                            pass_fds=(fd,), timeout=180)
                    rec['returncode'] = result.returncode
                except subprocess.TimeoutExpired:
                    rec['returncode'] = None
                    rec['error'] = 'perf record timed out after 180s; this attempt is not repeated'
            rec['elapsed_seconds'] = time.monotonic() - started
            rec['finished_utc'] = utc()
            rec['elf_sha256_after'] = digest(ELF)
            try:
                oracle = json.loads((out / 'benchmark.stdout.json').read_text())
                rec['oracle'] = {k: oracle.get(k) for k in ['correct', 'operations', 'mode', 'backend', 'operation', 'pattern', 'completed_reads', 'completed_writes']}
            except (ValueError, UnicodeError) as error:
                rec['oracle_parse_error'] = str(error)
            data = out / 'perf.data'
            rec['perf_data_bytes'] = data.stat().st_size if data.exists() else 0
            if rec['returncode'] != 0:
                rec['status'] = 'record_failed'
                stop_reason = f'first record attempt failed at {job["name"]}; unstarted suffix not executed'
            elif rec.get('oracle', {}).get('correct') is not True:
                rec['status'] = 'oracle_failed'
                stop_reason = f'benchmark oracle unavailable/failed at {job["name"]}'
            else:
                rec['status'] = 'record_completed'
            if data.exists() and data.stat().st_size:
                rec['perf_data_sha256'] = digest(data)
                for label in ['report', 'script']:
                    with open(out / f'perf-{label}.txt', 'wb') as stdout, open(out / f'{label}.stderr.log', 'wb') as stderr:
                        try:
                            result = subprocess.run(job[f'{label}_argv'], env=env, stdout=stdout,
                                                    stderr=stderr, pass_fds=(fd,), timeout=120)
                            rec[f'{label}_returncode'] = result.returncode
                        except subprocess.TimeoutExpired:
                            rec[f'{label}_returncode'] = None
                            rec[f'{label}_error'] = 'processing timed out; not repeated'
                # Keep both lossless raw perf data and independently readable stacks.
                with open(data, 'rb') as src, lzma.open(out / 'perf.data.xz', 'wb', preset=6) as dst:
                    for block in iter(lambda: src.read(1024 * 1024), b''):
                        dst.write(block)
                restored_hash = hashlib.sha256()
                with lzma.open(out / 'perf.data.xz', 'rb') as src:
                    for block in iter(lambda: src.read(1024 * 1024), b''):
                        restored_hash.update(block)
                assert restored_hash.hexdigest() == rec['perf_data_sha256']
                rec['perf_data_xz_sha256'] = digest(out / 'perf.data.xz')
                rec['perf_data_xz_bytes'] = (out / 'perf.data.xz').stat().st_size
                data.unlink()
                script = out / 'perf-script.txt'
                if script.exists():
                    rec['perf_script_sha256'] = digest(script)
                    rec['perf_script_bytes'] = script.stat().st_size
                    with open(script, 'rb') as src, gzip.GzipFile(filename=str(out / 'perf-script.txt.gz'), mode='wb', mtime=0) as dst:
                        for block in iter(lambda: src.read(1024 * 1024), b''):
                            dst.write(block)
                    with gzip.open(out / 'perf-script.txt.gz', 'rb') as src:
                        assert hashlib.sha256(src.read()).hexdigest() == rec['perf_script_sha256']
                    rec['perf_script_gz_sha256'] = digest(out / 'perf-script.txt.gz')
                    script.unlink()
        rec['lock_released_utc'] = utc()
        write_json(out / 'RECEIPT.json', rec)
    finally:
        # Child pass_fds keeps the shared open-file-description lock alive if
        # this controller unexpectedly dies while perf/report/script is running.
        os.close(fd)
    state['jobs'].append(rec)
    write_json(ROOT / 'STATE.json', state)
    print(json.dumps({'event': rec['status'], 'job': job['name'], 'returncode': rec.get('returncode'), 'bytes': rec.get('perf_data_bytes')}), flush=True)
state['complete'] = True
state['finished_utc'] = utc()
state['stop_reason'] = stop_reason
write_json(ROOT / 'STATE.json', state)
print(json.dumps({'event': 'controller_complete', 'jobs_attempted': sum('returncode' in j for j in state['jobs']), 'stop_reason': stop_reason}), flush=True)
