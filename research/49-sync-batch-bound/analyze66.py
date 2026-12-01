"""Recompute strict single-WAL bounds from the pinned #66 small data export.

Usage: python3 analyze66.py issue66-data.tar.xz > paired.csv
Input is read in place. Only two CSV members are opened.
"""

import csv
import hashlib
import io
import json
import math
from pathlib import Path
import sys
import tarfile


ARCHIVE_SHA = "75c5a8af16d4449d1f70b0587841adeccf52bd474f476761c8c613b49e1bf425"
CALLERS = 4


def load_pairs(path):
    if hashlib.sha256(path.read_bytes()).hexdigest() != ARCHIVE_SHA:
        raise ValueError("input differs from the #66 data export")
    pairs = {}
    with tarfile.open(path, "r:xz") as archive:
        for host in ("cnb", "wsl"):
            with archive.extractfile(f"data/export/{host}/probes.csv") as stream:
                for row in csv.DictReader(io.TextIOWrapper(stream, encoding="utf-8")):
                    engine = row["engine"]
                    if row["mode"] != "count" or engine not in {"base", "kevy"}:
                        continue
                    key = (row["fs"], int(row["rep"]))
                    pair = pairs.setdefault(key, {})
                    if engine in pair or row["site"] != host:
                        raise ValueError(f"invalid pair: {key}")
                    pair[engine] = row
    expected = {(fs, rep) for fs in ("overlay", "xfs", "ext4") for rep in range(3)}
    if set(pairs) != expected:
        raise ValueError("missing or unexpected count windows")
    return pairs


def counters(row):
    ops = int(row["ops"])
    syncs = int(row["fdatasync"]) + int(row["fsync"])
    service_ns = int(row["syncwall"]) / syncs
    overlap = int(row["syncwall"]) / int(row["window"])
    rate = ops * 1e9 / int(row["window"])
    assert math.isclose(rate, float(row["tps"]), rel_tol=1e-9)
    assert math.isclose(rate, overlap * (ops / syncs) * 1e9 / service_ns)
    return ops, syncs, service_ns, overlap, rate


def analyze(fs, rep, pair):
    base = pair["base"]
    ops, syncs, service, overlap, rate = counters(base)
    k_ops, k_syncs, k_service, k_overlap, k_rate = counters(pair["kevy"])
    assert k_syncs == k_ops and 0 < overlap <= 1
    hist = {int(k): v for k, v in json.loads(base["batch"]).items()}
    assert all(1 <= k <= CALLERS and v > 0 for k, v in hist.items())
    assert sum(hist.values()) == syncs
    assert sum(n * count for n, count in hist.items()) == ops == int(base["frames"])
    required_at_full_occupancy = k_rate * service / 1e9
    required_at_observed_occupancy = required_at_full_occupancy / overlap
    # Adjacent drains can share at most the new leader. Pair consecutive drains
    # and allow one unpaired drain of up to CALLERS frames in an odd window.
    paired_drains, odd = divmod(syncs, 2)
    finite_cap = (paired_drains * (CALLERS + 1) + odd * CALLERS) / syncs
    assert ops / syncs <= finite_cap
    steady_cap = (CALLERS + 1) / 2
    return {
        "fs": fs, "rep": rep, "nazo_ops": ops, "nazo_syncs": syncs,
        **{f"b{size}": hist.get(size, 0) for size in range(1, CALLERS + 1)},
        "nazo_mean_batch": ops / syncs, "nazo_sync_ms": service / 1e6,
        "nazo_overlap": overlap, "nazo_ops_s": rate, "kevy_ops": k_ops,
        "kevy_sync_ms": k_service / 1e6, "kevy_overlap": k_overlap,
        "kevy_ops_s": k_rate, "count_rate_ratio": rate / k_rate,
        "max_gap_only_gain_pct": 100 * (1 / overlap - 1),
        "batch_needed_at_O1": required_at_full_occupancy,
        "batch_needed_at_observed_O": required_at_observed_occupancy,
        "finite_batch_cap": finite_cap,
        "steady_sync_ms_budget_at_batch_cap": steady_cap * 1e3 / k_rate,
        "steady_best_ratio_if_service_unchanged": steady_cap / required_at_full_occupancy,
    }


if __name__ == "__main__":
    pairs = load_pairs(Path(sys.argv[1]))
    rows = [analyze(fs, rep, pairs[fs, rep])
            for fs in ("overlay", "xfs", "ext4") for rep in range(3)]
    writer = csv.DictWriter(sys.stdout, fieldnames=rows[0], lineterminator="\n")
    writer.writeheader()
    for row in rows:
        writer.writerow({k: f"{v:.9f}" if isinstance(v, float) else v for k, v in row.items()})
