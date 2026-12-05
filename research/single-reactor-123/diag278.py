from grid import *
from collections import Counter
def threads(pid):
 out=[]
 for t in Path('/proc',str(pid),'task').iterdir():
  try:
   fields=dict(line.split(':',1) for line in (t/'status').read_text().splitlines() if ':' in line)
   out.append((fields['Name'].strip(), fields['Cpus_allowed_list'].strip(), (t/'schedstat').read_text().split()[:2],int(fields['voluntary_ctxt_switches'])))
  except FileNotFoundError:pass
 return out
with open(host+'-278diag.jsonl','x',buffering=1) as f:
 for r in range(6):
  for a in (['Nazo','Kevy'] if (idx+r)%2==0 else ['Kevy','Nazo']):
   with tempfile.TemporaryDirectory(dir=p) as td,serve(a,1,Path(td)) as (port,pr,_):
    for cmd in ['GET','SET']:
     t=threads(pr.pid)
     m=bench(port,pr,cmd,('single',1,1,1,64,4096,4096),751291+r%2);u=threads(pr.pid)
     add(f,dict(host=host,r=r,engine=a,cmd=cmd,before=t,after=u)|m)
