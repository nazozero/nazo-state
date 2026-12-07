"""Isolate inline ownership and pre-reserved WAL after-images, including Sync dispersion."""
import csv
import hashlib
import itertools
import json
import math
import os
import platform
import shutil
import statistics
import subprocess
import sys
import tempfile
from pathlib import Path

repo=Path(subprocess.check_output(['git','rev-parse','--show-toplevel'],text=True).strip())
base=sys.argv[1]
frozen=sys.argv[2]
out=Path(sys.argv[3]).resolve()
out.mkdir(parents=True,exist_ok=True)
report=out/'report'
report.mkdir()
scripts=Path(__file__).resolve().parent
wal_patch=Path(sys.argv[4]).resolve() if len(sys.argv)>4 else scripts.parent/'field/candidate.patch'
src=(scripts/'typed.rs').read_text()
def once(old,new):
    global src
    if src.count(old)!=1: raise ValueError(old)
    src=src.replace(old,new)
once('fn run<const SYNC: bool>',r'''#[repr(C)]
struct Timespec { sec: std::ffi::c_long, nsec: std::ffi::c_long }
unsafe extern "C" { fn clock_gettime(clock: std::ffi::c_int, out: *mut Timespec) -> std::ffi::c_int; }
fn cpu_ns() -> u64 {
    let mut ts=Timespec{sec:0,nsec:0};
    // Linux CLOCK_PROCESS_CPUTIME_ID sums all threads in this consumer.
    assert_eq!(unsafe { clock_gettime(2,&mut ts) }, 0);
    (ts.sec as u64)*1_000_000_000+(ts.nsec as u64)
}
fn run<const SYNC: bool>''')
once('    let start = Instant::now();','    let mut latencies=Vec::with_capacity(n);\n    let cpu0=cpu_ns();\n    let start = Instant::now();')
once('        let key=&keys[i%64];','        let key=&keys[i%64];\n        let t=Instant::now();')
once('    }\n    #[cfg(count_alloc)] alloc::ON.store(false','        latencies.push(t.elapsed().as_nanos() as u64);\n    }\n    #[cfg(count_alloc)] alloc::ON.store(false')
once('    let nanos=start.elapsed().as_nanos();','''    let nanos=start.elapsed().as_nanos();
    let cpu=cpu_ns()-cpu0;
    latencies.sort_unstable();
    let p99=latencies[(n*99).div_ceil(100)-1];
    let p999=latencies[(n*999).div_ceil(1000)-1];''')
once('println!("{nanos} {} {} {}"','println!("{nanos} {cpu} {p99} {p999} {} {} {}"')
once('println!("{nanos}");','println!("{nanos} {cpu} {p99} {p999}");')
(report/'probe.rs').write_text(src)
def sha(p):
    return hashlib.sha256(Path(p).read_bytes()).hexdigest()
def command(cmd,**kwargs):
    return subprocess.run(cmd,check=True,**kwargs)
def version(cmd):
    return subprocess.check_output(cmd,text=True).strip()
cpu=min(os.sched_getaffinity(0))
arms=['A','AA','T','W','TW','TTWW']
actual={'A':'A','AA':'A','T':'T','W':'W','TW':'TW','TTWW':'TW'}
bins={}
ident={}
for label in ('A','T','W','TW'):
    tree=out/label/'tree'
    tree.mkdir(parents=True)
    with (out/label/'source.tar').open('wb') as f:
        command(['git','archive',base,'src','crates','Cargo.lock','Cargo.toml','rust-toolchain.toml','README.md'],cwd=repo,stdout=f)
    command(['tar','-xf',str(out/label/'source.tar'),'-C',str(tree)])
    if 'W' in label:
        with wal_patch.open() as f:
            command(['patch','-p1'],cwd=tree,stdin=f)
    if 'T' in label:
        with (tree/'src/codec/backend.rs').open('wb') as f:
            command(['git','show',f'{frozen}:src/codec/backend.rs'],cwd=repo,stdout=f)
    (tree/'examples').mkdir(exist_ok=True)
    (tree/'examples/factorial.rs').write_text(src)
    product=['src/codec/backend.rs','src/durable.rs','src/durable/overlap.rs']
    ident[label]={'sources':{p:sha(tree/p) for p in product},'binary':{}}
    for kind in ('time','alloc'):
        flags=['--','--cfg','count_alloc'] if kind=='alloc' else []
        cmd=['cargo','rustc','--locked','--release','--features','persistence','--example','factorial',
             '--target-dir',str(out/label/'target'),*flags]
        command(cmd,cwd=tree,env=dict(os.environ,CARGO_INCREMENTAL='0',CARGO_PROFILE_RELEASE_DEBUG='0'))
        target=out/label/kind
        shutil.copy2(out/label/'target/release/examples/factorial',target)
        bins[label,kind]=target
        ident[label]['binary'][kind]=sha(target)
