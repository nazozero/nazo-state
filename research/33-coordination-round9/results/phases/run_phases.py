#!/usr/bin/env python3
"""Build an isolated phases ELF, then run only the fixed sixteen diagnostics."""
import datetime
import fcntl
import gzip
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import time

ROOT = Path(__file__).resolve().parent
REPO = ROOT.parents[3]
BASE = REPO.parent
FROZEN_PATH = REPO / 'research/33-coordination-round9/validation/FROZEN.json'
FROZEN = json.loads(FROZEN_PATH.read_text())
TOOLCHAIN = BASE / 'toolchain/rustup/toolchains/1.100.0-x86_64-unknown-linux-gnu/bin'
CARGO = TOOLCHAIN / 'cargo'
TARGET = REPO / 'target'
ELF = BASE / 'artifacts/diagnostic/bench-phases'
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


def frozen_check():
    checks = {path: digest(REPO / path) == wanted for path, wanted in FROZEN['inputs'].items()}
    checks.update({f'normal_elf/{name}': digest(BASE / 'artifacts/bin' / name) == wanted
                   for name, wanted in FROZEN['binaries'].items()})
    if not all(checks.values()):
        raise RuntimeError('frozen input/normal ELF changed: ' + ', '.join(k for k, v in checks.items() if not v))
    return {'all_unchanged': True, 'source_inputs': len(FROZEN['inputs']),
            'normal_binaries': len(FROZEN['binaries']), 'frozen_manifest_sha256':digest(FROZEN_PATH)}


cases = [('hot-pair', 'pair', 'hot', 50000, 65536, 64, 'vec'),
         ('shared-shard-pair-point', 'pair-point', 'shard', 50000, 65536, 64, 'vec'),
         ('overlap-point', 'overlap-point', 'overlap', 50000, 65536, 64, 'vec'),
         ('all256-point', 'all256-point', 'uniform', 30000, 4096, 8, 'scalar')]
jobs = []
for repeat in [1, 2]:
    for case_index, (case, op, pattern, ops, keys, size, payload) in enumerate(cases):
        backends = ['f8', 'candidate'] if (repeat + case_index) % 2 else ['candidate', 'f8']
        for backend in backends:
            argv = [str(ELF), 'native', backend, op, pattern, '8', str(ops), '50', str(size),
                    'throughput', str(keys), '256', payload]
            sampled = {role: sum(((i * 37 + t * 17) % 100 < 50) == (role == 'read')
                                for t in range(8) for i in range(0, ops, 1024)) for role in ['read','write']}
            jobs.append({'index':len(jobs), 'name':f'{len(jobs):02d}-r{repeat}-{case}-{backend}',
                         'repeat':repeat, 'case':case, 'backend':backend, 'argv':argv,
                         'expected_calls':8*ops, 'expected_read_calls':4*ops, 'expected_write_calls':4*ops,
                         'expected_sampled_roles':sampled})
build_argv = [str(CARGO), 'build', '--locked', '--offline', '--release', '-j', '2',
              '--manifest-path', str(REPO / 'research/33-coordination-round9/bench/Cargo.toml'),
              '--features', 'phases', '--bin', 'bench-coordination']
plan = {'schema':1, 'created_utc':utc(), 'source_commit':FROZEN['source_commit'],
        'frozen_manifest_sha256':digest(FROZEN_PATH), 'shared_lock':LOCK,
        'normal_elf_hashes':FROZEN['binaries'], 'diagnostic_elf':str(ELF),
        'diagnostic_elf_binding':'BUILD.json fixes SHA-256 before job 0; PLAN is not rewritten',
        'build_argv':build_argv, 'cargo_target_dir':str(TARGET), 'features':['phases'],
        'jobs':jobs, 'job_count':len(jobs), 'total_calls':sum(j['expected_calls'] for j in jobs),
        'sampling':'every 1024th operation, including 0, per thread; deterministic and potentially aliased',
        'timing_admissible':False,
        'scope':'instrumented whole public calls; pre includes hash/admission/lookup; post includes publication/unlock/native Drop/return',
        'policy':'one build and one attempt per fixed job; no source changes or retries; all stages use common lock'}
if (ROOT / 'PLAN.json').exists():
    raise SystemExit('PLAN already exists; refusing duplicate build/controller')
write_json(ROOT / 'PLAN.json', plan)
plan_sha = digest(ROOT / 'PLAN.json')
print(json.dumps({'event':'phases_plan_frozen','sha256':plan_sha,'jobs':len(jobs),'calls':plan['total_calls']}),flush=True)
env = dict(os.environ, CARGO_HOME='/workspace/scratch/f24e11454917/toolchain/cargo',
           RUSTUP_HOME=str(BASE / 'toolchain/rustup'), CARGO_TARGET_DIR=str(TARGET),
           PATH=str(TOOLCHAIN)+':'+os.environ.get('PATH',''))
state = {'plan_sha256':plan_sha, 'started_utc':utc(), 'jobs':[], 'complete':False}
write_json(ROOT / 'STATE.json',state)
build = {'plan_sha256':plan_sha,'argv':build_argv,'environment':{k:env[k] for k in ['CARGO_HOME','RUSTUP_HOME','CARGO_TARGET_DIR','PATH']},
         'queued_utc':utc(),'status':'waiting_for_common_lock'}
