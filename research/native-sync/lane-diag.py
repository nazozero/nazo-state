#!/usr/bin/env python3
"""Measure q, L and O separately from the regular four-lane screen."""
import fcntl
import hashlib
import json
import os
from pathlib import Path
import subprocess

root = Path(__file__).resolve().parent
crate = root / "partitioned/research/parallel-batched"
main = crate / "main.rs"
target = root / "lane-diag-target"
binary = target / "release/parallel-batched-bench"
output = root / "lane-diag"
probe = root / "probe.so"
marker = '''
fn lane_diag_marker() -> Option<unsafe extern "C" fn(libc::c_int)> {
    let ptr = unsafe { libc::dlsym(libc::RTLD_DEFAULT, c"native_cnext_probe".as_ptr()) };
    if ptr.is_null() {
        None
    } else {
        Some(unsafe { std::mem::transmute::<*mut libc::c_void, unsafe extern "C" fn(libc::c_int)>(ptr) })
    }
}

'''


def sha(path):
    with path.open("rb") as f:
        return hashlib.file_digest(f, "sha256").hexdigest()


def build():
    original = main.read_bytes()
    code = original.decode()
    pairs=[
        ("fn main() {", marker+"fn main() {"),
        ("        let cpu_start = cpu_ns(libc::CLOCK_PROCESS_CPUTIME_ID);",
         "        let marker = lane_diag_marker();\n        if let Some(marker) = marker { unsafe { marker(1) }; }\n        let cpu_start = cpu_ns(libc::CLOCK_PROCESS_CPUTIME_ID);"),
        ("        let cpu_end = cpu_ns(libc::CLOCK_PROCESS_CPUTIME_ID);",
         "        let cpu_end = cpu_ns(libc::CLOCK_PROCESS_CPUTIME_ID);\n        if let Some(marker) = marker { unsafe { marker(0) }; }"),
    ]
    for a,b in pairs:
        assert code.count(a)==1
        code=code.replace(a,b)
    main.write_bytes(code.encode())
    try:
        subprocess.run(["cargo","+1.100.0","build","--locked","--offline","--release","--features","parallel",
                        "--manifest-path",str(crate/"Cargo.toml"),"--target-dir",str(target)],check=True)
        return sha(main)
    finally:
        main.write_bytes(original)


def main_entry():
    assert (root/"lane-screen/summary.json").is_file()
    output.mkdir()
    with Path("/tmp/nazo-state-round5-timing.lock").open("a") as gate:
        fcntl.flock(gate,fcntl.LOCK_EX)
        source_hash=build()
        elf=sha(binary)
        receipt=dict(diag_harness_sha256=source_hash,elf_sha256=elf,probe_sha256=sha(probe),rounds=[])
        for rep in range(3):
            order=("nazo","nazo_parallel") if rep%2==0 else ("nazo_parallel","nazo")
            for mode in order:
                path=output/f"r{rep}-{mode}"
                path.mkdir()
                result=subprocess.run(
                    ["taskset","-c","182,184,186,188,183",str(binary),"--engine",mode,"--threads","4",
                     "--work","changing_write","--pass","throughput","--operations","1024","--payload","4096",
                     "--keys","512","--seed",str(0x726DD600+rep),"--shards","256",
                     "--directory",str(path/"db"),"--stop-mode","fixed","--cpus","182,184,186,188"],
                    env=dict(os.environ,LD_PRELOAD=str(probe)),capture_output=True,text=True,timeout=120,check=True)
                a=path/"stdout"
                b=path/"stderr"
                a.write_text(result.stdout)
                b.write_text(result.stderr)
                m=json.loads(result.stdout)
                line,=[ln for ln in result.stderr.splitlines() if ln.startswith("CNEXT_COUNTS ")]
                d=json.loads(line.split(" ",1)[1])
                assert not d["errors"] and not d["fd_overflow"]
                assert m["oracle"]["clean_reopen"] and m["operations"]==4096 and sha(binary)==elf
                n,w=m["operations"],m["cpu_window_wall_ns"]
                receipt["rounds"].append(dict(mode=mode,rep=rep,ops=n,wall_ns=w,counts=d,
                    sync_per_op=d["sync"]/n,sync_mean_us=d["sync_ns_sum"]/d["sync"]/1000,
                    sync_mean_inflight=d["sync_ns_sum"]/w,raw_sha256=sha(a),stderr_sha256=sha(b)))
        (output/"receipt.json").write_text(json.dumps(receipt,indent=2)+"\n")


if __name__=="__main__":
    main_entry()
