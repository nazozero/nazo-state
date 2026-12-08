"""Native A/X/B experiment. Run at the repository root with Python 3 on Linux.
Usage: python research/.../snapshot_rank.py OUTPUT.csv
The baseline is the checked-out production sources. Cargo builds isolated copies.
"""
import csv
import hashlib
import itertools
import math
import os
from pathlib import Path
import shutil
from statistics import median
import subprocess
import sys
import tempfile

OLD = """            let mut guards = tables.iter_mut().enumerate();
            let mut slot_for = [0u8; DIRECT_SHARDS];
            for (group, mut bits) in required.into_iter().enumerate() {
                while bits != 0 {
                    let shard = group * 64 + bits.trailing_zeros() as usize;
                    bits &= bits - 1;
                    let (slot, guard) = guards.next().unwrap();
                    *guard = Some(self.shards[shard].table.read());
                    slot_for[shard] = slot as u8;
                }
            }
            for (slot, &hash) in slots.iter_mut().zip(hashes) {
                *slot = slot_for[self.shard_id(hash)];
            }
"""
NEW = """            let mut guards = tables.iter_mut();
            let mut bases = [0u8; DIRECT_SHARDS / 64];
            let mut acquired = 0u8;
            for (group, mut bits) in required.into_iter().enumerate() {
                bases[group] = acquired;
                while bits != 0 {
                    let shard = group * 64 + bits.trailing_zeros() as usize;
                    bits &= bits - 1;
                    *guards.next().unwrap() = Some(self.shards[shard].table.read());
                    acquired += 1;
                }
            }
            for (slot, &hash) in slots.iter_mut().zip(hashes) {
                let shard = self.shard_id(hash);
                let group = shard / 64;
                let below = (1u64 << (shard % 64)) - 1;
                *slot = bases[group] + (required[group] & below).count_ones() as u8;
            }
"""

def build(root, directory, candidate):
    for path in ["src", "crates", "examples", "tests"]:
        shutil.copytree(root / path, directory / path)
    for path in ["README.md", "Cargo.toml", "Cargo.lock", "rust-toolchain.toml"]:
        shutil.copyfile(root / path, directory / path)
    archive = Path("research/full-path-after-138/memory.rs")
    (directory / archive.parent).mkdir(parents=True)
    shutil.copyfile(root / archive, directory / archive)
    subprocess.run([sys.executable, root / "research/full-path-after-141/read_consumer.py", directory], check=True)
    consumer = directory / "examples/shared_reads.rs"
    code = consumer.read_text()
    original = ".map(|v| u64::from_le_bytes(v.unwrap().try_into().unwrap()))"
    checked = ".zip(keys).map(|(v,k)| { let value = v.unwrap(); assert_eq!(k.as_slice(),value); u64::from_le_bytes(value.try_into().unwrap()) })"
    assert code.count(original) == 1
    consumer.write_text(code.replace(original, checked))
    if candidate:
        file = directory / "src/byte_memory/mod.rs"
        source = file.read_text()
        assert source.count(OLD) == 1
        file.write_text(source.replace(OLD, NEW))
    target = directory / "target"
    subprocess.run(["cargo", "build", "--release", "--locked", "--example", "shared_reads"], cwd=directory,
                   env=dict(os.environ,CARGO_TARGET_DIR=str(target)),check=True)
    exe = target / "release/examples/shared_reads"
    print("binary",candidate,hashlib.sha256(exe.read_bytes()).hexdigest(), flush=True)
    return exe

def main():
    root = Path.cwd()
    cpu = min(os.sched_getaffinity(0))
    output = Path(sys.argv[1])
    with tempfile.TemporaryDirectory() as scratch:
        scratch = Path(scratch)
        a = build(root,scratch / "base",False)
        b = build(root,scratch / "candidate",True)
        arms = {"A": a, "X": a, "B": b}
        ratios = {}
        with output.open("w",buffering=1) as handle:
            writer = csv.writer(handle)
            writer.writerow(["round","arm","shards","keys","width","mode","calls","wall_ns","cpu_ns","p99_ns","checksum"])
            panels = [(256,1048576,8,"batch",120000),(256,1048576,3,"batch",120000),
                      (256,8192,16,"batch",180000),(64,8192,8,"batch-ttl",180000),
                      (512,8192,8,"batch",180000)]
            for iteration,order in enumerate(itertools.permutations(arms)):
                for shards,keys,width,mode,calls in panels:
                    measurements = {}
                    for arm in order:
                        proc = subprocess.run(["taskset","-c",str(cpu),arms[arm],mode,str(calls)],
                                               env=dict(os.environ,SHARDS=str(shards),ROWS=str(keys),WIDTH=str(width)),
                                               check=True,capture_output=True,text=True)
                        kind,n,wall,cost,p99,checksum = proc.stdout.strip().split(",")
                        assert (mode,calls) == (kind,int(n))
                        writer.writerow([iteration,arm,shards,keys,width,mode,calls,wall,cost,p99,checksum])
                        measurements[arm] = [int(x) for x in (wall,cost,p99,checksum)]
                    assert len({v[3] for v in measurements.values()}) == 1
                    ratios.setdefault((shards,keys,width,mode), []).append([
                        measurements["B"][i]/math.sqrt(measurements["A"][i]*measurements["X"][i]) for i in range(3)])
        for shape, windows in ratios.items():
            print("RANK",shape,"wall,cpu,p99",*[round(median(xs),4) for xs in zip(*windows)],flush=True)
if __name__ == "__main__":
    main()
