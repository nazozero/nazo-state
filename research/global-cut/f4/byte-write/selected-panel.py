"""Targeted acceptance for the one selected source: native strong ACK and maintenance under writes."""
from pathlib import Path
import hashlib,itertools,json,os,subprocess,sys,tempfile
p=Path(__file__).resolve().parent
host=sys.argv[1]; off=("0js","78t","bad").index(host)
cpus=sorted(os.sched_getaffinity(0))[:5];os.sched_setaffinity(0,cpus)
for name,arms,keys,rounds,steps,reads in [
    ("strong",("fixed-sync","sync-original-elf","sync-kevy"),1024,1,512,0),
    ("maintenance",("fixed-maintain","base-maintain"),4096,4,512,80)]:
    with (p/(name+"-"+host+".jsonl")).open("x",buffering=1) as out:
        for pair in range(3):
            for timed in (False,True):
                offset=(off+pair+int(timed))%len(arms)
                order=arms[offset:]+arms[:offset]
                if (off+pair)%2: order=order[::-1]
                for pos,arm in enumerate(order):
                    with tempfile.TemporaryDirectory(dir=p) as temp:
                        seed=120751+pair*31
                        args=[str(p/arm),temp+"/db","8",str(keys),str(keys),"4096","4",str(rounds),str(steps),str(seed),str(timed).lower()]
                        env=dict(os.environ,BYTE_PUT="bulk",PANEL_READ_PERCENT=str(reads),PANEL_ROTATION_BYTES=str(2**40))
                        if name=="strong":env["PANEL_FINAL_ONLY"]="1"
                        v=subprocess.run(args,env=env,text=True,capture_output=True)
                        row=dict(host=host,work=name,arm=arm,elf=hashlib.sha256((p/arm).read_bytes()).hexdigest(),seed=seed,
                                 cpu=cpus,pair=pair,timed=timed,position=pos,returncode=v.returncode)
                        if v.returncode:row["error"]=v.stderr
                        else:row["metrics"]=m={k:int(t) for k,t in (line.split("\t") for line in v.stdout.splitlines())}
                        print(json.dumps(row,separators=(",",":")),file=out)
                        if v.returncode:raise RuntimeError(v.stderr)
                        assert m["operations"]==rounds*steps*4 and m["verified_live"]==m["verified_live_reopen"]==keys
