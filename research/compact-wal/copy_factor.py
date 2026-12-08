"""Factor owned vs borrowed staging. Pass server A/B and embedded probe A/B built with the same Rust flags."""
import argparse
import csv
from pathlib import Path
import subprocess
import tempfile
import time
from types import SimpleNamespace
import expiry


def main():
    ap = argparse.ArgumentParser()
    for name in ("owned", "borrowed", "owned_native", "borrowed_native", "volume", "out"):
        ap.add_argument(name)
    ap.add_argument("--rounds", type=int, default=4)
    ap.add_argument("--batches", type=int, default=128)
    a = ap.parse_args()
    anchor = int(time.time()) * 1000 + 86400000
    with open(a.out, "w", newline="") as f:
        out = csv.writer(f)
        out.writerow("round arm path mode kind bytes commands qps cpu_us p99_us rss_kib wal_bytes".split())
        for rep in range(a.rounds):
            order = [("owned",a.owned,a.owned_native),("borrowed",a.borrowed,a.borrowed_native)]
            if rep % 2:
                order.reverse()
            for path, mode, size, work in [
                ("TCP","write-group",8192,"shorten"),     # all 16 owned clones already fit
                ("TCP","write-group",524288,"shorten"),   # also measures capacity-based splitting
                ("TCP","sync-group",8192,"shorten"),
                ("TCP","write-published",8192,"shorten"),
                ("TCP","write-group",8192,"persist"),     # every PERSIST writes the full image
                ("native","write",16384,"shorten"),
                ("native","write",524288,"shorten"),
                ("native","write",16384,"persist"),
            ]:
                expected = None
                for label, exe, native in order:
                    if path == "TCP":
                        opts = SimpleNamespace(exe=exe, volume=a.volume, compact_arg=["--compact-wal"],
                                               batches=a.batches, size=size, anchor=anchor)
                        count, wal, puts, deadlines, qps, cpu, p99 = expiry.measure(opts, mode, work, 16, True)
                        rss = ""
                        proof = (wal, puts, deadlines)
                    else:
                        count = a.batches * 16
                        with tempfile.TemporaryDirectory(dir=a.volume) as d:
                            args = [native,d,str(size),str(count)]
                            if work == "persist":
                                args.append("alternate")
                            vals = subprocess.check_output(args, text=True).split()
                        qps, ns, p99, rss, wal = vals
                        cpu = round(float(ns)/1000,3)
                        proof = wal
                    if expected is None:
                        expected = proof
                    assert expected == proof, (path, mode, work, expected, proof)
                    out.writerow((rep+1,label,path,mode,work,size,count,qps,cpu,p99,rss,wal))
                    f.flush()


if __name__ == "__main__":
    main()
