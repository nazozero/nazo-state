"""Use the original #85 driver to bridge to its rejected candidate and static control."""
import argparse
import importlib.util
import itertools
import json
import os
from pathlib import Path
from route_panel import digest, quantiles

p = argparse.ArgumentParser()
p.add_argument("tools", type=Path)
p.add_argument("bin", type=Path)
p.add_argument("output", type=Path)
p.add_argument("candidate")
a = p.parse_args()
spec = importlib.util.spec_from_file_location("f_panel", a.tools/"panel.py")
panel = importlib.util.module_from_spec(spec)
spec.loader.exec_module(panel)
orders = list(itertools.permutations([("f85", "dynamic"), (a.candidate, "dynamic"), (a.candidate, "static")]))
jobs = []
for op, arity in itertools.product(("delete", "replace"), (2, 64)):
    for rep, order in enumerate(orders):
        for observer in ("throughput","latency"):
            for arm, api in order:
                exe = a.bin / (arm + "-common")
                jobs.append(dict(id=f"{op}-{arity}-{rep}-{observer}-{arm}-{api}",observer=observer,
                                 work=131072,arity=arity, command=["taskset","-c","10",str(exe),
                                 op,str(arity),"131072",observer,api]))
a.output.mkdir()
plan = {"jobs":jobs,"elfs":{arm:digest(a.bin/(arm+"-common")) for arm in ("f85",a.candidate)},
        "driver":digest(a.tools/"native.rs"),"executor":digest(Path(__file__)), "worker":10,"observer":14}
(a.output/"plan.json").write_text(json.dumps(plan,separators=(",",":"))+"\n")
os.sched_setaffinity(0, {14})
with (a.output/"rounds.jsonl").open("x") as log:
    for job in jobs:
        r = panel.child(job)
        bins, mem = r.pop("bins"), r.pop("memory_samples")
        if bins:
            r["tail_ns"] = quantiles(bins,r["n"])
        if mem:
            r["rss_pss_kib"] = list(map(max,zip(*mem)))
        print(json.dumps({"id":job["id"],**r},separators=(",",":")),file=log,flush=True)