write_json(ROOT / 'BUILD.json', build)
fd=os.open(LOCK,os.O_RDWR|os.O_CREAT,0o666)
stop_reason=None
try:
    fcntl.flock(fd,fcntl.LOCK_EX)
    build['lock_acquired_utc']=utc()
    build['frozen_before']=frozen_check()
    build['status']='attempt_started'
    write_json(ROOT/'BUILD.json',build)
    print(json.dumps({'event':'phases_build_started'}),flush=True)
    started=time.monotonic()
    with open(ROOT/'build.stdout.log','wb') as stdout, open(ROOT/'build.stderr.log','wb') as stderr:
        result=subprocess.run(build_argv,env=env,stdout=stdout,stderr=stderr,pass_fds=(fd,),timeout=600)
    build['returncode']=result.returncode
    build['elapsed_seconds']=time.monotonic()-started
    build['frozen_after']=frozen_check()
    if result.returncode:
        build['status']='failed'
        stop_reason='phases feature build failed; no frozen source was changed and no job was executed'
    else:
        ELF.parent.mkdir(parents=True,exist_ok=True)
        if ELF.exists():
            raise RuntimeError('refuse to replace an existing diagnostic ELF')
        shutil.copy2(TARGET/'release/bench-coordination',ELF)
        build['diagnostic_elf_sha256']=digest(ELF)
        build['diagnostic_elf_bytes']=ELF.stat().st_size
        build['status']='complete'
    build['finished_utc']=utc()
    write_json(ROOT/'BUILD.json',build)
finally:
    os.close(fd)
print(json.dumps({'event':'phases_build_'+build['status'],'returncode':build.get('returncode'),'elf_sha256':build.get('diagnostic_elf_sha256')}),flush=True)
state['build_sha256']=digest(ROOT/'BUILD.json')
for job in jobs:
    if stop_reason:
        state['jobs'].append({'index':job['index'],'name':job['name'],'status':'not_executed','reason':stop_reason})
        write_json(ROOT/'STATE.json',state)
        continue
    out=ROOT/job['name']; out.mkdir()
    rec={'index':job['index'],'name':job['name'],'argv':job['argv'],'plan_sha256':plan_sha,
         'build_sha256':state['build_sha256'],'queued_utc':utc(),'status':'waiting_for_common_lock'}
    write_json(out/'RECEIPT.json',rec)
    fd=os.open(LOCK,os.O_RDWR|os.O_CREAT,0o666)
    try:
        fcntl.flock(fd,fcntl.LOCK_EX)
        rec['lock_acquired_utc']=utc()
        rec['frozen_before']=frozen_check()
        rec['diagnostic_elf_sha256_before']=digest(ELF)
        assert rec['diagnostic_elf_sha256_before']==build['diagnostic_elf_sha256']
        rec['started_utc']=utc();rec['status']='attempt_started'
        write_json(out/'RECEIPT.json',rec)
        started=time.monotonic()
        raw=out/'stdout.json'
        with open(raw,'wb') as stdout,open(out/'stderr.log','wb') as stderr:
            try:
                result=subprocess.run(job['argv'],env=env,stdout=stdout,stderr=stderr,pass_fds=(fd,),timeout=180)
                rec['returncode']=result.returncode
            except subprocess.TimeoutExpired:
                rec['returncode']=None;rec['error']='180s timeout, no rerun'
        rec['elapsed_seconds']=time.monotonic()-started
        rec['finished_utc']=utc()
        rec['frozen_after']=frozen_check()
        rec['diagnostic_elf_sha256_after']=digest(ELF)
        assert rec['diagnostic_elf_sha256_after']==build['diagnostic_elf_sha256']
        rec['raw_stdout_bytes']=raw.stat().st_size
        rec['raw_stdout_sha256']=digest(raw)
        rec['status']='failed'
        if rec['returncode']==0:
            try:
                value=json.loads(raw.read_text())
                phases=value['phases']
                assert value['correct'] is True and phases['timing_admissible'] is False
                assert value['operations']==job['expected_calls']
                assert value['completed_reads']==job['expected_read_calls']
                assert value['completed_writes']==job['expected_write_calls']
                for role in ['read','write']:
                    assert phases[role]['samples']==job['expected_sampled_roles'][role]
                    assert phases[role]['missing_callback_samples']==0
                rec['oracle']={k:value[k] for k in ['correct','operations','mode','backend','operation','pattern','completed_reads','completed_writes']}
                rec['sampled_roles']={role:phases[role]['samples'] for role in ['read','write']}
                rec['status']='complete'
            except (ValueError,KeyError,AssertionError) as error:
                rec['oracle_error']=repr(error)
        with open(raw,'rb') as src,gzip.GzipFile(filename=str(out/'stdout.json.gz'),mode='wb',mtime=0) as dst:
            for block in iter(lambda:src.read(1024*1024),b''):dst.write(block)
        with gzip.open(out/'stdout.json.gz','rb') as src:
            assert hashlib.sha256(src.read()).hexdigest()==rec['raw_stdout_sha256']
        rec['gzip_sha256']=digest(out/'stdout.json.gz')
        rec['gzip_bytes']=(out/'stdout.json.gz').stat().st_size
        rec['roundtrip_verified']=True
        raw.unlink()
        rec['lock_release_requested_utc']=utc()
        write_json(out/'RECEIPT.json',rec)
    finally:
        os.close(fd)
    state['jobs'].append(rec);write_json(ROOT/'STATE.json',state)
    print(json.dumps({'event':rec['status'],'job':job['name'],'returncode':rec.get('returncode'),'samples':rec.get('sampled_roles')}),flush=True)
state['complete']=True;state['finished_utc']=utc();state['stop_reason']=stop_reason
write_json(ROOT/'STATE.json',state)
print(json.dumps({'event':'phases_controller_complete','completed_jobs':sum(j['status']=='complete' for j in state['jobs'])}),flush=True)
