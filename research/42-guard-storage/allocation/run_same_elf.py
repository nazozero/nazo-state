"""Compare glibc with one per-worker slot in the identical, traced public baseline ELF."""
import argparse
import fcntl
import hashlib
import json
import os
from pathlib import Path
import resource
import statistics
import subprocess
import tempfile

here = Path(__file__).resolve().parent
p = argparse.ArgumentParser()
p.add_argument("baseline_elf", type=Path)
p.add_argument("trace", type=Path)
p.add_argument("output", type=Path)
args = p.parse_args()
baseline = args.baseline_elf.resolve()
trace = json.loads(args.trace.read_text())["base"]
assert hashlib.sha256(baseline.read_bytes()).hexdigest() == trace["elf_sha256"]
sites = {s["pc"] for r in trace["runs"] for s in r["sites"]
         if s["count"] == r["tx_including_warmup"] and "transact" in str(s.get("inline_chain", ""))}
assert len(sites) == 1
# The tracer stores the last byte of the call instruction for DWARF lookup.
pc = hex(int(sites.pop(), 16) + 1)
out = {"baseline_sha256": trace["elf_sha256"], "return_pc": pc, "runs": []}
with tempfile.TemporaryDirectory() as td, open("/tmp/nazo-state-round5-timing.lock", "a") as lock:
    root = Path(td)
    lib, report = root / "slot.so", root / "receipt"
    fcntl.flock(lock, fcntl.LOCK_EX)
    subprocess.run(["cc", "-O2", "-fPIC", "-shared", str(here / "same_elf_slot.c"),
                    "-ldl", "-pthread", "-o", str(lib)], check=True)
    out["interposer_sha256"] = hashlib.sha256(lib.read_bytes()).hexdigest()
    for r in range(5):
        for workers in ((1, 4) if r % 2 == 0 else (4, 1)):
            for mode in (("system", "slot") if (r + (workers == 4)) % 2 == 0 else ("slot", "system")):
                cmd = [str(baseline), "--engine", "nazo", "--workload", "tx2", "--mode", "memory",
                       "--pass", "throughput", "--threads", str(workers), "--shards", "256", "--keys", "65536",
                       "--payload", "64", "--seconds", "1.5", "--warmup", "0.25", "--seed", str(42 + 17*r),
                       "--pipeline", "1", "--directory", str(root / "data")]
                env = {**os.environ, "LD_PRELOAD": str(lib), "NAZO_SLOT_MODE": mode,
                       "NAZO_GUARD_RETURN_PC": pc, "NAZO_SLOT_RECEIPT": str(report)}
                before = resource.getrusage(resource.RUSAGE_CHILDREN)
                cpus = {0} if workers == 1 else {0, 1, 2, 3}
                result = subprocess.run(cmd, env=env, preexec_fn=lambda: os.sched_setaffinity(0, cpus),
                    capture_output=True, check=True, timeout=30)
                after = resource.getrusage(resource.RUSAGE_CHILDREN)
                data = json.loads(result.stdout)["result"]
                ops = sum(data[k]["transactions"] for k in ("measurement", "warmup"))
                alloc, freed = map(int, report.read_text().split())
                assert ops == alloc == freed and data["oracle"]["passed"]
                m = data["measurement"]
                out["runs"].append(dict(round=r, workers=workers, mode=mode, target_calls=ops,
                    alloc=alloc, freed=freed, oracle=data["oracle"], measured_transactions=m["transactions"],
                    ops_s=m["operations_per_second"], cpu_ns_op=m["total_cpu_ns_per_operation"],
                    voluntary_switches=after.ru_nvcsw-before.ru_nvcsw,
                    involuntary_switches=after.ru_nivcsw-before.ru_nivcsw))
                args.output.write_text(json.dumps(out, indent=2) + "\n")
for workers in (1, 4):
    for metric in ("ops_s", "cpu_ns_op"):
        vals = {(v["round"], v["mode"]): v[metric] for v in out["runs"] if v["workers"] == workers}
        ratios = [vals[r, "slot"] / vals[r, "system"] for r in range(5)]
        print(workers, metric, statistics.median(ratios), ratios)
