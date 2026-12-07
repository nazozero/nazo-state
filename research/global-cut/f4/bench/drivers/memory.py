from pathlib import Path
import hashlib, itertools, json, os, random, subprocess, sys, tempfile
p=Path(__file__).resolve().parent
label=sys.argv[1]
exe=p/'memory-panel'
assert hashlib.sha256(exe.read_bytes()).hexdigest()=='e63af9973fa286431a3499ab9b503c10c5537237e309a2fd45df2707801e03cc'
cpus=[]
seen=set()
for c in sorted(os.sched_getaffinity(0)):
    d=Path(f'/sys/devices/system/cpu/cpu{c}/topology')
    key=tuple((d/n).read_text().strip() for n in ['physical_package_id','core_id'])
    if key not in seen:cpus.append(c);seen.add(key)
assert len(cpus)>=4
cases=list(itertools.product([1,4],[64,4096],[256,4096],['read','write','mixed80']))
with (p/'memory.jsonl').open('x',buffering=1) as out:
    for rep in range(2):
        shuffled=cases[:]; random.Random(751008+rep).shuffle(shuffled)
        for i,(workers,sz,keys,work) in enumerate(shuffled):
            for timed in [False,True]:
                names=['nazo','kevy']
                if (rep+cases.index((workers,sz,keys,work))+int(timed)+['0js','78t','bad'].index(label))%2:names.reverse()
                for pos,name in enumerate(names):
                    with tempfile.TemporaryDirectory(dir=p) as temp:
                        count=131072 if timed else 262144
                        seed=976813+rep*65537
                        pin=','.join(map(str,cpus[:workers]))
                        args=['taskset','-c',pin,str(exe),name,'memory','latency' if timed else 'throughput','bytes64' if sz==64 else 'bytes4k',work,str(workers),str(keys),str(count//workers),'8',str(seed),str(Path(temp)/'db'),pin+','+str(cpus[0])]
                        v=subprocess.run(args,capture_output=True,text=True)
                        row=dict(host=label,pair=rep,arm=name,work=work,writers=workers,size=sz,keys=keys,timed=timed,seed=seed,position=pos,cpu=pin,returncode=v.returncode)
                        if v.returncode:row['stderr']=v.stderr
                        else:
                            m=json.loads(v.stdout); row['metrics']=m
                            assert m['ops']==count and m['verified_keys']==keys and m['samples']==(count if timed else 0)
                        print(json.dumps(row,separators=(',',':')),file=out)
                        if v.returncode:raise RuntimeError(v.stderr)
