from grid import *
import itertools
stage=sys.argv[2];candidate=sys.argv[3]
orders=list(itertools.permutations(['main','candidate','Kevy']))
if stage=='focus':profiles=[('single',1,1,1,64,4096,4096)];verbs=['GET','SET']; nr=6
else:profiles=[('single',1,1,1,64,4096,4096),('multi',4,16,1,64,4096,4096),('4K-P16',4,16,16,4096,4096,4096)];verbs=commands+mixed;nr=6
with open(f'{host}-278-{stage}-{candidate}.jsonl','x',buffering=1) as f:
 for r in range(nr):
  for j,cfg in enumerate(profiles):
   for arm in orders[(r+idx+j)%6]:
    e='Kevy' if arm=='Kevy' else 'Nazo';progs['Nazo']=candidate if arm=='candidate' else 'measured'
    seed=751291+r%3
    with tempfile.TemporaryDirectory(dir=p) as td,serve(e,cfg[1],Path(td)) as (port,pr,_):
     for cmd in (['GET'] if j==2 else verbs):
      m=bench(port,pr,cmd,cfg,seed)
      add(f,dict(host=host,r=r+1,seed=seed,arm=arm,cmd=cmd,profile=cfg[0],order=orders[(r+idx+j)%6].index(arm))|m)

