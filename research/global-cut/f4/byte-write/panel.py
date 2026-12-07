"""One ELF for both codec arms. Use the frozen #105-based production and Kevy ELF controls."""
import hashlib, json, os, pathlib, subprocess, sys, tempfile

root = pathlib.Path(__file__).resolve().parent
host = sys.argv[1]
offset = ["0js", "78t", "bad"].index(host)
cpus = sorted(os.sched_getaffinity(0))[:5]
os.sched_setaffinity(0, cpus)
ref = pathlib.Path(os.environ.get("F4_REFERENCE", "/tmp/nazo-f4-final-02"))
arms = {"generic": root/"codec", "bulk": root/"codec", "original": ref/"prodwrite", "kevy": ref/"aof_fence"}
ident = {arm: hashlib.sha256(path.read_bytes()).hexdigest() for arm, path in arms.items()}
orders = [("generic","bulk","kevy","original"), ("bulk","original","generic","kevy"),
          ("original","kevy","bulk","generic"), ("kevy","generic","original","bulk")]
with (root / (host+".jsonl")).open("x", buffering=1) as out:
    for size in (64,4096):
        for threads in (1,4):
            for pair in range(4):
                for timed in (False,True):
                    for arm in orders[(pair+offset+int(timed))%4]:
                        seed = 91111 + 17*pair
                        with tempfile.TemporaryDirectory(dir=root) as work:
                            args = [str(arms[arm]),work+"/db","8","4096","4096",str(size),str(threads),"1",
                                    str(16384//threads),str(seed),str(timed).lower()]
                            env = dict(os.environ,BYTE_PUT=arm,PANEL_FINAL_ONLY="1",PANEL_READ_PERCENT="0",
                                       PANEL_ROTATION_BYTES=str(2**40))
                            run = subprocess.run(args,env=env,text=True,capture_output=True)
                            row = dict(arm=arm,elf=ident[arm],host=host,cpu=cpus,pair=pair,size=size,
                                       threads=threads,timed=timed,seed=seed,returncode=run.returncode)
                            if run.returncode:
                                row["error"] = run.stderr
                            else:
                                row["metrics"] = m = {k:int(v) for k,v in (x.split("\t") for x in run.stdout.splitlines())}
                            print(json.dumps(row,separators=(",",":")),file=out)
                            if run.returncode:
                                raise RuntimeError(run.stderr)
                            assert m["operations"] == 16384 and m["verified_live"] == m["verified_live_reopen"] == 4096
