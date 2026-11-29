"""Focused finite check of implicit predecessor heads and prefix replay.

Stamps are built from independently obtained graph/chain colours, not from
the root pair-clock conditional transition. Exact predecessor masks are the
head-closure oracle. This is not physical or sparse-ideal crash recovery.
"""
from collections import Counter
import hashlib
import json
from pathlib import Path

from verify_frontier import chain, components, downsets, fixed_orientation_step


def controls(p, colors):
    rigid = [c for c in components(p) if len(c) > 1]
    f = max(rigid[-1]) + 1 if rigid else 0
    latest = tuple(max((e + 1 for e in range(f) if colors[e] == side), default=0)
                   for side in (0, 1))
    assert f == max(latest)
    return latest, f


def reconstruct(latest, new_stamp, event_id):
    if new_stamp == (event_id, event_id):
        return latest
    own = next(i for i in (0, 1) if new_stamp[i] == event_id)
    assert new_stamp[1 - own] < event_id
    result = list(latest)
    old_n = event_id - 1
    if old_n > max(latest):
        result[1 - own] = old_n
    result[own] = event_id
    return tuple(result)


def main():
    levels = [((), (), ())]
    counts = Counter()
    sizes = {}
    for n in range(7):
        following = []
        for p, colors, stamps in levels:
            latest, frozen = controls(p, colors)
            for d in downsets(p):
                if not chain(p, [e for e in range(n) if not (d >> e) & 1]):
                    continue
                q = p + (d,)
                next_colors, _ = fixed_orientation_step(p, colors, d)
                event_id = n + 1
                downstamp = tuple(max((stamps[e][side] for e in range(n)
                                      if (d >> e) & 1), default=0)
                                  for side in (0, 1))
                universal = d == (1 << n) - 1
                if universal:
                    new_stamp = (event_id, event_id)
                    heads = [n] if n > frozen else list(latest)
                else:
                    own = next_colors[-1]
                    temp = list(downstamp)
                    temp[own] = event_id
                    new_stamp = tuple(temp)
                    heads = [latest[own], new_stamp[1 - own]]
                heads = sorted(set(h for h in heads if h))
                assert len(heads) <= 2
                union = 0
                for head in heads:
                    assert (d >> (head - 1)) & 1
                    union |= p[head - 1] | (1 << (head - 1))
                assert union == d
                expected_latest, _ = controls(q, next_colors)
                assert reconstruct(latest, new_stamp, event_id) == expected_latest
                # Principal coordinate provenance, not true for arbitrary meets.
                new_stamps = stamps + (new_stamp,)
                for side, source in enumerate(new_stamp):
                    if source:
                        assert new_stamps[source - 1][side] == source
                        assert source == event_id or (d >> (source - 1)) & 1
                counts["extensions"] += 1
                counts[f"head_count_{len(heads)}"] += 1
                counts["complete_prefix_control_replays"] += 1
                following.append((q, next_colors, new_stamps))
        levels = following
        sizes[n + 1] = len(levels)

    # Same durable record and accepted-ID high water admit distinct lost controls.
    universal_lost = reconstruct(reconstruct((0, 0), (1, 1), 1), (2, 2), 2)
    independent_lost = reconstruct(reconstruct((0, 0), (1, 1), 1), (0, 2), 2)
    assert universal_lost == (0, 0) and independent_lost == (1, 2)
    assert universal_lost != independent_lost
    b = (0, 2)
    wrongly_restarted_c = (0, 3)
    assert all(x <= y for x, y in zip(b, wrongly_restarted_c))
    path = Path(__file__)
    print(json.dumps({"status": "all assertions passed", "max_n": 7,
                      "counts": dict(counts), "posets_by_size": sizes,
                      "missing_control_negative": {
                          "durable_a_stamp": [1, 1], "accepted_id_high_water": 2,
                          "lost_universal_b_latest": universal_lost,
                          "lost_independent_b_latest": independent_lost},
                      "naive_restart_ghost": {
                          "durable_b": b, "incorrect_independent_c": wrongly_restarted_c,
                          "incorrectly_reports_b_before_c": True},
                      "source_sha256": hashlib.sha256(path.read_bytes()).hexdigest(),
                      "helper_sha256": hashlib.sha256(
                          path.with_name("verify_frontier.py").read_bytes()).hexdigest(),
                      "does_not_establish": ["physical durability", "sparse-ideal continuation",
                                              "identity of original direct edge list"]}, indent=2))


if __name__ == "__main__":
    main()
