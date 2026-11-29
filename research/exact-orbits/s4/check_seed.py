#!/usr/bin/env python3
"""Sound safety overapproximation for the frozen S4 full/face seed.

No SAT solver; no rank quotient; exact identities stay visible to this oracle.
This is not a positive decoder synthesizer. A surviving seed is inconclusive.
"""
import itertools
import json
from collections import defaultdict

FULL = [
    (0, 1, 2, 3), (2, 0, 1, 3), (0, 2, 3, 1), (3, 2, 1, 0),
    (2, 1, 0, 3), (1, 0, 2, 3), (3, 2, 0, 1), (1, 2, 3, 0),
    (0, 3, 2, 1), (2, 3, 1, 0), (0, 1, 3, 2), (3, 0, 1, 2),
    (2, 3, 0, 1), (1, 3, 2, 0), (3, 1, 0, 2), (1, 0, 3, 2),
]
FACE = [
    [(1, 0, 2, 3), (1, 2, 3, 0), (0, 1, 2, 3), (0, 2, 3, 1),
     (1, 3, 2, 0), (1, 0, 3, 2), (0, 3, 2, 1), (0, 1, 3, 2)],
    [(0, 3, 2, 1), (2, 3, 1, 0), (2, 3, 0, 1), (1, 3, 2, 0),
     (0, 2, 3, 1), (3, 2, 1, 0), (3, 2, 0, 1), (1, 2, 3, 0)],
    [(0, 1, 2, 3), (2, 0, 1, 3), (0, 2, 3, 1), (3, 2, 1, 0),
     (0, 3, 2, 1), (2, 3, 1, 0), (0, 1, 3, 2), (3, 0, 1, 2)],
    [(0, 1, 2, 3), (2, 0, 1, 3), (0, 2, 3, 1), (3, 2, 1, 0),
     (2, 1, 0, 3), (1, 0, 2, 3), (3, 2, 0, 1), (1, 2, 3, 0)],
]


def materialize(p, h, absent=None):
    s = [-1] * 4
    for q, pos in enumerate(p):
        if q != absent:
            s[pos] = 2 * q + ((h >> q) & 1)
    return tuple(s)


def seed_states():
    result = [materialize(p, h) for h, p in enumerate(FULL)]
    for q in range(4):
        for i, p in enumerate(FACE[q]):
            h = (i & ((1 << q) - 1)) | ((i >> q) << (q + 1))
            result.append(materialize(p, h, q))
    return result


def project(s):
    return tuple(k // 2 if k >= 0 else -1 for k in s)


def arrays():
    result = []
    for n in range(5):
        for keys in itertools.combinations(range(8), n):
            for slots in itertools.permutations(range(4), n):
                state = [-1] * 4
                for k, p in zip(keys, slots):
                    state[p] = k
                result.append(tuple(state))
    return sorted(result)


def game(states, d=1):
    by_mask = defaultdict(list)
    positions = []
    for i, state in enumerate(states):
        p = {k: slot for slot, k in enumerate(state) if k >= 0}
        positions.append(p)
        by_mask[frozenset(p)].append(i)
    edges = []
    for i, p in enumerate(positions):
        requests = []
        keys = frozenset(p)
        for k in range(8):
            if k in keys:
                after = keys - {k}
                survivors = after
                action = ("delete", k)
            elif len(keys) < 4:
                after = keys | {k}
                survivors = keys
                action = ("insert", k)
            else:
                continue
            successors = [j for j in by_mask[after]
                          if sum(p[x] != positions[j][x] for x in survivors) <= d]
            requests.append((action, successors))
        edges.append(requests)
    return edges


def solve(states, edges, seed):
    ids = {s: i for i, s in enumerate(states)}
    fixed = {}
    for s in seed:
        v = project(s)
        assert v not in fixed or fixed[v] == s
        fixed[v] = s
    removed = {i: {"rank": 0, "seed": ids[fixed[project(s)]]}
               for i, s in enumerate(states)
               if project(s) in fixed and fixed[project(s)] != s}
    counts = [len(removed)]
    rank = 1
    while True:
        step = {}
        for i, requests in enumerate(edges):
            if i in removed:
                continue
            for action, targets in requests:
                if all(j in removed for j in targets):
                    step[i] = {"rank": rank, "action": action,
                               "targets": targets}
                    break
        if not step:
            break
        removed.update(step)
        counts.append(len(step))
        rank += 1
    seed_removed = sorted(ids[s] for s in seed if ids[s] in removed)
    # An independent local replay of deletion evidence, without the solver loop.
    for i, item in removed.items():
        if item["rank"] == 0:
            target = states[item["seed"]]
            assert target in seed and target != states[i]
            assert project(target) == project(states[i])
        else:
            got = next(t for a, t in edges[i] if a == item["action"])
            assert got == item["targets"]
            assert all(j in removed and removed[j]["rank"] < item["rank"]
                       for j in got)
    winning = set(range(len(states))) - set(removed)
    assert all(any(j in winning for j in t)
               for i in winning for _, t in edges[i])
    return {"states": len(states), "seed_states": len(seed),
            "state_requests": sum(map(len, edges)),
            "removed_by_rank": counts, "surviving": len(winning),
            "removed_seed_ids": seed_removed,
            "removed_seed_states": [states[i] for i in seed_removed],
            "verdict": "fixed_seed_nonextendible" if seed_removed else
                       "inconclusive_overapproximation_survives",
            "unrestricted_model_decided": False}, removed


if __name__ == "__main__":
    states = arrays()
    seed = seed_states()
    assert len(states) == 3393 and len(seed) == 48
    summary, _ = solve(states, game(states), seed)
    print(json.dumps(summary, indent=2))
