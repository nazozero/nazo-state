"""Linux checkpoint study. python study.py OUT BASE_TREE [LABEL=TREE ...]"""
import csv, hashlib, os, shutil, struct, subprocess, sys, tempfile, zlib
from pathlib import Path

here=Path(__file__).resolve().parent
out=Path(sys.argv[1]).resolve()
base=Path(sys.argv[2]).resolve()
trees={"A":base, **{x.split("=",1)[0]:Path(x.split("=",1)[1]).resolve() for x in sys.argv[3:]}}
if len(trees)<2: raise SystemExit(__doc__)
out.mkdir(exist_ok=True,parents=True)
cpus=sorted(os.sched_getaffinity(0))[:2]
cpu=str(cpus[0])
pair=",".join(map(str,cpus))
def sha(p):
    with open(p,'rb') as f:return hashlib.file_digest(f,'sha256').hexdigest()
def run(args,**kw):
    return subprocess.run(list(map(str,args)),check=True,**kw)
def call(cpu,binary,*args):
    return run(['taskset','-c',cpu,binary,*args],capture_output=True,text=True).stdout.strip().split(',')
def var(q):
    data=bytearray()
    while q>=128:data.append(128|(q%128));q//=128
    data.append(q);return data
def seed_ttl(path,shape,n):
    # Canonical ordinary WAL. Each group is below the API's 64-operation limit.
    with open(path,'wb') as f:
        f.write(b'NZSTATE1')
        for i in range(0,n,32):
            ops=bytearray();count=0
            for k in range(i,min(i+32,n)):
                put=bytes([0,8])+k.to_bytes(8,'little')+bytes([24])+bytes([k%251])*24
                ops+=put+bytes([1])+var(4102444800)+var(0); count+=1
                if shape=='stale':
                    ops+=put+bytes([0]);count+=1
            payload=var(count)+ops; size=len(payload)
            f.write(struct.pack('<QQI',size,((1<<64)-1)^size,zlib.crc32(payload)))
            f.write(payload)
def source_id(tree):
    return run(['git','rev-parse','HEAD'],cwd=tree,capture_output=True,text=True).stdout.strip()
def diff_id(tree):
    raw=run(['git','diff','--binary','HEAD','--','src','crates'],cwd=tree,capture_output=True).stdout
    return hashlib.sha256(raw).hexdigest()
with tempfile.TemporaryDirectory(dir=out) as temporary:
    work=Path(temporary)
    target=Path(os.environ.get('CHECKPOINT_BENCH_TARGET_DIR',work/'target')).resolve()
    binaries={}
    with open(out/'identities.csv','w') as stream:
        ident=csv.writer(stream);ident.writerow(['arm','source','production_diff_sha256','probe_sha256','overlap_sha256','fault_probe_sha256','cpus','fs'])
        for arm,tree in trees.items():
            project=work/('build-'+arm);(project/'src'/'bin').mkdir(parents=True)
            for name in ['probe','overlap','fault']:
                shutil.copy(here/(name+'.rs'),project/'src'/'bin'/(name+'.rs'))
            (project/'Cargo.toml').write_text(f"""[package]
name="checkpoint-probes"
version="0.1.0"
edition="2024"
[dependencies]
nazo-state={{path="{tree}",features=["persistence","fixed-clock"]}}
[profile.release]
lto="thin"
codegen-units=1
debug=1
""")
            shutil.copy(tree/'Cargo.lock',project/'Cargo.lock')
            run(['cargo','build','--release','--bins','--target-dir',target,'--manifest-path',project/'Cargo.toml'])
            d=work/('bin-'+arm);d.mkdir();binaries[arm]=d
            for n in ['probe','overlap','fault']:shutil.copy(target/'release'/n,d/n)
            ident.writerow([arm,source_id(tree),diff_id(tree),*(sha(d/n) for n in ['probe','overlap','fault']),pair,run(['stat','-f','-c','%T',out],capture_output=True,text=True).stdout.strip()])
    binaries['A2']=binaries['A']
    names=list(binaries)
    # Alternate forward/reverse rotated orders. Each arm runs as a new process.
    orders=[names[i:]+names[:i] for i in range(len(names))]
    orders += [list(reversed(s)) for s in orders]
    with open(out/'rounds.csv','w') as stream,open(out/'overlap.csv','w') as overlap:
        table=csv.writer(stream);table.writerow(['round','arm','shape','keys','width','elapsed_ns','cpu_ns','rss_before_kib','pss_before_kib','rss_max_kib','pss_after_kib','file_bytes','fixture_sha256'])
        ov=csv.writer(overlap);ov.writerow(['round','arm','mode','checkpoint_start_ns','checkpoint_end_ns','call_start_ns','call_end_ns'])
        shapes=[('permanent',131072,24),('permanent',4096,16384),('permanent',4,524288),('future',65536,24),('stale',65536,24)]
        for shape,n,width in shapes:
            seed=work/'seed';seed.mkdir()
            if shape=='permanent':call(cpu,binaries['A']/'probe','seed',seed,n,width)
            else:seed_ttl(seed/'state.wal',shape,n)
            digest=sha(seed/'state.wal')
            for rnd,order in enumerate(orders):
                for arm in order:
                    with tempfile.TemporaryDirectory(dir=work) as sub:
                        os.link(seed/'state.wal',Path(sub)/'state.wal')
                        vals=call(cpu,binaries[arm]/'probe','checkpoint',sub,n,width)
                        table.writerow([rnd,arm,shape,n,width,*vals,digest]);stream.flush()
                if n==4096:
                    for mode in ['reader','writer','barrier']:
                        for arm in order:
                            with tempfile.TemporaryDirectory(dir=work) as sub:
                                if mode=='writer':shutil.copyfile(seed/'state.wal',Path(sub)/'state.wal')
                                else:os.link(seed/'state.wal',Path(sub)/'state.wal')
                                values=call(pair,binaries[arm]/'overlap',mode,sub)
                                ov.writerow([rnd,arm,mode,*values]);overlap.flush()
            assert sha(seed/'state.wal')==digest
            shutil.rmtree(seed)
    run(['cc','-shared','-fPIC','-O2','-o',work/'fault.so',here/'fault.c','-ldl'])
    with open(out/'faults.csv','w') as stream:
        table=csv.writer(stream);table.writerow(['arm','mode','fault','exit','original_wal_unchanged','cross_reopened'])
        for arm,d in binaries.items():
            if arm=='A2':continue
            for mode in ['write','sync']:
                for fault in ['eio','exit']:
                    with tempfile.TemporaryDirectory(dir=work) as path:
                        call(cpu,binaries['A']/'fault','seed',mode,path)
                        before=sha(Path(path)/'state.wal')
                        env=dict(os.environ,LD_PRELOAD=str(work/'fault.so'),CHECKPOINT_FAULT=fault)
                        proc=subprocess.run([str(d/'fault'),'cut',mode,path],env=env)
                        # Unmodified snapshot writers do not backpatch, so never trigger this hook.
                        expect = 'write_snapshot_frame' in (trees[arm]/'src/journal.rs').read_text()
                        assert proc.returncode == (77 if expect else 0),(arm,mode,fault,proc.returncode)
                        unchanged = sha(Path(path)/'state.wal')==before
                        if expect:assert unchanged
                        call(cpu,binaries['A']/'fault','verify',mode,path)
                        table.writerow([arm,mode,fault,proc.returncode,unchanged,True]);stream.flush()
