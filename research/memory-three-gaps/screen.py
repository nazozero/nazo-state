from pathlib import Path
import sys,os,subprocess,json
p=Path(__file__).resolve().parent
host=sys.argv[1]; idx=["0js","78t","bad"].index(host)
pin=json.loads((Path("/tmp/nazo-memory-check-v2")/f"{host}.jsonl").read_text().splitlines()[0])["pin"].split(",")
assert "avx2" in Path("/proc/cpuinfo").read_text()
with (p/f"{host}-screen.jsonl").open("x",buffering=1) as out:
    for rnd in range(4):
        for k,(work,callers,shards) in enumerate([("read",1,8),("read",4,256),("take",4,8),("read",4,8)]):
            # Compare against both official builds when changing ISA; both for each allocator.
            arms=[(b,"sys","nazo") for b in ("ref","hot","value","v3")]+[(b,"sys","kevy") for b in ("ref","v3")]
            arms += [("ref",a,e) for a in (("tc","jem") if work=="take" else ("tc",)) for e in ("nazo","kevy")]
            i=(rnd//2+idx+k)%len(arms)
            order=arms[i:]+arms[:i]
            if (rnd+idx+k)%2:order.reverse()
            cpus=",".join(pin[:callers])
            for b,a,e in order:
                env=os.environ.copy();env.pop("LD_PRELOAD",None)
                if a=="tc":env["LD_PRELOAD"]=str(p/"libtc.so")
                if a=="jem":env["LD_PRELOAD"]="/lib/x86_64-linux-gnu/libjemalloc.so.2"
                cmd=["taskset","-c",cpus,p/(b+".elf"),e,work,str(shards),str(653201+rnd*65537),cpus]
                v=subprocess.run(cmd,capture_output=True,text=True,env=env)
                row=dict(host=host,r=rnd,b=b,a=a,e=e,work=work,callers=callers,shards=shards,rc=v.returncode)
                if v.returncode==0:row["m"]=json.loads(v.stdout)
                else:row["error"]=v.stderr
                print(json.dumps(row,separators=(",",":")),file=out)
                assert v.returncode==0 and row["m"]["ops"]==(65536 if work=="take" else callers*524288)
