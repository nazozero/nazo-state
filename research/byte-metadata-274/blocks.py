import pathlib,json,gzip,csv,subprocess,tarfile,sys,statistics,hashlib
from collections import defaultdict
D=pathlib.Path(__file__).resolve().parent
def summarize(stage):
 out=D/stage
 with (out/'summary.txt').open('w') as f:subprocess.run([sys.executable,str(D/'stats.py'),str(out)],check=True,stdout=f)
def bad(c):return bool(c['ratio_qps']) and int(c['pairs'])>=5 and c['cmd']!='PERSIST' and float(c['ratio_qps'])<.95
def main(stage):
 merged=D/stage/'raw'; merged.mkdir(parents=True,exist_ok=True)
 for host in ('gb1','bfk'):
  with tarfile.open(D/(host+'-'+stage+'-blocks.tgz')) as t:
   for f in t.getmembers():
    if not f.isfile():continue
    block,name=f.name.split('/');i=int(block[5:])
    raw=D/(stage+'-'+block)/'raw';raw.mkdir(parents=True,exist_ok=True);b=t.extractfile(f).read()
    if name.endswith('jsonl'):
     (raw/(name+'.gz')).write_bytes(gzip.compress(b,mtime=0))
     rows=[json.loads(line) for line in b.splitlines()]
     for x in rows:
      x['block']=i
      if 'r' in x:x.update(r=int(x['r'])+i*10,original_r=x['r'])
     dest=merged/(name[:-6]+'-block'+str(i)+'.jsonl.gz');dest.write_bytes(gzip.compress(b''.join((json.dumps(x,separators=(',',':'))+'\n').encode() for x in rows),mtime=0))
    else:(raw/name).write_bytes(b);(merged/(block+'-'+name)).write_bytes(b)
 for i in range(4):summarize(stage+'-block'+str(i))
 summarize(stage)
 a=list(csv.DictReader((D/stage/'absolute.csv').open()));p=list(csv.DictReader((D/stage/'pairs.csv').open()))
 assert len(a)==363 and len(p)==2102*4
 assert all(x['base_status']==x['new_status']=='OK' for x in p)
 for i in range(4):
  for h in ('gb1','bfk'):
   rr=D/(stage+'-block'+str(i))/'raw'
   v=list(map(json.loads,gzip.open(rr/(h+'-boundary.jsonl.gz'),'rt')))
   assert len(v)==6 and all(x['status']=='OK' for x in v)
 bads=[x for x in a if bad(x)]
 with (D/stage/'below.csv').open('w',newline='') as f:
  wr=csv.DictWriter(f,a[0].keys(),lineterminator='\n');wr.writeheader();wr.writerows(bads)
 print(stage,'eligible',sum(bool(x['ratio_qps']) and int(x['pairs'])>=5 and x['cmd']!='PERSIST' for x in a),'fails',len(bads))
 for x in bads:print(*[x[k] for k in ('panel','profile','cmd','n','width','pairs','wins')],round(float(x['ratio_qps']),4))
if __name__=='__main__': main(sys.argv[1])

