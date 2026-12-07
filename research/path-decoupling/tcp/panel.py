"""Matched fresh-process TCP comparisons with the existing #133 reply oracle."""
import argparse
import hashlib
import importlib.util
import json
import os
import platform
from pathlib import Path

parser = argparse.ArgumentParser()
parser.add_argument("--harness", type=Path, required=True)
parser.add_argument("--output", type=Path, required=True)
parser.add_argument("--baseline", type=Path, required=True)
parser.add_argument("--candidate", type=Path, required=True)
parser.add_argument("--rounds", type=int, default=6)
args = parser.parse_args()
out = args.output.resolve()
out.mkdir(exist_ok=True, parents=True)
raw = out / "raw.jsonl"
if raw.exists():
    raise FileExistsError(raw)
entry = args.harness.resolve()
module = importlib.util.spec_from_file_location("peer_panel", entry)
panel = importlib.util.module_from_spec(module)
module.loader.exec_module(panel)
panel.path = out
paths = {**panel.bins, "baseline": str(args.baseline.resolve()), "candidate": str(args.candidate.resolve()), "client": panel.client}
del paths["nazo"]
def identity(exe):
    p = Path(exe)
    return {"path": str(p), "sha256": hashlib.sha256(p.read_bytes()).hexdigest(), "bytes": p.stat().st_size}
identity_record = {n: identity(p) for n, p in paths.items()}
identity_record.update(harness=identity(entry), panel=identity(__file__), server_cpus=panel.server_cpus,
                       client_cpus=panel.client_cpus, clock_ticks_per_s=os.sysconf("SC_CLK_TCK"),
                       host=platform.uname()._asdict(), cpu_affinity=sorted(os.sched_getaffinity(0)))
(out / "identity.json").write_text(json.dumps(identity_record, indent=2) + "\n")
profiles = [p for p in panel.profiles if p[0] in {"get32", "mix32-p16", "hot-incr", "get65536"}]
groups = ["ab", "aa", "kevy", "kivi", "redis", "valkey"]
for rnd in range(args.rounds):
    for ix, profile in enumerate(profiles):
        offset = (rnd + ix) % len(groups)
        for group in groups[offset:] + groups[:offset]:
            arms = {"ab": ["baseline", "candidate"], "aa": ["a1", "a2"]}.get(group, [group])
            if (rnd + ix) % 2:
                arms.reverse()
            for pos, arm in enumerate(arms):
                engine = "nazo" if group in ("aa", "ab") else arm
                if engine == "nazo":
                    panel.bins["nazo"] = paths["candidate" if arm == "candidate" else "baseline"]
                row = panel.run(engine, profile, rnd)
                assert row["validated"] and row["ops"] == panel.conns * profile[-1]
                row.update(arm=arm, group=group, pair_position=pos)
                with raw.open("a") as f:
                    f.write(json.dumps(row, sort_keys=True) + "\n")
        print(rnd + 1, profile[0], flush=True)
