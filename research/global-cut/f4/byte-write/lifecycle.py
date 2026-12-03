"""Real native read, ownership transfer and heterogeneous mixed controls on the selected core."""
import os,itertools,hashlib,json,pathlib,subprocess,sys,tempfile
p=pathlib.Path(__file__).resolve().parent
host=sys.argv[1];off=("0js","78t","bad").index(host)
cpus=[];seen=set()
for c in sorted(os.sched_getaffinity(0)):
    topo=pathlib.Path(f"/sys/devices/system/cpu/cpu{c}/topology")
    core=tuple((topo/v).read_text().strip() for v in ("physical_package_id","core_id"))
    if core not in seen:seen.add(core);cpus.append(c)
assert len(cpus)>=4
pin=",".join(map(str,cpus[:4]))
bins={"selected":p/"selected-memory","baseline":p/"memory-panel","kevy":p/"selected-memory"}
ident={a:hashlib.sha256(b.read_bytes()).hexdigest() for a,b in bins.items()}
with (p/(host+".jsonl")).open("x",buffering=1) as out:
    for shape,work,keys,ops in [("bytes4k","read",4096,65536),("record","take",65536,16384),("mixed","mixed80",4096,65536)]:
        for pair in range(3):
            for timed in (False,True):
                arms=tuple(bins)
                offset=(pair+off+int(timed))%3
                order=arms[offset:]+arms[:offset]
                if (off+pair)%2:order=order[::-1]
                for arm in order:
                    with tempfile.TemporaryDirectory(dir=p) as temp:
                        count=ops//2 if timed and work!="take" else ops
                        args=["taskset","-c",pin,str(bins[arm]),"kevy" if arm=="kevy" else "nazo","memory",
                              "latency" if timed else "throughput",shape,work,"4",str(keys),str(count),"8",
                              str(976813+65537*pair),temp+"/db",pin+","+str(cpus[0])]
                        v=subprocess.run(args,text=True,capture_output=True)
                        row=dict(host=host,pair=pair,arm=arm,shape=shape,work=work,timed=timed,pin=pin,
                                 elf=ident[arm],args=args[5:14],returncode=v.returncode)
                        if v.returncode:row["error"]=v.stderr
                        else:row["metrics"]=m=json.loads(v.stdout)
                        print(json.dumps(row,separators=(",",":")),file=out)
                        if v.returncode:raise RuntimeError(v.stderr)
                        assert m["verified_keys"]==keys and m["ops"]==count*4
