#!/usr/bin/env python3
"""Exhaustive finite certificate for MARKED_GRAVER_RECOURSE.md.

No external checker/solver or original research code is imported. This does
not compute a full Graver basis or experimentally prove stabilization.
"""
from itertools import product
import json


def kernel(z):
    return (all(a + b - r == 0 for a, b, r in z)
            and sum(a - r for a, _, r in z) == 0
            and sum(b for _, b, _ in z) == 0)


def conformal(h, z):
    return all(a * b >= 0 and abs(a) <= abs(b)
               for hb, zb in zip(h, z) for a, b in zip(hb, zb))


def minimal_kernel(z):
    flat = [v for block in z for v in block]
    support = [i for i, v in enumerate(flat) if v]
    for mask in range(1, (1 << len(support)) - 1):
        candidate = [0] * len(flat)
        for bit, pos in enumerate(support):
            if mask & (1 << bit):
                candidate[pos] = flat[pos]
        blocks = list(zip(candidate[::3], candidate[1::3], candidate[2::3]))
        if kernel(blocks):
            return False
    return True


def main():
    reports = []
    example = None
    for n in range(1, 6):
        requests = pairs = rejected = max_blocks = 0
        for old_a in product((0, 1), repeat=n):
            old = [(a, 1-a) for a in old_a]
            for j in range(n):
                targets = []
                for bits in product((0, 1), repeat=n-1):
                    it = iter(bits)
                    new = [(1, 1) if i == j else (lambda a: (a, 1-a))(next(it))
                           for i in range(n)]
                    if (sum(a for a, _ in new) == sum(old_a) + 1
                            and sum(b for _, b in new) == n - sum(old_a)):
                        targets.append(new)
                if not targets:
                    rejected += 1
                    continue
                requests += 1
                for target in targets:
                    z = [(a-c, b-d, int(i == j))
                         for i, ((a,b), (c,d)) in enumerate(zip(target, old))]
                    assert kernel(z)
                    candidates = []
                    for new in targets:
                        h = [(a-c, b-d, int(i == j))
                             for i, ((a,b), (c,d)) in enumerate(zip(new, old))]
                        if conformal(h, z):
                            candidates.append(h)
                    h = min(candidates, key=lambda v: sum(abs(x) for b in v for x in b))
                    assert kernel(h) and minimal_kernel(h)
                    assert h[j][2] == 1 and sum(r for _, _, r in h) == 1
                    result = [(a+da, b+db) for (a,b), (da,db,_) in zip(old,h)]
                    assert all(0 <= v <= 1 for b in result for v in b)
                    assert all(a+b == 1+int(i == j) for i,(a,b) in enumerate(result))
                    assert sum(a for a,_ in result) == sum(old_a)+1
                    assert sum(b for _,b in result) == n-sum(old_a)
                    blocks = sum(bool(a or b) for a,b,_ in h)
                    assert blocks <= 2
                    max_blocks = max(max_blocks, blocks)
                    if blocks == 2 and example is None:
                        example = {"N": n, "old": old, "request_block": j,
                                   "chosen_target": target, "marked_graver_move": h,
                                   "direct_post_state": result}
                    pairs += 1
        reports.append({"N": n, "admitted_requests": requests,
                        "infeasible_requests": rejected,
                        "old_request_target_cases": pairs,
                        "max_changed_data_blocks": max_blocks})
    assert example is not None
    path_controls = []
    for n in range(1, 9):
        post = [dest for dest in product(*[(i, i+1) for i in range(n)])
                if 0 not in dest and len(set(dest)) == n]
        assert post == [tuple(range(1, n+1))]
        moved = sum(i != slot for i, slot in enumerate(post[0]))
        assert moved == n
        path_controls.append({"old_keys": n, "new_key_pinned_slot": 0,
                              "unique_post_destinations": post[0],
                              "old_keys_moved": moved})
    # An operation that only shrinks a box is NOT represented by c=d=0.
    old, target = (1, 0, 0), (0, 1, 1)
    marked = (0, 0, 1)
    assert sum(old[:2]) == sum(target[:2]) == 1
    assert old[0] + marked[0] > 0 and target[0] == 0
    print(json.dumps({"status": "passed", "reports": reports,
                      "two_block_example": example,
                      "growing_identity_path_negative_control": path_controls,
                      "changed_box_negative_control": {
                          "local_matrix": [1, 1, 0], "old": old, "target": target,
                          "marked_kernel_element": marked,
                          "new_upper_bound_first_coordinate": 0,
                          "marked_move_violates_new_bound": True},
                      "scope": "All binary old states and feasible targets for N<=5; full Graver basis not computed."}, indent=2))


if __name__ == "__main__":
    main()
