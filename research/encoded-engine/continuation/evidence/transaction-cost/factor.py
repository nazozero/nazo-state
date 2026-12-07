"""Build two source trees, two Cargo feature sets, two link settings, two driver cfgs.
Use pinned Rust, two clean checkouts, a disposable work directory and a Linux CPU ID.
"""
import argparse,csv,hashlib,itertools,json,os,pathlib,random,shutil,subprocess,tempfile
from pathlib import Path
p=argparse.ArgumentParser();p.add_argument("native",type=Path);p.add_argument("candidate",type=Path);p.add_argument("work",type=Path);p.add_argument("--cpu",type=int,required=True);p.add_argument("--rounds",type=int,default=8);a=p.parse_args();w=a.work.resolve();w.mkdir(parents=True,exist_ok=True)
os.sched_setaffinity(0,{a.cpu});trees={"native":a.native.resolve(),"candidate":a.candidate.resolve()};src=trees["candidate"]/"research/encoded-engine/embedded.rs"
def run(*cmd,**kw):return subprocess.check_output(cmd,text=True,**kw).strip()
def sha(p):return hashlib.sha256(p.read_bytes()).hexdigest()
meta=dict(source={k:run('git','rev-parse','HEAD',cwd=root) for k,root in trees.items()},rustc=run('rustc','-Vv'),driver_sha256=sha(src),cpu=a.cpu,rlibs={},bins={},commands={})
bins={}
for arm,root in trees.items():
 for feat in ['default','fixed-clock']:
  target=w/('lib-'+arm+'-'+feat)
  cargo=['cargo','build','--release','--locked','--offline','--lib']
  if feat!='default':cargo+=['--features',feat]
  subprocess.run(cargo,cwd=root,env=dict(os.environ,CARGO_BUILD_JOBS='1',CARGO_TARGET_DIR=str(target),CARGO_PROFILE_RELEASE_DEBUG='0',CARGO_INCREMENTAL='0'),check=True)
  lib=target/'release/libnazo_state.rlib'
  dirs=sorted({p.parent for ext in ('*.rlib','*.so') for p in (target/'release').rglob(ext)})
  meta['rlibs'][arm+'/'+feat]=sha(lib)
  deps=[i for d in dirs for i in ('-L','dependency='+str(d))]
  for link,project in itertools.product(['default','thin'],[False,True]):
   tag=f'{arm}-{feat}-{link}-p{int(project)}';exe=w/tag
   cmd=['rustc','--edition=2024','-C','opt-level=3','-C','codegen-units=1']
   if link=='thin':cmd+=['-C','lto=thin']
   if arm=='native':cmd+=['--cfg','baseline']
   if project:cmd+=['--cfg','projection_bench']
   cmd += [str(src),'--extern','nazo_state='+str(lib),*deps,'-o',str(exe)]
   subprocess.run(cmd,check=True)
   meta['bins'][tag]=sha(exe);meta['commands'][tag]=cmd;bins[feat,link,project,arm]=exe
   (w/'identity.json').write_text(json.dumps(meta,indent=2))
with (w/'rounds.csv').open('w') as f:
 out=csv.writer(f);out.writerow(['round','position','features','link','projection','arm','phase','count','wall_ns','pss_kib','p95','p99','p999','cpu_ns','samples'])
 cells=list(itertools.product(['default','fixed-clock'],['default','thin'],[False,True]));rng=random.Random(47)
 for rnd in range(a.rounds):
  rng.shuffle(cells)
  for features,link,project in cells:
   arms=['native','candidate'] if rnd%2==0 else ['candidate','native']
   for order,arm in enumerate(arms,1):
    result=run(str(bins[features,link,project,arm]),'tx2','524288')
    out.writerow([rnd+1,order,features,link,int(project),arm,*result.split(',')]);f.flush()
