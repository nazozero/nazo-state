#!/usr/bin/env python3
"""Enumerate reservation/publication/retirement interleavings, without traffic.

All modeled operations are SC, as in the candidate. This checks the aggregate
source invariant, not the complete Rust memory model or original park protocol.
"""
import collections
import itertools
import json


def explore(initial, programs, mutant=None):
    # A program is (set|cancel, field, new value|expected generation).
    start = (tuple(initial), sum(bool(x) for x in initial),
             (0,) * len(programs), (0,) * len(programs))
    queue = collections.deque([(start, ())])
    seen = {start}
    completed = violations = 0
    witness = None
    while queue:
        (fields, count, pcs, old), trace = queue.popleft()
        if count < sum(bool(x) for x in fields):
            violations += 1
            if witness is None:
                witness = {"fields": fields, "count": count, "trace": trace}
        if all(pc == 3 for pc in pcs):
            completed += 1
            if mutant is None:
                assert count == sum(bool(x) for x in fields)
            continue
        for actor, (kind, field, value) in enumerate(programs):
            pc = pcs[actor]
            if pc == 3:
                continue
            fs, os, ps, n = list(fields), list(old), list(pcs), count
            if kind == "set":
                if pc == 0:
                    reserve = value != 0
                    if mutant == "reuse_old_reservation" and fs[field] != 0:
                        reserve = False
                    n += int(reserve)
                    event = "reserve"
                elif pc == 1:
                    os[actor], fs[field] = fs[field], value
                    event = "replace"
                else:
                    n -= int(os[actor] != 0)
                    if mutant == "clear_shared_marker" and os[actor] != 0:
                        n = 0
                    event = "retire_replaced"
            else:
                if pc == 0:
                    event = "before_cas"
                elif pc == 1:
                    os[actor] = int(fs[field] == value and value != 0)
                    if fs[field] == value:
                        fs[field] = 0
                    event = "conditional_clear"
                else:
                    n -= os[actor]
                    if mutant == "clear_shared_marker" and os[actor]:
                        n = 0
                    event = "retire_cleared"
            ps[actor] += 1
            state = tuple(fs), n, tuple(ps), tuple(os)
            if state not in seen:
                seen.add(state)
                queue.append((state, trace + ((actor, event),)))
    return {"states": len(seen), "completed_states": completed,
            "violating_states": violations, "first_counterexample": witness}


def main():
    cases = []
    for initial in itertools.product((0, 1), repeat=2):
        for field in (0, 1):
            for value in (0, 1, 2):
                programs = (("set", 0, 2), ("set", field, value), ("cancel", 0, 1))
                result = explore(initial, programs)
                assert result["violating_states"] == 0
                cases.append({"initial": initial, "programs": programs, **result})
    negatives = {}
    for mutant in ("clear_shared_marker", "reuse_old_reservation"):
        result = explore((1, 0), (("set", 0, 2), ("cancel", 0, 1)), mutant)
        assert result["violating_states"] > 0
        negatives[mutant] = result
    print(json.dumps({"scope": __doc__, "cases": cases, "negative_controls": negatives,
                      "cases_passed": len(cases),
                      "states_checked": sum(x["states"] for x in cases)},
                     indent=2, sort_keys=True))


if __name__ == "__main__":
    main()
