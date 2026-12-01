"""Verify the archived panel and recompute all open-load distributions in place."""
import hashlib
import json
import lzma
import subprocess
import sys
from pathlib import Path
from reduce import read_csv, verify_run

here = Path(__file__).resolve().parent
evidence = here / "evidence"
model = subprocess.check_output([sys.executable, here / "model.py"])
assert json.loads(model) == json.loads((here / "model.json").read_bytes())
processes = read_csv(evidence / "process.csv")
assert len(processes) == 72 and all(r["exit"] == "0" for r in processes)
groups = {name: read_csv(evidence / (name + ".csv"))
          for name in ("spans", "tails", "windows", "phases")}
manifest = read_csv(evidence / "traces.csv")
assert len(manifest) == 24
for trace in manifest:
    def same_run(row):
        return all(row[k] == trace[k] for k in ("case", "rep", "arm", "position"))
    packed = (evidence / trace["archive"]).read_bytes()
    raw = lzma.decompress(packed)
    for content, kind in [(packed, "xz"), (raw, "raw")]:
        assert len(content) == int(trace[kind + "_bytes"])
        assert hashlib.sha256(content).hexdigest() == trace[kind + "_sha256"]
    subset = {name: [r for r in rows if same_run(r)] for name, rows in groups.items()}
    verify_run(raw, subset["spans"], subset["tails"], subset["windows"], subset["phases"], trace["case"])
print("Verified 72 timed processes, 24 open-load traces, 196608 completions and bounded model.")
