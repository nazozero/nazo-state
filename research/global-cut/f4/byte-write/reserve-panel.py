"""Factorial of framing owner and buffer reservation; all arms pay the final barrier."""
import hashlib, itertools, json, os, pathlib, subprocess, sys, tempfile
p=pathlib.Path(__file__).resolve().parent
host=sys.argv[1]
off=("0js","78t","bad").index(host)
cpus=sorted(os.sched_getaffinity(0))[:5]
os.sched_setaffinity(0,cpus)
arms=("ready","ready-reserve","direct","direct-reserve","kevy")
files={a:(pathlib.Path(os.environ.get("F4_REFERENCE","/tmp/nazo-f4-final-02"))/"aof_fence" if a=="kevy" else p/a) for a in arms}
sha={a:hashlib.sha256(path.read_bytes()).hexdigest() for a,path in files.items()}
with (p/("reserve-"+host+".jsonl")).open("x",buffering=1) as out:
    for size,threads in itertools.product((64,4096),(1,4)):
        for pair in range(4):
            seed=91111+17*pair
            for timed in (False,True):
                start=(off*2+pair+int(timed))%len(arms)
                order=arms[start:]+arms[:start]
                if (off+pair+int(timed))%2: order=order[::-1]
                for pos,arm in enumerate(order):
                    with tempfile.TemporaryDirectory(dir=p) as d:
                        args=[str(files[arm]),d+"/db","8","4096","4096",str(size),str(threads),"1",
                              str(16384//threads),str(seed),str(timed).lower()]
                        env=dict(os.environ,BYTE_PUT="bulk",PANEL_FINAL_ONLY="1",PANEL_READ_PERCENT="0",PANEL_ROTATION_BYTES=str(2**40))
                        res=subprocess.run(args,env=env,capture_output=True,text=True)
                        row=dict(host=host,position=pos,arm=arm,elf=sha[arm],cpu=cpus,pair=pair,size=size,
                                 threads=threads,timed=timed,seed=seed,returncode=res.returncode)
                        if res.returncode:row["error"]=res.stderr
                        else:row["metrics"]=m={k:int(v) for k,v in (line.split("\t") for line in res.stdout.splitlines())}
                        print(json.dumps(row,separators=(",",":")),file=out)
                        if res.returncode:raise RuntimeError(res.stderr)
                        assert m["operations"]==16384 and m["verified_live"]==m["verified_live_reopen"]==4096
