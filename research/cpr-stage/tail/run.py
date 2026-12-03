import json,os,tempfile,sys,itertools,subprocess
from pathlib import Path
r=Path.cwd();host=sys.argv[1];off=['0js','78t','bad'].index(host);cpu=','.join(map(str,json.loads(Path('/tmp/nazo-f02191b-kevy-01/env.json').read_text())['selected'][:4]))
perm=list(itertools.permutations(('clean','align','kevy')))
with Path('times.jsonl').open('x',buffering=1) as out:
 for rep in range(6):
  for kind,sh,n,size,w in [('saturated',8,4096,4096,4),('saturated',64,4096,4096,4),('saturated',1,4096,4096,4),('saturated',8,256,64,4),('paced',8,4096,4096,4)]:
   for phase in (['no','yes'] if kind=='saturated' and rep%2==0 else ['yes','no'] if kind=='saturated' else ['yes']):
    for arm in perm[(rep+2*off)%6]:
     exe=r/(('sat-' if kind=='saturated' else 'open-')+('align' if arm=='align' else 'clean'));env=os.environ|{'TIMED':phase,'ARM':'kevy' if arm=='kevy' else 'prior','SHARDS':str(sh),'SEED':str(91111+rep*54919),'BYTES':str(size),'KEYS':str(n),'WRITERS':str(w)}
     with tempfile.TemporaryDirectory(dir=r) as tmp:
      args=[tmp] if kind=='saturated' else [str(n),tmp];p=subprocess.run(['taskset','-c',cpu,exe,*args],env=env,capture_output=True,text=True,check=True,timeout=60);v=json.loads(p.stdout)
      if kind=='saturated':assert v['ops']==65536 and v['checked']==2*n and v['count']==(65536 if phase=='yes' else 0)
      else:assert v['writes']['count']==12000 and v['verified_live']==n and v['verified_reopen']==n
      v.update(host=host,rep=rep,kind=kind,arm=arm,phase=phase,sh=sh,size=size,ws=n);out.write(json.dumps(v)+'\n')
