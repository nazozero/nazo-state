"""Validate measured calls and consecutive WAL cuts, then emit compact diagnostics."""
import argparse
import csv
import json
from collections import Counter, defaultdict
from math import ceil
from pathlib import Path


def check(ok, msg):
    if not ok:
        raise ValueError(msg)


def ns_distribution(observations):
    samples = sorted(observations)
    if not samples:
        return None
    def rank(p):
        return samples[ceil(p * len(samples)) - 1]
    return {"n": len(samples), "mean": sum(samples) / len(samples), "min": samples[0], "p50": rank(.5),
            "p95": rank(.95), "max": samples[-1]}


def analyze(trace, report):
    res = report["result"]
    check(res["oracle"]["passed"] and res["clean_reopen_oracle"]["passed"], "recovery oracle")
    n = res["measurement"]["operations"]
    per_worker = defaultdict(list)
    for row in csv.DictReader(trace):
        per_worker[int(row["worker"])].append((row["kind"], int(row["ns"]),
                                               int(row["ticket"]), int(row["count"])))
    check(set(per_worker) == set(range(4)), "requires four active closed-loop workers")
    enqueued, acked, cuts = {}, {}, {}
    for w, rows in per_worker.items():
        pending = leading = None
        prev_ns = -1
        for kind, ns, ticket, count in rows:
            check(ns >= prev_ns, "worker clock regressed")
            prev_ns = ns
            if kind == "E":
                check(pending is None and ticket not in enqueued, "duplicate ticket or overlapping caller")
                enqueued[ticket] = (w, ns, count)
                pending = ticket
            elif kind == "C":
                check(pending is not None and leading is None and ticket not in cuts, "invalid cut")
                cuts[ticket] = dict(w=w, cut=ns, count=count)
                leading = ticket
            elif kind == "S":
                check(leading is not None and "start" not in cuts[leading], "unexpected sync start")
                cuts[leading]["start"] = ns
            elif kind == "D":
                check(leading is not None and "start" in cuts[leading], "unexpected sync success")
                cuts[leading]["done"] = ns
                leading = None
            elif kind == "A":
                check(pending is not None and leading is None, "unexpected adapter success")
                acked[pending] = ns
                pending = None
            else:
                raise ValueError("unrecognized event")
        check(pending is None and leading is None, "unfinished worker")
    check(len(enqueued) == n and set(acked) == set(enqueued), "trace/driver count mismatch")
    service_by_size = defaultdict(list)
    prev_members = set()
    prev_done = None
    next_ticket = min(enqueued)
    dist, intersection, pair_sizes = Counter(), Counter(), Counter()
    enqueue_age, oldest_age, cut_gap, sync_gap, service = [], [], [], [], []
    arrivals_after, arrivals_before, arrivals_tied = 0, 0, 0
    for last, batch in sorted(cuts.items()):
        members = set()
        ages = []
        for offset, t in enumerate(range(next_ticket, last + 1), start=1):
            w, ns, depth = enqueued[t]
            check(w not in members and depth == offset, "duplicate batch worker or queue depth mismatch")
            members.add(w)
            check(ns <= batch["cut"] <= batch["start"] <= batch["done"] <= acked[t], "event order")
            ages.append(batch["cut"] - ns)
            if prev_done is not None:
                arrivals_after += ns > prev_done
                arrivals_before += ns < prev_done
                arrivals_tied += ns == prev_done
                if w in prev_members:
                    check(ns >= prev_done, "caller re-entered before preceding sync succeeded")
        check(len(members) == batch["count"] and batch["w"] in members, "cut membership")
        if prev_done is not None:
            shared = members & prev_members
            check(len(shared) <= 1 and shared <= {batch["w"]}, "adjacent shared caller is not the sole next leader")
            check(len(members) + len(prev_members) <= 5, "adjacent four-caller bound exceeded")
            check(prev_done <= batch["cut"], "single WAL overlaps next cut")
            intersection[len(shared)] += 1
            pair_sizes[len(members) + len(prev_members)] += 1
            cut_gap.append(batch["cut"] - prev_done)
            sync_gap.append(batch["start"] - prev_done)
        dist[len(members)] += 1
        oldest_age.append(max(ages))
        enqueue_age.extend(ages)
        service_ns = batch["done"] - batch["start"]
        service.append(service_ns)
        service_by_size[len(members)].append(service_ns)
        prev_members, prev_done = members, batch["done"]
        next_ticket = last + 1
    check(next_ticket == max(enqueued) + 1 and len(enqueue_age) == n, "incomplete ticket coverage")
    return {"ops": n, "batches": len(cuts), "batch_size_counts": dist,
            "adjacent_intersection_counts": intersection, "adjacent_batch_size_sums": pair_sizes,
            "enqueue_before_equal_after_previous_sync_return": [arrivals_before, arrivals_tied, arrivals_after],
            "enqueue_to_cut_ns": ns_distribution(enqueue_age),
            "oldest_at_cut_ns": ns_distribution(oldest_age),
            "sync_return_to_next_cut_ns": ns_distribution(cut_gap),
            "sync_return_to_next_sync_start_ns": ns_distribution(sync_gap),
            "sync_interval_ns": ns_distribution(service),
            "sync_interval_ns_by_batch_size": {sz: ns_distribution(v) for sz, v in service_by_size.items()},
            "live_and_reopen_oracles": "passed"}


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("trace", type=Path)
    parser.add_argument("driver_json", type=Path)
    args = parser.parse_args()
    with args.trace.open() as source:
        print(json.dumps(analyze(source, json.loads(args.driver_json.read_text())), indent=2, sort_keys=True))
