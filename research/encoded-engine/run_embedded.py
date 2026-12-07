"""Run interleaved fresh baseline/candidate processes. Requires pinned cargo/rustc on PATH."""
import argparse
import csv
import hashlib
import json
import os
from pathlib import Path
import resource
import subprocess
import tempfile

p = argparse.ArgumentParser()
p.add_argument("baseline", type=Path)
p.add_argument("candidate", type=Path)
p.add_argument("output", type=Path)
p.add_argument("--projection", action="store_true", help="include the projected field reader in the record workload")
p.add_argument("--same-api", action="store_true", help="both arms expose the encoded API")
p.add_argument("--modes", nargs="+", choices=["typed", "tx2", "record", "raw8", "raw64", "mixed", "ttl", "large"])
p.add_argument("--rounds", type=int, default=6)
args = p.parse_args()
here = Path(__file__).resolve().parent
with tempfile.TemporaryDirectory(dir=os.environ.get("NAZO_BENCH_WORK")) as temp:
    work = Path(temp)
    bins = {}
    for label, root in [("baseline", args.baseline), ("candidate", args.candidate)]:
        project = work / label
        (project / "src").mkdir(parents=True)
        root = root.resolve()
        (project/"src/main.rs").write_bytes((here/"embedded.rs").read_bytes())
        (project/"Cargo.lock").write_bytes((root/"Cargo.lock").read_bytes())
        (project/"Cargo.toml").write_text(f'''[package]
name="encoded-bench"
version="0.0.0"
edition="2024"
[workspace]
[dependencies]
nazo-state={{path="{root}"}}
[profile.release]
lto="thin"
codegen-units=1
[lints.rust]
unexpected_cfgs={{level="warn",check-cfg=['cfg(baseline)','cfg(projection_bench)']}}
''')
        command = ["cargo","rustc","--offline","--release","--"]
        if label == "baseline" and not args.same_api:
            command.extend(["--cfg","baseline"])
        if args.projection:
            command.extend(["--cfg","projection_bench"])
        subprocess.run(command,cwd=project,check=True)
        bins[label] = project/"target/release/encoded-bench"
    metadata = {
        "rustc": subprocess.check_output(["rustc","-Vv"],text=True),
        "affinity": sorted(os.sched_getaffinity(0)),
        "same_api": args.same_api,
        "projection": args.projection,
        "binaries": {key:hashlib.sha256(path.read_bytes()).hexdigest() for key,path in bins.items()},
        "source": {label:subprocess.check_output(["git","rev-parse","HEAD"],cwd=path,text=True).strip() for label,path in [("baseline",args.baseline),("candidate",args.candidate)]},
        "benchmark_sha256": hashlib.sha256((here/"embedded.rs").read_bytes()).hexdigest(),
    }
    assert len(set(metadata["binaries"].values()))==2
    args.output.with_suffix(".json").write_text(json.dumps(metadata,indent=2)+"\n")
    with args.output.open("w") as dest:
        writer = csv.writer(dest, lineterminator="\n")
        writer.writerow(["round","engine","mode","phase","ops","wall_ns","pss_kib","sample_p95_ns","sample_p99_ns","sample_p999_ns","phase_thread_cpu_ns","timed_samples","whole_process_cpu_s"])
        for r in range(args.rounds):
            for mode,n in [("typed",1048576),("tx2",524288),("record",65536),("raw8",1048576),("raw64",131072),("mixed",131072),("ttl",65536),("large",256)]:
                if args.modes and mode not in args.modes:
                    continue
                for label in (["baseline","candidate"] if r%2==0 else ["candidate","baseline"]):
                    start=resource.getrusage(resource.RUSAGE_CHILDREN)
                    result=subprocess.check_output([str(bins[label]),mode,str(n)],text=True)
                    end=resource.getrusage(resource.RUSAGE_CHILDREN)
                    cpu=end.ru_utime-start.ru_utime+end.ru_stime-start.ru_stime
                    for row in csv.reader(result.splitlines()):
                        writer.writerow([r+1,label,mode,*row,round(cpu,6)])
                    dest.flush()
