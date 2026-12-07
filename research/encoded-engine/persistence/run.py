"""Build with the same rustc and release rlibs as the baseline/candidate TCP server.
python run.py BASE_RELEASE_DIR CANDIDATE_RELEASE_DIR EXT4_SCRATCH > raw.csv
"""
import csv, fcntl, hashlib, os, subprocess, sys, tempfile
from pathlib import Path
here=Path(__file__).resolve().parent
base,candidate,scratch=map(lambda p:Path(p).resolve(),sys.argv[1:4])
scratch.mkdir(exist_ok=True,parents=True)
def sha(path):
    with open(path,'rb') as f:return hashlib.file_digest(f,'sha256').hexdigest()
with tempfile.TemporaryDirectory(dir=scratch) as tmp:
    work=Path(tmp)
    for label,release in [('main',base),('candidate',candidate)]:
        [rlib]=release.rglob('libnazo_state-*.rlib')
        deps=[arg for d in sorted({p.parent for ext in ('*.rlib','*.so') for p in release.rglob(ext)}) for arg in ['-L', 'dependency='+str(d)]]
        subtree=[str(w) for w in ('--cfg','baseline')] if label=='main' else []
        subprocess.run(['rustc','--edition=2024','-C','opt-level=3','-C','codegen-units=1',*subtree,here/'embedded.rs','--extern','nazo_state='+str(rlib),*deps,'-o',work/label],check=True)
    db=work/'fixture'
    subprocess.run([work/'main','seed',db,'write','explicit','independent','changing'],check=True)
    expected=sha(db/'state.wal')
    out=csv.writer(sys.stdout)
    out.writerow(['round','mode','api','key','pattern','variant','operation','count','elapsed_ns','cpu_ns','p50_ns','p99_ns','p999_ns','pss_kib','rss_high_kib','binary_sha256','wal_fixture_sha256'])
    for rnd in range(int(os.environ.get('ROUNDS','6'))):
        for op,m,k,p in ([(o,m,k,p) for o in ['puts'] for m in ['write','sync'] for k,p in [('shared','same'),('shared','changing'),('independent','changing')]]+[('open',m,'independent','changing') for m in ['write','sync']]):
            variants=[('main','generic'),('candidate','explicit'),('main','explicit')]
            variants=variants[rnd%3:]+variants[:rnd%3]
            if rnd%2:variants.reverse()
            for label,api in variants:
                with open('/tmp/nazo-unified-9218-bench.lock','a') as lock, tempfile.TemporaryDirectory(dir=scratch) as tmpdb:
                    fcntl.flock(lock,fcntl.LOCK_EX)
                    path=db if op=='open' else Path(tmpdb)/'store'
                    res=subprocess.check_output(['taskset','-c','4-7',work/label,op,path,m,api,k,p],text=True,timeout=180).strip().split(',')
                    out.writerow([rnd,m,api,k,p,label,*res,sha(work/label),expected if op=='open' else '']);sys.stdout.flush()
    assert sha(db/'state.wal')==expected
