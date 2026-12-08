"""Build the std-only model, compare paired fresh processes and verify full-output digests."""
import csv
import os
from pathlib import Path
import subprocess
import sys
import tempfile

here = Path(__file__).resolve().parent
policies = ("eager", "row", "blocks", "hybrid", "owned")
workloads = ("idle", "short", "sparse", "large", "dense", "churn", "behind", "pinned", "replace", "scatter")
fields = ("work,policy,seed,cuts,writes_per_cut,life_ns,cpu_ns,capture_ns,"
          "handoff_ns,scan_ns,writer_p99_ns,protection_copy_bytes,max_dirty_entries,"
          "base_hwm_kib,end_hwm_kib,export_digest").split(",")
with tempfile.TemporaryDirectory() as tmp:
    bench = str(Path(tmp) / "frontier")
    subprocess.run([os.environ.get("RUSTC", "rustc"), "--edition=2024", "-O", "-Dwarnings",
                    str(here / "frontier.rs"), "-o", bench], check=True)
    subprocess.run([bench, "check"], check=True)
    output = Path(sys.argv[1]) if len(sys.argv)>1 else here/"raw.csv"
    with output.open("w", newline="") as f:
        writer = csv.writer(f, lineterminator="\n")
        writer.writerow(fields)
        for r in range(len(policies)):
            for j, work in enumerate(workloads):
                outputs = set()
                for k in range(len(policies)):
                    policy = policies[(k + r + j) % len(policies)]
                    row = subprocess.check_output([bench, policy, work, str(731 + r)],
                                                  text=True).strip().split(",")
                    assert len(row) == len(fields)
                    writer.writerow(row)
                    outputs.add(row[-1])
                assert len(outputs) == 1, (work, r, outputs)
                f.flush()
