from pathlib import Path
import os,subprocess as sp,tempfile,json,re,collections,sys
p=Path.cwd();cp=','.join(map(str,sorted(os.sched_getaffinity(0))[:4]))
for arm in sys.argv[1:]:
 for r in range(3):
  with tempfile.TemporaryDirectory() as td:
   m=p/f'map-{arm}-{r}.txt';z=sp.run(['taskset','-c',cp,'arms/'+arm,'nazo', '8','4','64','ack','independent','timed','1024',str(866271+r),td+'/db'],capture_output=True,text=True,env=dict(os.environ,LD_PRELOAD=str(p/'full/map.so'),MAP_OUT=str(m)));assert z.returncode==0 and m.is_file(),z.stderr
   groups=collections.Counter(); details=[]; k=''; size=0
   for l in m.read_text().splitlines():
    if re.match('^[a-f0-9]+-[a-f0-9]+ ',l):
     a,*parts=l.split();v,w=(int(x,16) for x in a.split('-'));size=(w-v)//1024;k=parts[-1] if len(parts)>4 else 'anonymous';k=k if k=='anonymous' or k[0]=='[' else ('exe' if k.endswith('arms/'+arm) else k.split('/')[-1]); perm=parts[0]
    if l.startswith('Pss:'):
     val=int(l.split()[1]); groups[k]+=val
     if k=='anonymous' and val:details.append([size,val,perm])
   print(json.dumps(dict(arm=arm,r=r,pss_kib=groups,anonymous=details)),flush=True)
