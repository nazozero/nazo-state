import json,subprocess,sys,tempfile,os,collections,gzip,hashlib
from pathlib import Path
r=Path.cwd();host=sys.argv[1];pin=','.join(map(str,json.loads(Path('/tmp/nazo-f02191b-kevy-01/env.json').read_text())['selected'][:4]))
def duration(z):return z['end_ns']-z['start_ns']
def intersection(a,b,c,d):return max(0,min(b,d)-max(a,c))
with Path('attribution.jsonl').open('x',buffering=1) as stats:
 for rep in range(3):
  for arm in (('clean','align') if (rep+['0js','78t','bad'].index(host))%2==0 else ('align','clean')):
   with tempfile.TemporaryDirectory(dir=r) as tmp:
    raw=Path(tmp)/'events'
    with raw.open('wb') as err:
     p=subprocess.run(['taskset','-c',pin,r/('diag-'+arm),str(Path(tmp)/'db')],env=os.environ|{'SEED':str(91111+rep*54919),'TIMED':'yes','ARM':'prior','KEYS':'4096','BYTES':'4096','SHARDS':'8'},stdout=subprocess.PIPE,stderr=err,check=True,timeout=90)
    v=json.loads(p.stdout);assert v['checked']==8192 and v['ops']==65536 and v['count']==65536
    with raw.open('rb') as inp:rows=list(map(json.loads,inp))
    dropped=[z['count'] for z in rows if z['kind']=='dropped'];assert len(dropped)==5 and not any(dropped),dropped
    kind=lambda s:[z for z in rows if z['kind']==s]
    op=lambda z:(z['worker'],z['epoch'],z['op']);K={k:{op(z):z for z in kind(k)} for k in ('api','outer_wait','inner_wait')};assert all(len(x)==65536 for x in K.values())
    held={}
    for level in ('outer','inner'):
     bounds={(z['checkpoint'],z['shard']):z['start_ns'] for z in kind('save_'+level+'_release')}
     H=collections.defaultdict(list)
     for z in kind('save_'+level+'_acquire'):
      H[z['shard']].append((z['end_ns'],bounds[z['checkpoint'],z['shard']]))
     assert sum(map(len,H.values()))>=64;held[level]=H
    block=collections.defaultdict(list)
    for k,z in K['inner_wait'].items():
     for a,b in held['inner'][z['shard']]:
      i=max(a,z['start_ns']);j=min(b,z['end_ns'])
      if i<j:block[K['outer_wait'][k]['shard']].append((i,j,z['shard'],k[0]))
    top=sorted(K['api'].keys(),key=lambda k:duration(K['api'][k]),reverse=True)[:66];evidence=[]
    for k in top:
     inn=K['inner_wait'][k];out=K['outer_wait'][k]
     direct=sum(intersection(inn['start_ns'],inn['end_ns'],lo,hi) for lo,hi in held['inner'][inn['shard']])
     saver=sum(intersection(out['start_ns'],out['end_ns'],lo,hi) for lo,hi in held['outer'][out['shard']])
     other=same=0
     for lo,hi,ns,worker in block[out['shard']]:
      if worker==k[0]:continue
      delta=intersection(out['start_ns'],out['end_ns'],lo,hi)
      if ns==inn['shard']:same+=delta
      else:other+=delta
     z=dict(worker=k[0],epoch=k[1],op=k[2],api=duration(K['api'][k]),outer=duration(out),inner=duration(inn),inner_shard=inn['shard'],dirty_shard=out['shard'],direct=direct,saver=saver,same=same,cross=other)
     assert direct<=z['inner'] and saver+same+other<=z['outer'];evidence.append(z)
    v.update(host=host,rep=rep,arm=arm,top=evidence,total_events=len(rows),dropped=dropped,raw_sha256=hashlib.sha256(raw.read_bytes()).hexdigest())
    with raw.open('rb') as src,gzip.open(r/f'diag-{host}-{arm}-{rep}.gz','wb',compresslevel=1) as dst:
     import shutil;shutil.copyfileobj(src,dst)
    stats.write(json.dumps(v)+'\n')

