"""J6 direct ByteStore controls. Same public H driver, data and Drop contract."""
import random, json, os, sys
def plan(arms):
    rng=random.Random(1586556)
    cells1=[(layer,op,n,64,256,6000 if op=='mix' else 6144)
            for layer in ('byte','native') for op in ('set','get','mix') for n in (1,4)]
    cases=[('byte','set',31,256,6144),('byte','set',81,256,6144),
           ('byte','set',64,8192,168),('byte','resize',64,256,3840),
           ('byte','ttl',64,256,2048),('byte','take',64,256,1024),
           ('byte','set',4096,256,768),('native','set',4096,256,768)]
    cells=cells1+[(l,o,n,s,k,it) for l,o,s,k,it in cases for n in (1,4)]
    for r in range(6):
        if not r%2:order={c:rng.sample(arms,len(arms)) for c in cells}
        for c in rng.sample(cells,len(cells)):
            for a in order[c][::-1] if r%2 else order[c]:yield a,r,c
if __name__=='__main__':
    from run import run
    assert os.getenv('H_INIT8')=='1' and os.getenv('H_CORE')=='168'
    for a,r,c in plan(sys.argv[1].split(',')):
        print(json.dumps(run(a,sys.argv[2],c,r,1),separators=(',',':')),flush=True)
