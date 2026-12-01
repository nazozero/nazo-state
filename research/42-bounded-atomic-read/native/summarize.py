"""Emit per-method medians and medians of round-paired CPU ratios as Markdown."""
import collections
import json
from pathlib import Path
import statistics
import sys

root = Path(sys.argv[1])
def records(name):
    return [json.loads(line) for line in (root / name).read_text().splitlines()]

def key(r):
    return r["n"], r["u"], r["shards"], r["method"]

alloc = {key(r): r for r in records("allocation.jsonl")}
rows = collections.defaultdict(list)
for r in records("timing.jsonl"):
    rows[key(r)].append(r)

p10_present = any(k[3] == "static_p10" for k in rows)
print("| Inputs | Distinct | Configured shards | API | CPU ns/op | Mops/s | P95 ns | P99 ns | P99.9 ns | Alloc calls/op | Alloc B/op | CPU / paired transaction |" + (" CPU / paired P10 |" if p10_present else ""))
print("|---:|---:|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|" + ("---:|" if p10_present else ""))
for k, runs in sorted(rows.items()):
    n, u, sh, api = k
    txn = {r['round']:r for r in rows[n,u,sh,"transaction"]}
    def median(fn):
        return statistics.median(fn(r) for r in runs)
    def cpu(r):
        return r['thread_cpu_ns'] / r['iterations']
    a=alloc[k]
    p10 = {r["round"]:r for r in rows[n,u,sh,"static_p10"]} if p10_present else {}
    print(f"| {n} | {u} | {sh} | {api} | {median(cpu):.2f} | {median(lambda r:r['iterations']*1e3/r['wall_ns']):.3f} | {median(lambda r:r['p95_ns']):g} | {median(lambda r:r['p99_ns']):g} | {median(lambda r:r['p999_ns']):g} | {a['alloc_calls']/a['iterations']:g} | {a['alloc_bytes']/a['iterations']:g} | {median(lambda r:cpu(r)/cpu(txn[r['round']])):.3f} |" + (f" {median(lambda r:cpu(r)/cpu(p10[r['round']])):.3f} |" if p10_present else ""))
