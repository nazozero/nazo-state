#!/usr/bin/env python3
"""Bounded 6^4 search for two balanced local decoder slices, then safety."""
import itertools
import json
from collections import Counter
import check_seed as model

MASKS = tuple(i for i in range(16) if i.bit_count() == 2)
FIXED = (3, 5, 9, 3)


def accepts(state, masks):
    return all(k < 0 or ((masks[k // 2] >> p) & 1) == (1 - k % 2)
               for p, k in enumerate(state))


def kernel(allowed, edges):
    W = set(allowed)
    layers = []
    while True:
        removed = {i for i in W
                   if any(not any(j in W for j in T) for _, T in edges[i])}
        if not removed:
            return W, layers
        W.difference_update(removed)
        layers.append(sorted(removed))


def run():
    states = model.arrays()
    edges = model.game(states)
    zero = states.index((-1, -1, -1, -1))
    first = {i for i, s in enumerate(states) if accepts(s, FIXED)}
    full_sets = {frozenset(s) for s in states if -1 not in s}
    first_covers = {frozenset(states[i]) for i in first if -1 not in states[i]}
    missing = full_sets - first_covers
    count = Counter()
    best = None
    successes = []
    for masks in itertools.product(MASKS, repeat=4):
        count["templates"] += 1
        allowed = first | {i for i, s in enumerate(states) if accepts(s, masks)}
        coverage = {frozenset(states[i]) for i in allowed if -1 not in states[i]}
        if coverage != full_sets:
            count["static_rejected"] += 1
            continue
        count["static_covered"] += 1
        W, layers = kernel(allowed, edges)
        count["winning_empty" if zero in W else "losing_empty"] += 1
        if best is None or len(W) > len(best[1]):
            best = (masks, W, layers, allowed)
        if zero in W:
            successes.append(masks)
    result = {"model": "one selector bit, fixed first balanced local slice",
              "fixed_first_masks": FIXED,
              "first_slice_states": len(first),
              "first_slice_full_keysets": len(first_covers),
              "all_full_keysets": len(full_sets),
              "missing_full_keysets": sorted(map(sorted, missing)),
              "counts": dict(count), "successful_second_masks": successes,
              "arbitrary_selector_model_decided": False}
    if best:
        masks, W, layers, allowed = best
        result["best"] = {"second_masks": masks,
                          "allowed": len(allowed), "winning": len(W),
                          "deletion_layer_sizes": list(map(len, layers)),
                          "empty_wins": zero in W}
    print(json.dumps(result, indent=2))


if __name__ == "__main__":
    run()
