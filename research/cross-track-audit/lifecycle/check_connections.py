#!/usr/bin/env python3
"""Independent finite checks. No imported source-track checker or benchmark."""
from collections import deque
from functools import lru_cache
from itertools import combinations
import argparse
import hashlib
import json
from pathlib import Path


def check_ideals(max_n=6):
    totals = []
    for n in range(1, max_n + 1):
        edges = list(combinations(range(n), 2))
        posets = set()
        for code in range(1 << len(edges)):
            reach = [0] * n
            for i, (a, b) in enumerate(edges):
                if code >> i & 1:
                    reach[a] |= 1 << b
            for k in range(n - 1, -1, -1):
                for a in range(k):
                    if reach[a] >> k & 1:
                        reach[a] |= reach[k]
            posets.add(tuple(reach))
        checked_ideals = 0
        for reach in posets:
            pred = [sum((1 << a) for a in range(n) if reach[a] >> b & 1) for b in range(n)]
            ideals = [m for m in range(1 << n)
                      if all(not (m >> i & 1) or pred[i] & ~m == 0 for i in range(n))]
            checked_ideals += len(ideals)
            anti = [m for m in range(1 << n)
                    if all(not (m >> i & 1) or reach[i] & m == 0 for i in range(n))]
            widest = max(anti, key=int.bit_count)
            width = widest.bit_count()
            assert len(ideals) >= 1 << width
            b = widest
            generated = set()
            while True:
                closure = b
                for i in range(n):
                    if b >> i & 1:
                        closure |= pred[i]
                assert closure in ideals and closure & widest == b
                generated.add(closure)
                if b == 0:
                    break
                b = (b - 1) & widest
            assert len(generated) == 1 << width

            chains = []
            for m in range(1, 1 << n):
                points = [i for i in range(n) if m >> i & 1]
                if all(reach[a] >> b & 1 for a, b in combinations(points, 2)):
                    chains.append(m)

            @lru_cache(None)
            def cover(mask):
                if mask == 0:
                    return 0
                first = mask & -mask
                return 1 + min(cover(mask ^ c) for c in chains
                               if c & first and c & mask == c)

            assert cover((1 << n) - 1) == width
        totals.append({"n": n, "forward_edge_graphs": 1 << len(edges),
                       "distinct_naturally_labelled_posets": len(posets),
                       "ideals_checked": checked_ideals})
    return totals


# State: (target_position, cursor, cleaner_pc, scan_index,
#         locks_tuple, mover_pc, source, destination, captured_crossing)
# Locks are 0/free, 1/cleaner, 2/mover. Every transition is SC.
def moves(s, n, limit, barrier, advance_inside):
    pos, cur, cp, si, locks, mp, src, dst, cross = s
    if pos < 0 or cur == limit:
        return

    def state(**kw):
        fields = dict(pos=pos, cur=cur, cp=cp, si=si, locks=locks,
                      mp=mp, src=src, dst=dst, cross=cross)
        fields.update(kw)
        return tuple(fields[k] for k in ("pos", "cur", "cp", "si", "locks", "mp", "src", "dst", "cross"))

    def setlock(i, owner):
        ls = list(locks)
        ls[i] = owner
        return tuple(ls)

    if cp == 0 and locks[cur] == 0:
        yield "scan:lock", state(cp=1, si=cur, locks=setlock(cur, 1))
    elif cp == 1:
        yield "scan:inspect", state(cp=2, pos=-1 if pos == si else pos)
    elif cp == 2:
        if advance_inside:
            yield "scan:advance_locked", state(cp=3, cur=cur + 1)
        else:
            yield "scan:unlock_before_advance", state(cp=3, locks=setlock(si, 0))
    elif cp == 3:
        if advance_inside:
            yield "scan:unlock", state(cp=0, si=-1, locks=setlock(si, 0))
        else:
            yield "scan:late_advance", state(cp=0, si=-1, cur=cur + 1)

    if mp == 0:
        for dest in range(n):
            if dest != pos:
                yield "move:choose", state(mp=1, src=pos, dst=dest)
    elif mp == 1:
        first = min(src, dst)
        if locks[first] == 0:
            yield "move:lock_first", state(mp=2, locks=setlock(first, 2))
    elif mp == 2:
        second = max(src, dst)
        if locks[second] == 0:
            yield "move:lock_second", state(mp=3, locks=setlock(second, 2))
    elif mp == 3:
        # Capture the SC cursor with BOTH source and destination protected.
        yield "move:read_cursor", state(mp=4, cross=not (cur <= dst < limit))
    elif mp == 4:
        if pos == src:
            newpos = -1 if barrier and cross else dst
        else:
            newpos = pos  # A cleaner already discharged this target.
        yield "move:publish", state(mp=5, pos=newpos)
    elif mp == 5:
        ls = list(locks)
        assert ls[src] == 2 and ls[dst] == 2
        ls[src] = ls[dst] = 0
        yield "move:unlock", state(mp=0, src=-1, dst=-1, cross=False, locks=tuple(ls))


def check_migration(n, limit, initial, barrier=True, advance_inside=True):
    start = (initial, 0, 0, -1, (0,) * n, 0, -1, -1, False)
    todo = deque([start])
    parent = {start: None}
    edges = 0
    bad = None
    while todo:
        s = todo.popleft()
        if s[1] == limit and s[0] >= 0 and bad is None:
            bad = s
        for label, t in moves(s, n, limit, barrier, advance_inside):
            edges += 1
            if t not in parent:
                parent[t] = (s, label)
                todo.append(t)
    witness = []
    if bad is not None:
        t = bad
        while parent[t] is not None:
            s, label = parent[t]
            witness.append({"action": label, "before": s, "after": t})
            t = s
        witness.reverse()
    return {"slots": n, "phase_limit": limit, "initial_position": initial,
            "barrier": barrier, "advance_inside_lock": advance_inside,
            "reachable_states": len(parent), "transitions": edges,
            "missed_target_at_phase_end": bad is not None, "shortest_witness": witness}


def main():
    p = argparse.ArgumentParser()
    p.add_argument("--out", type=Path, required=True)
    args = p.parse_args()
    positive = [check_migration(n, limit, i)
                for n, limit in [(2, 2), (3, 3), (3, 2), (4, 4)]
                for i in range(limit)]
    assert not any(r["missed_target_at_phase_end"] for r in positive)
    negative = [check_migration(2, 2, 1, barrier=False),
                check_migration(2, 2, 1, advance_inside=False)]
    assert all(r["missed_target_at_phase_end"] for r in negative)
    result = {"classification": "independent finite mathematical check, not hardware benchmark",
              "source_sha256": hashlib.sha256(Path(__file__).read_bytes()).hexdigest(),
              "ideals": check_ideals(), "migration_positive": positive,
              "migration_negative": negative,
              "limits": ["SC abstract lock protocol; no Rust weak-memory proof",
                         "one continuously due target; other slots empty",
                         "general theorem is proved separately by target-wise induction",
                         "no wait-freedom or physical memory reclamation proof"]}
    args.out.write_text(json.dumps(result, indent=2) + "\n")
    print(json.dumps({"posets": sum(r["distinct_naturally_labelled_posets"] for r in result["ideals"]),
                      "ideals": sum(r["ideals_checked"] for r in result["ideals"]),
                      "positive_cases": len(positive), "negative_cases": len(negative),
                      "migration_states": sum(r["reachable_states"] for r in positive + negative),
                      "migration_transitions": sum(r["transitions"] for r in positive + negative)}))


if __name__ == "__main__":
    main()
