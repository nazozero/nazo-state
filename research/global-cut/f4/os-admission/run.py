"""Run on Linux or against a local Docker container. Uses one private directory per trial."""
import argparse,csv,hashlib,itertools,json,random,shlex,statistics,subprocess
from pathlib import Path

def main():
    p=argparse.ArgumentParser()
    p.add_argument("--container")
    p.add_argument("--binary",required=True)
    p.add_argument("--scratch",required=True)
    p.add_argument("--out",type=Path,required=True)
    p.add_argument("--rounds",type=int,default=3)
    args=p.parse_args()
    docker=["docker","exec",args.container] if args.container else []
    def run(*words,check=True):
        return subprocess.run(docker+list(words),text=True,capture_output=True,check=check,timeout=90)
    args.out.mkdir(parents=True,exist_ok=True)
    def call(arm,path,cmd,w,b,steps,read):
        return run(args.binary,arm,path,cmd,str(w),str(b),str(steps),str(read))
    def temp():
        return run("mktemp","-d",args.scratch.rstrip("/")+"/os-test-XXXXXXXX").stdout.strip()
    def clean(path):
        assert path.startswith(args.scratch.rstrip("/")+"/os-test-")
        run("rm","-rf","--",path)
    arms=["drain","whole","written","direct","stage","kevy"]
    cells=[(1,64,0),(4,64,0),(4,4096,0),(4,64,80)]
    jobs=[(round,c) for round in range(args.rounds) for c in cells]
    rng=random.Random(106012)
    raw=[]
    with (args.out/"rounds.jsonl").open("x",encoding="utf8") as f:
        for rep,(w,size,read) in jobs:
            order=arms.copy();rng.shuffle(order)
            for arm in order:
                path=temp()
                try:
                    steps=32768//w
                    data=call(arm,path,"run",w,size,steps,read).stdout.split()
                    call(arm,path,"verify",w,size,steps,read)
                    row=dict(arm=arm,rep=rep,w=w,size=size,read=read,**dict(zip(["ops","ops_ns","fenced_ns","fence_ns","p99_ns","p999_ns","syscw","write_bytes","read_percent"],map(int,data),strict=True)))
                    raw.append(row);print(json.dumps(row),file=f,flush=True)
                finally:clean(path)
    with (args.out/"medians.csv").open("w",newline="") as f:
        out=csv.writer(f);out.writerow(["writers","bytes","read_percent","arm","ops_per_s_fenced","ops_per_s_before_barrier","fence_ms","p99_us","p999_us","syscw","kernel_write_MiB"])
        for w,size,read in cells:
            for arm in arms:
                r=[x for x in raw if (x["w"],x["size"],x["read"],x["arm"])==(w,size,read,arm)]
                def med(fn):return round(statistics.median(map(fn,r)),3)
                out.writerow([w,size,read,arm,med(lambda v:v["ops"]*1e9/v["fenced_ns"]),med(lambda v:v["ops"]*1e9/v["ops_ns"]),med(lambda v:v["fence_ns"]/1e6),med(lambda v:v["p99_ns"]/1e3),med(lambda v:v["p999_ns"]/1e3),med(lambda v:v["syscw"]),med(lambda v:v["write_bytes"]/2**20)])
    with (args.out/"kill.jsonl").open("x") as f:
        for arm,size in itertools.product(arms,(64,4096)):
            path=temp()
            try:
                data=path+"/live";ready=path+"/returned"
                cmd=[args.binary,arm,data,"kill","4",str(size),"2048","0"]
                script=shlex.join(cmd)+' > "$1" & p=$!; for i in $(seq 1 2000); do if grep -q "^ACK$" "$1"; then break; fi; kill -0 "$p" || exit 1; sleep .005; done; grep -qx ACK "$1" || exit 2; kill -9 "$p"; wait "$p"; test $? -eq 137'
                run("sh","-c",script,"kill-test",ready)
                call(arm,data,"verify",4,size,2048,0)
                print(json.dumps(dict(arm=arm,size=size,updates=8192,verified_latest_keys=256,deleted_absent=True,returned_before_final_barrier=True)),file=f,flush=True)
            finally:clean(path)
    identity=run("sha256sum",args.binary).stdout.strip()
    info=run("sh","-c","uname -a; rustc -Vv; nproc; cat /sys/fs/cgroup/cpu.max; df -T \"$1\" | tail -1; lscpu | grep 'Model name'","env",args.scratch).stdout
    (args.out/"environment.txt").write_text(identity+"\n"+info)

if __name__=="__main__":main()
