"""Measure locked production example. Linux tmpfs and Python standard library."""
import hashlib
import json
import os
from pathlib import Path
import platform
import resource
import subprocess
import sys
import tempfile
import time

binary, result = Path(sys.argv[1]).resolve(), Path(sys.argv[2])
here = Path(__file__).resolve().parent
assert subprocess.check_output(['stat','-f','-c','%T','/dev/shm'],text=True).strip() == 'tmpfs'
def run(arm, shim=None):
    with tempfile.TemporaryDirectory(dir='/dev/shm',prefix='prod49-') as base:
        env = os.environ.copy()
        if shim:
            env.update(TRACE49="1",LD_PRELOAD=str(shim))
        c0 = resource.getrusage(resource.RUSAGE_CHILDREN)
        start = time.perf_counter_ns()
        p = subprocess.run([binary, Path(base)/'store',arm],env=env,
                           text=True,capture_output=True,check=True)
        elapsed = time.perf_counter_ns() - start
        c1=resource.getrusage(resource.RUSAGE_CHILDREN)
    cpu_us=round(((c1.ru_utime-c0.ru_utime)+(c1.ru_stime-c0.ru_stime))*1e6)
    stocks={}
    for line in p.stdout.splitlines():
        ph,ns,sz,alloc=line.split()
        stocks.setdefault(ph,[]).append([int(ns),int(sz),int(alloc)])
    return p.stderr,stocks,elapsed,cpu_us
def counted(raw,stocks):
    groups={}
    maxlog=max(x[1] for entries in stocks.values() for x in entries)
    maxdisk=max(x[2] for entries in stocks.values() for x in entries)
    for line in raw.splitlines():
        fields=line.split()
        if fields[0]=='phase':
            active=fields[1]
            row=groups.setdefault(active,dict(read_B=0,write_B=0,file_sync=0,dir_sync=0))
        elif fields[0]=='io':
            _,op,fd,amount,logical,allocated=fields
            if op in ('fsync','fdatasync'):
                row['dir_sync' if fd=='directory' else 'file_sync']+=1
            else:
                row[op+'_B']+=int(amount)
            maxlog=max(maxlog,int(logical))
            maxdisk=max(maxdisk,int(allocated))
        else: raise ValueError(line)
    # Validate complete actual writes from independent end-of-phase sizes.
    for ph,entries in stocks.items():
        if ph.startswith('reopen'):
            assert groups[ph]['read_B']==entries[0][1]
    assert groups['hot16']['file_sync']==256 and groups['hot16']['write_B']>0
    assert groups['seed']['file_sync']==3
    if 'checkpoint' in groups:
        assert groups['checkpoint']['file_sync']==groups['checkpoint']['dir_sync']==16
        assert groups['checkpoint']['write_B']==sum(x[1] for x in stocks['checkpoint'])
    return {'phases':groups,'total':{k:sum(x[k] for x in groups.values()) for k in next(iter(groups.values()))},
            'after_mid':[stocks['reopen_mid'][0][1],stocks['reopen_mid'][0][2]],
            'after_final':[stocks['reopen_final'][0][1],stocks['reopen_final'][0][2]],
            'peak_logical_B':maxlog,'peak_allocated_B':maxdisk}

out={'commit':'af3f425c13d345e168eddb91dec60ee53baee237','binary_sha256':hashlib.sha256(binary.read_bytes()).hexdigest(),
     'machine':platform.machine(),'kernel':platform.release(),'tmpfs':'/dev/shm',
     'method':'Each fresh process opens /dev/shm/<tempdir>/store. API WAL and checkpoint I/O measured once/arm using separate Linux syscall-forwarding libc wrappers. Counts include fsync of pathname ancestors on each open. Byte fields count actual positive read/write returns to state.wal or checkpoint.tmp. Peak disk sums regular files, including both WAL and stage at stage fsync. Six alternating paired uninstrumented whole processes per arm reported separately. Durations include startup, verification and shutdown; no device or cross-engine speed comparison.',
     'counts':{},'uninstrumented':[]}
with tempfile.TemporaryDirectory() as temp:
    shim=Path(temp)/'count.so'
    subprocess.run(['cc','-O2','-Wall','-Werror','-fPIC','-shared',str(here/'count.c'),'-o',str(shim)],check=True)
    for arm in ['keep','checkpoint']:
        raw,stock,_,_=run(arm,shim)
        out['counts'][arm]=counted(raw,stock)
for pair in range(6):
    for arm in (['keep','checkpoint'] if pair%2==0 else ['checkpoint','keep']):
        _,s,elapsed,cpu=run(arm)
        out['uninstrumented'].append({'pair':pair+1,'arm':arm,'cpu_us':cpu,'elapsed_ns':elapsed,
            'api_ns_by_phase':{name:sum(row[0] for row in entries) for name,entries in s.items()}})
result.write_text(json.dumps(out,indent=2)+'\n')
