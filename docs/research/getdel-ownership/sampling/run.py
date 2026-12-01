"""Run the #71 public driver with a per-worker user-IP task-clock sampler."""
import argparse
import json
from pathlib import Path
import subprocess

p = argparse.ArgumentParser()
p.add_argument("stock", type=Path, help="unmodified interfaces executable, saved as stock")
p.add_argument("output", type=Path)
p.add_argument("--cores", default="1,2,3,4")
p.add_argument("--aux-core", default="0")
args = p.parse_args()
stock = args.stock.resolve()
out = args.output.resolve()
out.mkdir()
sampler = out / "clock_ips.so"
subprocess.run(["gcc", "-O2", "-Wall", "-Wextra", "-shared", "-fPIC",
                "-o", sampler, Path(__file__).with_name("clock_ips.c"), "-ldl"], check=True)

for rep, period in enumerate([100000, 239000, 131000, 191000]):
    order = [("nazo", "getdel"), ("kevy", "getdel"), ("nazo", "delete"), ("kevy", "delete")]
    if rep % 2:
        order.reverse()
    for arm, op in order:
        dst = out / f"v2p{rep + 1}-{arm}-{op}"
        dst.mkdir()
        cmd = ["flock", "-w", "180", "/tmp/nazo-state-round5-timing.lock", "taskset",
               "-c", args.aux_core, "env", f"CLOCK_IP_EXE={stock}", f"LD_PRELOAD={sampler}",
               f"CLOCK_IP_DIR={dst}", f"CLOCK_IP_PERIOD_NS={period}", stock, arm, op,
               "4", "524288", "64", "131072", "0", "uniform", str(0x66f000 + rep),
               args.cores, "256", "-", "0"]
        run = json.loads(subprocess.check_output(cmd))
        assert run["errors"] == 0 and run["checked_calls"] == 524288 and run["oracle_passed"]
        receipt = {"checked_calls": run["checked_calls"], "errors": 0,
                   "oracle": True, "period_ns": period}
        (dst / "receipt.json").write_text(json.dumps(receipt) + "\n")
