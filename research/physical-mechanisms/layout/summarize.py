"""Verify complete runs and summarize actual phase medians. E.g. python3 summarize.py *.csv"""
import csv
from collections import defaultdict
from pathlib import Path
from statistics import median
import sys

def main():
    signatures = {}
    for path in map(Path, sys.argv[1:]):
        with path.open() as f:
            rows = list(csv.DictReader(f))
        if not rows:
            raise ValueError(f"{path}: empty campaign")
        if "phase" not in rows[0]:
            for mode in dict.fromkeys(r["mode"] for r in rows):
                a = [r for r in rows if r["mode"] == mode]
                print(path.stem, mode, "outlier (wall ns, before/after/after-delete key B)", *[
                    median(int(r[k]) for r in a) for k in ("wall_ns", "key_bytes_before", "key_bytes_after", "key_bytes_after_delete")])
            continue
        groups = defaultdict(list)
        runs = defaultdict(set)
        for r in rows:
            key = (r["seed"],r["shape"],r["n"],r["phase"])
            assert signatures.setdefault(key,r["checksum"]) == r["checksum"], (path,r)
            assert r["phase"] not in runs[(r["seed"],r["mode"],r["n"],r["shape"],r["cap"])]
            runs[(r["seed"],r["mode"],r["n"],r["shape"],r["cap"])].add(r["phase"])
            groups[(r["shape"],r["mode"],r["phase"])].append(r)
        assert all(phases == {"build","hit","miss","mixed","relocate","drop"} for phases in runs.values())
        for (shape,mode,phase), a in groups.items():
            print(path.stem,shape,mode,phase,len(a),*[round(median(float(r[k]) for r in a),1)for k in
                ("wall_ns_op","cpu_ns_op","sample_p99_ns","build_pss_anon_delta_kib")])
if __name__ == "__main__":
    main()
