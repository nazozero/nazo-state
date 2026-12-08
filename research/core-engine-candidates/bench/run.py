"""Run process-per-workload, with six balanced implementation orders."""
import argparse
import csv
from pathlib import Path
import subprocess
import tempfile

p=argparse.ArgumentParser()
p.add_argument("--bin-dir",type=Path,required=True)
p.add_argument("--directory",type=Path,required=True,help="filesystem for isolated journals")
p.add_argument("--csv",type=Path,required=True)
p.add_argument("--rounds",type=int,default=6)
p.add_argument("--cpus",help="optional Linux taskset list")
p.add_argument("--cases",nargs="+",default="million hot private transaction nx large write sync ttl checkpoint checkpoint32m".split())
p.add_argument("--engines",nargs="+",default=["base","radix","pages","packed"])
args=p.parse_args()
if "transaction" in args.cases and "transaction-fixed" not in args.cases:
    args.cases.insert(args.cases.index("transaction")+1,"transaction-fixed")
orders=[("base","radix","pages"),("radix","pages","base"),("pages","base","radix"),
        ("pages","radix","base"),("base","pages","radix"),("radix","base","pages")]
if args.engines!=["base","radix","pages"]:
    engines=args.engines
    orders=[tuple(seq[k:]+seq[:k]) for seq in (engines, list(reversed(engines))) for k in range(len(engines))]
args.directory.mkdir(parents=True,exist_ok=True)
with args.csv.open("w", newline="") as out:
    writer=csv.writer(out)
    writer.writerow("round order engine case operations wall_ns cpu_ns samples p50_ns p99_ns max_ns pss_kib disk_bytes allocated_bytes inside_checkpoint".split())
    for round_id in range(args.rounds):
        for case in args.cases:
            for order,engine in enumerate(orders[round_id%len(orders)]):
                with tempfile.TemporaryDirectory(dir=args.directory) as directory:
                    cmd=[str((args.bin_dir/engine).resolve()),case,directory]
                    if args.cpus:
                        cmd=["taskset","-c",args.cpus]+cmd
                    result=subprocess.run(cmd,text=True,capture_output=True)
                    if result.returncode:
                        raise RuntimeError(f"{engine}/{case} exited {result.returncode}: {result.stderr}")
                    files=[path.stat() for path in Path(directory).rglob("*") if path.is_file()]
                    logical=sum(file.st_size for file in files)
                    physical=sum(file.st_blocks*512 for file in files)
                    overlap=result.stderr.split("overlap=")[-1].strip() if case.startswith("checkpoint") else ""
                    for fields in csv.reader(result.stdout.splitlines()):
                        if fields[0].startswith("checkpoint") and fields[0].endswith(("-only-wall","-foreground-write")):
                            fields[3]=""  # overlapping threads only have a meaningful combined CPU.
                        if int(fields[4])==0:
                            fields[5:8]=["","",""]
                        writer.writerow([round_id+1,order+1,engine]+fields+[logical,physical,overlap])
                out.flush()
