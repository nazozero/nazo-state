"""Independently verify and attribute tails of the two frozen fixed-arrival hosts.

Usage: python3 repeats.py RESTORED_HOSTED_REPEATS OUTPUT_DIRECTORY
Reads arrival-first/ and arrival-second/ as restored by the hosted-receipt archive.
"""
import csv
import hashlib
import json
import lzma
from pathlib import Path
import sys

import numpy as np

base, output = map(Path, sys.argv[1:])
output.mkdir(parents=True, exist_ok=True)


def rows(path):
    with path.open() as f:
        return list(csv.DictReader(f))


def quantile(data, milli):
    rank = (len(data) * milli + 999) // 1000 - 1
    return int(np.partition(data, rank)[rank]) / 1000


def write_csv(name, records):
    with (output / name).open("w", newline="") as handle:
        dest = csv.DictWriter(handle, fieldnames=records[0])
        dest.writeheader()
        dest.writerows(records)


summary = []
tails = []
for panel in ("arrival-first", "arrival-second"):
    directory = base / panel
    identity = json.loads((directory / "identity.json").read_text())
    assert identity["server"]["A"] == identity["server"]["AA"] != identity["server"]["B"]
    conns, per = identity["connections"], identity["per_connection"]
    count = conns * per
    slots = np.arange(count).reshape(per, conns).T.ravel()
    due = slots * 1_000_000_000 // identity["offered_rate"]
    by_arm = {}
    orig = {(r["arm"], r["metric"]): r for r in rows(directory / "pooled.csv")}
    paired = {(r["metric"], r["quantile"]): r for r in rows(directory / "paired.csv")}
    index = rows(directory / "lossless/index.csv")
    assert len(index) == 18
    for entry in index:
        filename = entry["trace"]
        rnd, arm = Path(filename).stem.split("-")
        dt = np.dtype(entry["dtype"])
        raw = lzma.decompress((directory / "lossless" / (filename + ".xz")).read_bytes())
        octets = np.frombuffer(raw, np.uint8).reshape(4, dt.itemsize, count).swapaxes(1, 2)
        parts = np.ascontiguousarray(octets).view(dt).reshape(4, count).astype(np.int64)
        absolute = due + np.add.accumulate(parts, axis=0)
        assert hashlib.sha256(absolute.T.astype("<u8").tobytes()).hexdigest() == entry["sha256"]
        assert np.all(absolute[3].reshape(conns, per)[:, :-1] <= absolute[0].reshape(conns, per)[:, 1:])
        start, _, received, _ = absolute
        windows = by_arm.setdefault(arm, {})
        assert rnd not in windows
        windows[rnd] = (received - due, received - start, start - due)
    for arm in ("A", "AA", "B"):
        assert sorted(by_arm[arm]) == [f"r{i}" for i in range(1, 7)]
    metrics = ("schedule_to_last_byte", "start_to_last_byte", "schedule_to_start")
    for i, metric in enumerate(metrics):
        for milli, label in ((990, "p99_us"), (999, "p999_us")):
            row = dict(host=identity["hostname"], metric=metric, quantile=label)
            win = {}
            for arm in ("A", "AA", "B"):
                per_window = [by_arm[arm][k][i] for k in sorted(by_arm[arm])]
                row[arm] = quantile(np.concatenate(per_window), milli)
                assert row[arm] == float(orig[arm, metric][label])
                win[arm] = np.array([quantile(x, milli) for x in per_window])
            for other in ("A", "AA"):
                ratio = win["B"] / win[other]
                row["B/" + other] = round(float(np.median(ratio)), 4)
                row["B/" + other + "_slower"] = int((ratio > 1).sum())
                assert row["B/" + other] == float(paired[metric, label]["B/"+other+"_median"])
            summary.append(row)
    for arm in ("A", "AA", "B"):
        total, wire, lag = [np.concatenate([by_arm[arm][k][i] for k in sorted(by_arm[arm])]) for i in range(3)]
        threshold_us = quantile(total, 999)
        mask = total >= round(threshold_us * 1000)
        tails.append(dict(host=identity["hostname"], arm=arm, requests=len(total), threshold_us=threshold_us,
                          tail_requests=int(mask.sum()), late_send_larger_than_wire=int((lag[mask] > wire[mask]).sum()),
                          median_send_lag_share=round(float(np.median(lag[mask] / total[mask])), 4)))
write_csv("arrival-reduction.csv", summary)
write_csv("arrival-composition.csv", tails)
