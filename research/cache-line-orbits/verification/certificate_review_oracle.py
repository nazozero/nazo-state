#!/usr/bin/env python3
"""Independent endpoint oracle for the region-certificate source review.

This does not compile or execute Rust, model CPU cycles, or verify native
addresses. It enumerates every admitted successor, without using the Rust
move executor, to check the additional minimum-changed-survivors property.
"""

import hashlib
import itertools
import json
from pathlib import Path


ROOT = Path(__file__).resolve().parents[1]


def representations(keys, flag):
    keys = tuple(sorted(keys))
    if not keys:
        yield (None,) * 4
    elif len(keys) == 1:
        state = [None] * 4
        state[int(flag)] = keys[0]
        yield tuple(state)
    else:
        for order in itertools.permutations(keys):
            if (order[0] < order[1]) == flag:
                yield order + (None,) * (4 - len(keys))


def changed_survivors(before, after):
    return sum(
        after.index(key) != position
        for position, key in enumerate(before)
        if key is not None and key in after
    )


def symbolic_controller(before, flag, operation, argument):
    state = list(before)
    live = [key for key in before if key is not None]
    count = len(live)
    if operation == "flag":
        if argument != flag:
            if count == 1:
                state = [None] * 4
                state[int(argument)] = live[0]
            elif count >= 2:
                state[0], state[1] = state[1], state[0]
        return tuple(state), argument
    if operation == "insert":
        if argument in live or count == 4:
            return before, flag
        if count == 0:
            state[int(flag)] = argument
        elif count == 1:
            # Construct the final ordered pair directly, without simulating
            # vacancies or using the implementation's XOR branch.
            pair = sorted([live[0], argument], reverse=not flag)
            state = pair + [None, None]
        else:
            state[count] = argument
        return tuple(state), flag
    assert operation == "remove"
    if argument not in live:
        return before, flag
    hole = state.index(argument)
    state[hole] = None
    if count == 1:
        return (None,) * 4, flag
    if count == 2:
        survivor = next(key for key in state if key is not None)
        state = [None] * 4
        state[int(flag)] = survivor
    elif hole != count - 1:
        # Logical tail-fill followed by pair orientation describes the final
        # endpoint. It intentionally is not the fused Rust vacancy executor.
        state[hole] = state[count - 1]
        state[count - 1] = None
        if (state[0] < state[1]) != flag:
            state[0], state[1] = state[1], state[0]
    return tuple(state), flag


def main():
    checks = 0
    states = 0
    endpoint_candidates = 0
    histograms = {op: {str(i): 0 for i in range(3)} for op in ["insert", "remove", "flag"]}
    tight_examples = {}
    labels = tuple(range(5))
    for count in range(5):
        for keys in itertools.combinations(labels, count):
            for flag in (False, True):
                for before in representations(keys, flag):
                    states += 1
                    requests = [("flag", False), ("flag", True)]
                    requests += [(op, key) for op in ("insert", "remove") for key in range(6)]
                    for operation, argument in requests:
                        after, next_flag = symbolic_controller(before, flag, operation, argument)
                        expected = set(keys)
                        if operation == "insert" and count < 4:
                            expected.add(argument)
                        elif operation == "remove":
                            expected.discard(argument)
                        successors = tuple(representations(expected, next_flag))
                        assert after in successors, (before, flag, operation, argument, after)
                        endpoint_candidates += len(successors)
                        actual = changed_survivors(before, after)
                        optimum = min(changed_survivors(before, candidate) for candidate in successors)
                        assert actual == optimum, (before, flag, operation, argument, actual, optimum)
                        histograms[operation][str(actual)] += 1
                        if actual and f"{operation}_{actual}" not in tight_examples:
                            tight_examples[f"{operation}_{actual}"] = {
                                "before": before, "flag": flag, "argument": argument,
                                "after": after, "next_flag": next_flag,
                            }
                        checks += 1
    assert states == 212
    assert checks == 2968
    result = {
        "scope": "symbolic endpoint enumeration, not Rust execution or hardware timing",
        "slots": 4,
        "initial_labels": labels,
        "request_labels": list(range(6)),
        "admitted_initial_states": states,
        "checked_requests": checks,
        "enumerated_legal_successors": endpoint_candidates,
        "all_controller_endpoints_minimize_changed_survivors": True,
        "minimum_changed_survivor_histograms": histograms,
        "tight_examples": tight_examples,
        "sha256": {
            str(path.relative_to(ROOT)): hashlib.sha256(path.read_bytes()).hexdigest()
            for path in [Path(__file__).resolve(), ROOT / "prototype/src/certificate_cell.rs"]
        },
    }
    destination = ROOT / "results/certificate-review-oracle.json"
    destination.write_text(json.dumps(result, indent=2) + "\n")
    print(json.dumps({key: value for key, value in result.items() if key != "tight_examples"}))


if __name__ == "__main__":
    main()
