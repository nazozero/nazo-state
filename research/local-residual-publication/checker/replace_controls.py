#!/usr/bin/env python3
"""Factorial reference controls for the newly added replacement specification."""

import argparse
import hashlib
import itertools
import json
from pathlib import Path

from verify_histories import check


def brute(history):
    for order in itertools.permutations(history["operations"]):
        rank = {op["id"]: index for index, op in enumerate(order)}
        if any(before["return"] < after["call"] and rank[before["id"]] > rank[after["id"]]
               for before in order for after in order):
            continue
        values = list(history["initial"])
        for op in order:
            if op["kind"] == "replace":
                values[op["vertex"]] = op["new_value"]
            elif values[op["vertex"]] != op["result"]:
                break
        else:
            return True
    return False


def controls():
    count = 0
    for events in itertools.permutations(range(6)):
        if any(events[i] >= events[i + 1] for i in (0, 2, 4)):
            continue
        for first, second in itertools.product((1, 2, 3), repeat=2):
            history = {"initial": [1, 2], "operations": [
                {"id": "w", "kind": "replace", "vertex": 0, "new_value": 3,
                 "call": events[0], "return": events[1]},
                {"id": "r0", "kind": "read", "vertex": 0, "result": first,
                 "call": events[2], "return": events[3]},
                {"id": "r1", "kind": "read", "vertex": 1, "result": second,
                 "call": events[4], "return": events[5]},
            ]}
            assert check(history)["linearizable"] == brute(history), history
            count += 1
    pending = {"initial": [1, 2], "operations": [
        {"id": "w", "kind": "replace", "vertex": 0, "new_value": 3, "call": 0, "return": None},
        {"id": "r", "kind": "read", "vertex": 0, "result": 3, "call": 1, "return": 2},
    ]}
    assert check(pending)["linearizable"]
    pending["operations"][1]["result"] = 1
    assert check(pending)["linearizable"]
    pending["operations"][1]["result"] = 2
    assert not check(pending)["linearizable"]
    fixture = {"name": "visible_replacement_fixture", "initial": [1, 2, 3], "operations": [
        {"id": "w0", "kind": "replace", "vertex": 0, "new_value": 4, "call": 1, "return": 5},
        {"id": "r0", "kind": "read", "vertex": 0, "result": 4, "call": 2, "return": 6},
        {"id": "w1", "kind": "replace", "vertex": 1, "new_value": 5, "call": 7, "return": 10},
        {"id": "r1", "kind": "read", "vertex": 1, "result": 5, "call": 8, "return": 11},
    ]}
    assert check(fixture)["linearizable"]
    no_op = {"name": "replacement_noop", "initial": [1], "operations": [
        {"id": "w", "kind": "replace", "vertex": 0, "new_value": 1, "call": 0, "return": 3},
        {"id": "r", "kind": "read", "vertex": 0, "result": 1, "call": 1, "return": 2},
    ]}
    assert check(no_op)["linearizable"]
    return {"factorial_reference_histories": count, "pending_replacement_controls": 3,
            "no_op_control": no_op, "fixture": fixture,
            "index_mapping": "fixture contains visible coordinates only; prototype internal vertex = exported vertex + 1"}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", type=Path)
    args = parser.parse_args()
    receipt = {"schema": 1, "scope": "independent reference for direct scalar replacement histories",
               **controls(), "source_sha256": {
                   path.name: hashlib.sha256(path.read_bytes()).hexdigest()
                   for path in (Path(__file__), Path(__file__).with_name("verify_histories.py"))}}
    text = json.dumps(receipt, indent=2) + "\n"
    if args.out:
        args.out.write_text(text)
    else:
        print(text, end="")


if __name__ == "__main__":
    main()
