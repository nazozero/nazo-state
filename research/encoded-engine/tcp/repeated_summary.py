"""Combine independently timed rounds only when both compared TCP executables match."""
import csv
import statistics
from collections import defaultdict
from pathlib import Path

root = Path(__file__).resolve().parent
sessions = ("6189b0f0", "f399853b", "f399853b-repeat")
paired = defaultdict(dict)
identity = defaultdict(set)
for session in sessions:
    with (root / f"{session}-raw.csv").open() as f:
        for row in csv.DictReader(f):
            paired[(row["mode"], session, row["round"])][row["variant"]] = row
            identity[row["variant"]].add(row["binary_sha256"])
assert set(identity) == {"main","candidate"} and all(len(v) == 1 for v in identity.values())
with (root / "same-binaries-summary.csv").open("w") as f:
    out = csv.writer(f, lineterminator="\n")
    out.writerow(("mode","metric","pairs","candidate_main_median","min_ratio","max_ratio","candidate_above_main"))
    for mode in ("memory","write","sync"):
        group = [v for (m,_,_), v in paired.items() if m == mode]
        assert len(group) == 18 and all(set(v) == {"main","candidate"} for v in group)
        for metric in ("throughput","p99_ns","p999_ns","pss_kib"):
            ratios = [float(v["candidate"][metric])/float(v["main"][metric]) for v in group]
            out.writerow((mode,metric,len(ratios),statistics.median(ratios),min(ratios),max(ratios),sum(x>1 for x in ratios)))
