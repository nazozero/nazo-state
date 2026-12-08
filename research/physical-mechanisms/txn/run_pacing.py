"""Fixed arrival rate, 6 paired blocks per rate, complete queue drain."""
import csv
import subprocess
import sys

w = csv.writer(sys.stdout, lineterminator="\n")
w.writerow("round,offered_ops_s,mode,completed,p50_ns,p99_ns,over_1ms,achieved_ops_s".split(","))
for rep in range(6):
    for rate in ([200000, 700000] if rep % 2 == 0 else [700000,200000]):
        modes = ["eager","probe"] if rep % 2 == 0 else ["probe","eager"]
        args = [sys.argv[1], ",".join(modes), "spread_reject", "24000", str(89271+rep), str(rate)]
        out = subprocess.check_output(args, text=True)
        for mode, row in zip(modes,out.splitlines(),strict=True):
            w.writerow([rep+1,rate,mode,*row.split(",")])
        sys.stdout.flush()
