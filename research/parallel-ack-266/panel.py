import os,sys,tempfile,subprocess,json,itertools
from pathlib import Path
host,mode=sys.argv[1:3]; idx=int(host=='bfk')
cp=list(sorted(os.sched_getaffinity(0))); topology={n:Path(f'/sys/devices/system/cpu/cpu{n}/topology/thread_siblings_list').read_text().strip() for n in cp};cp=list(dict.fromkeys([next(n for n in cp if topology[n]==g) for g in topology.values()]+cp))
if mode=='screen':
 arms=['decoder','extend','cohort']; rounds=3
 cases=[(4,16384,'ack','independent',1024),(4,16384,'ack','hot',512),(1,16384,'ack','independent',256)]
else:
 arms=['base','new','kevy'];rounds=6
 cases=[(4,16384,'ack','independent',2048),(4,16384,'async','independent',8192),(4,16384,'ack','hot',1024),(1,16384,'ack','independent',1024),(4,64,'ack','independent',1024),(4,16384,'async_existing','independent',8192),(4,64,'async','independent',8192)]
perm=list(itertools.permutations(arms))
with open(host+'-'+mode+'.jsonl','x',buffering=1) as f:
 for r in range(rounds):
  for j,(n,w,cmd,dist,ops) in enumerate(cases):
   for arm in perm[(r+j+idx*3)%6] if mode!='screen' else [arms[(i+r+j+idx)%3] for i in range(3)]:
    with tempfile.TemporaryDirectory(dir='.')as td:
     seed=(94203 if mode=='screen' else 866271)+r
     args=['taskset','-c',','.join(map(str,cp[:n])),'arms/'+('new' if arm=='kevy' else arm),'kevy' if arm=='kevy' else 'nazo-reused' if arm=='new' and cmd=='async_existing' else 'nazo',8,n,w,'async' if cmd=='async_existing' else cmd,dist,'timed',ops,seed,Path(td).resolve()/'db']
     run=subprocess.run(list(map(str,args)),capture_output=True,text=True,timeout=120)
     row=dict(host=host,r=r,arm=arm,cmd=cmd,n=n,w=w,dist=dist,ops=ops,seed=seed)
     if run.returncode:row['error']=run.stderr[-700:]
     else:
      m=json.loads(run.stdout.strip().splitlines()[-1]);assert m['ops']==ops and m['verified']==(1 if dist=='hot' else 128);row['m']=m;row['allocation_bytes']=sum(f.stat().st_blocks*512 for f in Path(td).rglob('*') if f.is_file());row['root_magic']=(next(Path(td).rglob('state.wal')).open('rb').read(8).decode() if arm!='kevy' else None);assert arm!='new' or row['root_magic']==('NZSTATE1' if cmd=='async' else 'NZHYB257')
     print(json.dumps(row),file=f)
