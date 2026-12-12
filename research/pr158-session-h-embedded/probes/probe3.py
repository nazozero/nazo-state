"""Exploratory probes only. Same features and compiler flags, isolated release-only core builds."""
import os,sys,json,random,subprocess as sp
from pathlib import Path
from run import run
from arun import run as arun
rng=random.Random(6553158)
cases={
'extent':[('native', 'take',n,s,256,it) for n in (1,4) for s,it in ((32,1024),(64,1024),(4096,160))]+
         [('byte','take',n,s,256,it) for n in (1,4) for s,it in ((32,1024),(64,1024),(4096,160))]+
         [('byte','resize',n,64,256,2000) for n in (1,4)]+
         [('native', op,n,64,256,4096) for op in ('get','set','mix') for n in (1,4)],
'patch':['queue8','queue8192','push','hash50','mixed50','get','set'],
}
if __name__=='__main__':
    kind,armtext,n=sys.argv[1:]
    arms=armtext.split(',')
    cells=cases[kind]
    def one(a,c,r,counter=False):
        if isinstance(c,str):
            return arun(a+'-union','native',c,r,.25 if counter else .65,counter)
        return run(a,'union',c,r,1)
    for r in range(int(n)):
        if r%2==0:orders={c:rng.sample(arms,len(arms)) for c in cells}
        for c in rng.sample(cells,len(cells)):
            for a in orders[c][::-1] if r%2 else orders[c]:
                print(json.dumps(one(a,c,r),separators=(',',':')),flush=True)
    if kind=='patch':
        for c in cells:
            for a in arms:
                print(json.dumps(one(a,c,int(n),True),separators=(',',':')),flush=True)
