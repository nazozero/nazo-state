from pathlib import Path
import hashlib,itertools,json,os,platform,random,subprocess,sys,tempfile,time
p=Path(__file__).resolve().parent
h=sys.argv[1]; phase=sys.argv[2]
off=['0js','78t','bad'].index(h)
cpus=sorted(os.sched_getaffinity(0))[:5]
os.sched_setaffinity(0,cpus)
def digest(f):return hashlib.sha256(f.read_bytes()).hexdigest()
def one(out,cell,work,repeats,arms):
    tasks,sz,keys,active,rounds,steps,threshold,reads,final=cell
    for rep in range(repeats):
        seed=91111+17*rep
        for timed in (False,True):
            shift=(off+rep+int(timed)+len(work))%len(arms)
            for pos,a in enumerate(arms[shift:]+arms[:shift]):
                with tempfile.TemporaryDirectory(dir=p) as d:
                    args=[str(p/a),str(Path(d)/'db'),'8',str(keys),str(active),str(sz),str(tasks),str(rounds),str(steps),str(seed),str(timed).lower()]
                    env=dict(os.environ,PANEL_ROTATION_BYTES=str(threshold),PANEL_READ_PERCENT=str(reads))
                    if final:env['PANEL_FINAL_ONLY']='1'
                    child=subprocess.run(args,env=env,text=True,capture_output=True)
                    row=dict(host=h,phase=phase,case=work,pair=rep,seed=seed,timed=timed,arm=a,position=pos,cpu=cpus,threshold=threshold,read_percent=reads,final_only=final,sha256=sha[a],args=args[2:],returncode=child.returncode)
                    if child.returncode:row.update(stderr=child.stderr,stdout=child.stdout)
                    else:row['metrics']={k:int(v) for k,v in (x.split('\t') for x in child.stdout.splitlines())}
                    print(json.dumps(row,separators=(',',':')),file=out)
                    if child.returncode:raise RuntimeError(child.stderr)
                    m=row['metrics']
                    assert m['verified_live']==m['verified_live_reopen']==keys and m['operations']==rounds*steps*tasks and m['read_ops']+m['write_ops']==m['operations']
                    if a in ('full','reuse','f3','f4parallel'):assert m['verified_archive_reopen']==keys
                    if a in ('os','local','f4os','f4local','full','reuse','f3','f4parallel'):
                        assert m['wal_records']==m['write_ops'] and m['pending_after_drain']==0
                        if threshold<2**40:assert m['physical_rotations']>0
with (p/(phase+'.jsonl')).open('x',buffering=1) as out:
    if phase=='local':
        arms=['local','os','aof_fence']
        sha={a:digest(p/a) for a in arms}
        cells=list(itertools.product([1,4],[64,4096],[256,4096],[0,80]))
        random.Random(27489).shuffle(cells)
        for t,b,k,r in cells:
            name=f'{t}w-{b}b-{k}keys-{r}read'
            one(out,(t,b,k,k,1,16384//t,2**40,r,True),name,2,arms)
    elif phase=='f4local':
        arms=['f4local','f4os','aof_fence']
        sha={a:digest(p/a) for a in arms}
        cells=[(1,64,256,0),(1,4096,4096,80),(4,64,256,80),(4,4096,4096,0),(4,4096,4096,80)]
        for t,b,k,r in cells:
            one(out,(t,b,k,k,1,16384//t,2**40,r,True),f'{t}w-{b}b-{k}keys-{r}read',3,arms)
    elif phase=='archive':
        arms=['full','reuse','f3','aof_snapshot','epoch']
        sha={a:digest(p/a) for a in arms}
        cells=[
            ('dispersed4k',(4,4096,4096,4096,8,1024,512*1024,0,False)),
            ('sparse4k',(4,4096,4096,4096,8,8,64*1024,0,False)),
            ('onehot4k',(1,4096,256,256,8,2048,512*1024,0,False)),
            ('mixed4k',(4,4096,4096,4096,8,1024,512*1024,80,False)),
            ('small64',(4,64,4096,4096,8,1024,16*1024,0,False)),
        ]
        for name,cell in cells:one(out,cell,name,5,arms)
    elif phase=='parallel':
        arms=['reuse','f4parallel','aof_snapshot']
        sha={a:digest(p/a) for a in arms}
        cells=[('dispersed4k',(4,4096,4096,4096,8,1024,512*1024,0,False)),
               ('sparse4k',(4,4096,4096,4096,8,8,64*1024,0,False)),
               ('onehot64',(1,64,256,256,8,2048,16*1024,0,False))]
        for name,cell in cells:one(out,cell,name,3,arms)
    elif phase=='production':
        arms=['prodwrite','aof_fence']
        sha={a:digest(p/a) for a in arms}
        for t,b in itertools.product([1,4],[64,4096]):
            one(out,(t,b,4096,4096,1,16384//t,2**40,0,True),f'{t}w-{b}b-4096keys-0read',4,arms)
    else:raise ValueError(phase)