for kind in ('time','alloc'):
    assert len({v['binary'][kind] for v in ident.values()})==4,kind
wal_paths={l.removeprefix('+++ b/') for l in wal_patch.read_text().splitlines() if l.startswith('+++ b/')}
assert 'src/durable.rs' in wal_paths and wal_paths <= set(ident['A']['sources'])
for path in ident['A']['sources']:
    matrix=[ident[l]['sources'][path] for l in ('A','T','W','TW')]
    if path.endswith('codec/backend.rs'):
        assert matrix[0]==matrix[2] and matrix[1]==matrix[3] and matrix[0]!=matrix[1],path
    elif path in wal_paths:
        assert matrix[0]==matrix[1] and matrix[2]==matrix[3] and matrix[0]!=matrix[2],path
    else:
        assert len(set(matrix))==1,path
metadata=dict(arms=ident, repeated=actual, base=version(['git','rev-parse',base]), frozen=version(['git','rev-parse',frozen]),
              rust=version(['rustc','-Vv']), model=platform.uname()._asdict(), affinity=cpu,
              device=version(['df','-PT',str(out)]), wal_patch_sha256=sha(wal_patch),probe_sha256=sha(report/'probe.rs'))
(report/'identity.json').write_text(json.dumps(metadata,indent=2)+'\n')
cases=[('write',8),('sync',32),('write',32),('sync',8)]
def measure(arm,mode,key,kind,n):
    with tempfile.TemporaryDirectory(dir=out) as state:
        cmd=['taskset','-c',str(cpu),str(bins[actual[arm],kind]),mode,state,str(n),str(key),'fixed']
        line=subprocess.check_output(cmd,text=True,timeout=90)
    wall,cpu_time,p99,p999,*counts=map(int,line.split())
    d=dict(arm=arm,mode=mode,key_bytes=key,operations=n,kind=kind,wall_ns=wall,cpu_ns=cpu_time,
           throughput=n*1e9/wall,cpu_ns_op=cpu_time/n,p99_ns=p99,p999_ns=p999,verified_reopen=True,
           elf_sha256=ident[actual[arm]]['binary'][kind])
    if counts: d.update(zip(('allocations','allocated_bytes','eight_byte_allocations'),counts,strict=True))
    return d
seq=[0,1,5,2,4,3]
rows=[]
with (report/'raw.jsonl').open('x',buffering=1) as f:
    # Keep counts and their atomic instrumentation out of all timing windows.
    for mode,key in cases:
        for label in ('A','T','W','TW'):
            r=measure(label,mode,key,'alloc',512 if mode=='sync' else 8192)
            print(json.dumps(r),file=f)
    for rnd in range(6):
        for case_ix in range(4):
            mode,key=cases[(case_ix+rnd)%4]
            case_id=cases.index((mode,key))
            for pos,index in enumerate(seq):
                arm=arms[(index+rnd+case_id)%6]
                r=measure(arm,mode,key,'time',2048 if mode=='sync' else 32768)
                r.update(round=rnd+1,position=pos+1)
                rows.append(r)
                print(json.dumps(r),file=f)
summary=[]
for mode,key in cases:
    selected={(r['round'],r['arm']):r for r in rows if r['mode']==mode and r['key_bytes']==key}
    for metric in ('wall_ns','cpu_ns_op','p99_ns','p999_ns'):
        for numerator,denominator in [('AA','A'),('T','A-means'),('W','A-means'),('TW-means','W'),('TW-means','T'),('TW-means','A-means'),('TTWW','TW')]:
            def val(rnd,lab):
                if lab=='A-means':
                    return math.sqrt(selected[rnd,'A'][metric]*selected[rnd,'AA'][metric])
                if lab=='TW-means':
                    return math.sqrt(selected[rnd,'TW'][metric]*selected[rnd,'TTWW'][metric])
                return selected[rnd,lab][metric]
            ratios=[val(i,numerator)/val(i,denominator) for i in range(1,7)]
            summary.append(dict(mode=mode,key_bytes=key,metric=metric,ratio=numerator+'/'+denominator,
                                median=statistics.median(ratios),min=min(ratios),max=max(ratios),lower=sum(r<1 for r in ratios)))
with (report/'paired.csv').open('w',newline='') as f:
    w=csv.DictWriter(f,fieldnames=summary[0].keys());w.writeheader();w.writerows(summary)
print('FACTORIAL CORE',json.dumps([r for r in summary if r['ratio'] in ('T/A-means','TW-means/W') and r['metric'] in ('wall_ns','cpu_ns_op','p99_ns')]))
