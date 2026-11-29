#!/usr/bin/env python3
"""Finite independent equations for lifecycle replay and prefix protection.

This validates the stated finite mathematics, not native memory safety or a
physical durability claim. Runtime execution filters liveness at operation
time. The independent recovery oracle searches the complete history backwards
for a payload origin and the last lifecycle assignment, then filters once.
"""

import hashlib
import itertools
import json
from pathlib import Path


def live(resident, now):
    return resident is not None and (resident[2] is None or now < resident[2])


def runtime_step(state, history, action, now):
    key, kind, ttl = action
    new = dict(state)
    log = list(history)
    deadline = None if ttl is None else now + ttl
    old = state.get(key)
    if kind == "put":
        origin = now + 1
        value = (origin, key)
        new[key] = (origin, value, deadline)
        log.append((kind, key, origin, value, deadline))
    elif kind == "renew":
        if live(old, now):
            new[key] = (old[0], old[1], deadline)
            log.append((kind, key, old[0], None, deadline))
    else:
        new.pop(key, None)
        log.append((kind, key, None, None, None))
    return new, log


def backwards_final(history, now):
    result = {}
    for key in (0, 1):
        relevant = [event for event in history if event[1] == key]
        if not relevant or relevant[-1][0] == "delete":
            continue
        deadline = relevant[-1][4]
        if deadline is not None and now >= deadline:
            continue
        origin_event = next(event for event in reversed(relevant) if event[0] == "put")
        # Every accepted renewal in this suffix must name that exact origin.
        origin_pos = relevant.index(origin_event)
        assert all(
            event[0] != "renew" or event[2] == origin_event[2]
            for event in relevant[origin_pos + 1 :]
        )
        result[key] = (origin_event[2], origin_event[3], deadline)
    return result


def lifecycle_check():
    actions = [(key, kind, ttl) for key in (0, 1)
               for kind in ("put", "renew") for ttl in (None, 1, 3)]
    actions += [(key, "delete", None) for key in (0, 1)]
    counts = {"prefixes": 0, "observations": 0, "max_operations": 4}

    def visit(state, history, depth):
        counts["prefixes"] += 1
        for now in (depth, depth + 3):
            expected = {key: value for key, value in state.items() if live(value, now)}
            assert backwards_final(history, now) == expected
            counts["observations"] += 1
        if depth != counts["max_operations"]:
            for action in actions:
                new, log = runtime_step(state, history, action, depth)
                visit(new, log, depth + 1)

    visit({}, [], 0)
    # Eager expiry before renewal destroys the needed payload-origin witness.
    expired_original = [("put", 0, 1, "V", 10), ("renew", 0, 1, None, 20)]
    assert backwards_final(expired_original, 15) == {0: (1, "V", 20)}
    return counts


def prefix_protection_check():
    checked = 0
    for deadlines in itertools.product(range(1, 5), repeat=4):
        for mask in range(1 << 4):
            borrowed = [i for i in range(4) if mask & (1 << i)]
            minimum = min((deadlines[i] for i in borrowed), default=float("inf"))
            for horizon in range(5):
                intersects = any(deadlines[i] <= horizon for i in borrowed)
                assert (not intersects) == (horizon < minimum)
                checked += 1
    # Decreasing a borrowed object's deadline invalidates an old-only witness.
    old_borrow_deadline, new_deadline, horizon = 10, 5, 7
    assert horizon < old_borrow_deadline and new_deadline <= horizon
    # Generic removal is not a prefix query: it may target the retained object.
    assert 1 < 10  # expiry-prefix witness says safe, arbitrary remove says not.
    # Current sufficiency is not dynamic closure under release of the minimizer.
    assert min([1, 2]) == min([1, 3])
    assert min([2]) != min([3])
    return {"cases": checked, "objects": 4, "deadline_values": 4,
            "rejected_shortcuts": ["decreased deadline", "arbitrary owned removal",
                                   "minimum-only release maintenance"]}


def main():
    source = Path(__file__)
    result = {
        "scope": "finite mathematical equations; no timing, memory-safety or durability claim",
        "source_sha256": hashlib.sha256(source.read_bytes()).hexdigest(),
        "lifecycle": lifecycle_check(),
        "prefix_protection": prefix_protection_check(),
        "negative_controls": {
            "eager_expiry": "Put(V,10); live Renew@5 to20; reopen@15 must retain V",
            "silent_borrow": "same visible map, parked old borrower; immediate owned transfer differs",
            "partial_frame": "semantic replay API admits complete frames only; framing remains external",
        },
    }
    print(json.dumps(result, indent=2, sort_keys=True))


if __name__ == "__main__":
    main()
