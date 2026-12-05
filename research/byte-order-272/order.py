from grid import *
# Rotate order independently of the intervention; both engines see each seed.
ARM=('base','new')
TCP64=('pre',4,16,16,64,4096,4096)
TCP4K=('get',4,16,16,4096,4096,4096)
VERBS=commands+mixed
NATIVE=['owned','replace','delete','exists','getdel','incr','nx_miss','xx']
def process_native(arm,work,seed,elf='new-abi'):
    total=1024 if work in ('delete','getdel','nx_miss') else 16384
    result=run(elf,['nazo' if arm=='base' else 'bytes',work,4,1024,16384,total//4,8,'uniform',seed,mask(native[:4]),0,'-',0],native[:4])
    assert result['oracle_passed'] and result['operations']==total
    return dict(qps=total*1e9/result['wall_ns'],cpu_us=result['cpu_ns']/1000/total,p99_us=result['api']['p99']/1000,ops=total)
def tcp(arm,cfg,verbs,seed):
    progs['Nazo']=arm+'-server'
    with tempfile.TemporaryDirectory(dir=p) as td,serve('Nazo',4,Path(td)) as (port,proc,_):
        results=[]
        for v in verbs:
            z=bench(port,proc,v,cfg,seed)
            assert z['status']=='OK',(v,z)
            results.append(z)
        return results[0]
def record(f,case,r,arm,pos,seed,z):
    add(f,dict(host=host,case=case,r=r+1,arm=arm,pos=pos,seed=seed)|z)
with open(host+'-order.jsonl','x',buffering=1) as out:
 for r in range(8):
    seed=751291+r
    cases=[(False,False),(False,True),(True,False),(True,True)]
    for j in range(4):
        k=(j+r+idx)%4;pre,traffic=cases[k]
        arms=list(ARM)[::1 if (r+k+idx)%2==0 else -1]
        if pre:
            for a in arms[::-1]:tcp(a,TCP64,VERBS,seed)
        for pos,a in enumerate(arms):
            z=tcp(a,TCP4K,VERBS if traffic and pos==0 else ['GET'],seed)
            record(out,f'tcp-pre{int(pre)}-gap{int(traffic)}',r,a,pos,seed,z)
    seed=881733+r
    for j in range(2):
        pre=(j+r+idx)%2
        arms=list(ARM)[::1 if (r+pre+idx)%2==0 else -1]
        if pre:
            for n,work in enumerate(NATIVE):
                for a in (arms if n%2==0 else arms[::-1]):process_native(a,work,seed)
        for pos,a in enumerate(arms):record(out,f'native-pre{pre}',r,a,pos,seed,process_native(a,'rmw',seed))
    # Same generic API, both frozen driver ELFs. Then a blind identical-ELF A/A.
    for j,case in enumerate(('link','identical')):
        for pos,label in enumerate(list(ARM)[::1 if (r+idx+j)%2==0 else -1]):
            elf='prior-abi' if case=='link' and label=='base' else 'new-abi'
            record(out,case,r,label,pos,seed,process_native('base','rmw',seed,elf))
