#!/usr/bin/env python3
"""Small independent controls; no candidate or inherited checker imports."""

from __future__ import annotations

import argparse
import hashlib
import itertools
import json
from pathlib import Path

from verify_histories import check


def decode(n, edges, cells, offset):
    labels = list(offset)
    for (a, b), value in zip(edges, cells):
        labels[a] ^= value
        labels[b] ^= value
    return labels


def exchange(a, b, call=0, response=9, identity="w"):
    return {"id": identity, "kind": "swap", "a": a, "b": b,
            "call": call, "return": response}


def read(v, value, call=3, response=4, identity="r"):
    return {"id": identity, "kind": "read", "vertex": v,
            "result": value, "call": call, "return": response}


def brute(history):
    """Factorial small reference, no memoized predecessor graph."""
    operations = history["operations"]
    for order in itertools.permutations(operations):
        positions = {op["id"]: i for i, op in enumerate(order)}
        if any(left["return"] < right["call"]
               and positions[left["id"]] > positions[right["id"]]
               for left in operations for right in operations):
            continue
        values = list(history["initial"])
        for op in order:
            if op["kind"] == "read":
                if values[op["vertex"]] != op["result"]:
                    break
            else:
                values[op["a"]], values[op["b"]] = values[op["b"]], values[op["a"]]
        else:
            return True
    return False


def oracle_controls():
    cases = 0
    for events in itertools.permutations(range(6)):
        if any(events[i] > events[i + 1] for i in (0, 2, 4)):
            continue
        for x, y in itertools.product((1, 2, 3), repeat=2):
            history = {"initial": [1, 2, 3], "operations": [
                exchange(0, 2, events[0], events[1]),
                read(0, x, events[2], events[3], "r0"),
                read(2, y, events[4], events[5], "r2"),
            ]}
            assert check(history)["linearizable"] == brute(history)
            cases += 1
    pending = {"initial": [1, 2, 3], "operations": [
        exchange(0, 2, response=None), read(0, 3),
    ]}
    assert check(pending)["linearizable"]
    pending["operations"][1]["result"] = 1
    assert check(pending)["linearizable"]
    pending["operations"][1]["result"] = 2
    assert not check(pending)["linearizable"]
    return {"factorial_reference_histories": cases, "pending_swap_controls": 3}


def controls():
    controls = []

    def save(name, initial, operations, physical):
        history = {"name": name, "initial": initial, "operations": operations}
        verdict = check(history)
        assert not verdict["linearizable"], name
        controls.append({"history": history, "physical_witness": physical,
                         "verdict": verdict})

    edges = [(0, 1), (1, 2)]
    initial = [1, 2, 3]
    old = [1, 3]
    new = [3, 1]
    delta = 2
    split = [3, 3]
    ghost = decode(3, edges, split, [0, 0, 0])
    assert ghost == [3, 0, 3]
    save("three_vertex_ghost", initial,
         [exchange(0, 2), read(1, ghost[1])],
         {"edges": edges, "old_cells": old, "split_cells": split,
          "decoded": ghost, "new_cells": new})

    # Moving the correction without the edge, or vice versa, changes the same
    # unchanged middle label. Both witnesses are derived directly here.
    for kind, cells, certificate in [
            ("edge_first", split, [0, 0]),
            ("metadata_first", old, [0, 1])]:
        result = decode(3, edges, cells, [0, 0, 0])
        for vertex in certificate:
            result[vertex] ^= delta
        assert result[1] == 0
        save(kind, initial, [exchange(0, 2), read(1, result[1])],
             {"edge_cells": cells, "certificate_vertices": certificate,
              "delta": delta, "exposed": result})

    edges5 = [(0, 1), (0, 2), (0, 3), (1, 4)]
    labels5 = [1, 2, 4, 8, 15]
    cells5 = [13, 4, 8, 15]
    assert decode(5, edges5, cells5, [0] * 5) == labels5
    changed5 = list(cells5)
    changed5[3] ^= 11
    changed5[1] ^= 11
    decoded5 = decode(5, edges5, changed5, [0] * 5)
    boundary5 = [v for v in range(5) if decoded5[v] != labels5[v]]
    assert boundary5 == [0, 1, 2, 4]
    assert decoded5 == [10, 9, 15, 8, 4]
    save("two_ended_four_residuals", labels5,
         [exchange(2, 4), read(0, decoded5[0])],
         {"edges": edges5, "old_cells": cells5, "partial_cells": changed5,
          "boundary": boundary5, "decoded": decoded5})

    # Sample edge 0 only before a complete repair, and edge 1 only after it.
    save("torn_completed_repair", initial,
         [read(1, old[0] ^ new[1], 0, 7), exchange(0, 2, 2, 5)],
         {"samples": [{"at": 1, "edge": 0, "value": old[0]},
                      {"at": 6, "edge": 1, "value": new[1]}],
          "all_samples_between_completed_repairs": True})

    # A modulo-two global phase appears equal after two *different* repairs.
    # Initial -> [3,2,1] -> [2,3,1]. Middle labels are only 2 or 3.
    final_cells = [2, 1]
    assert decode(3, edges, final_cells, [0, 0, 0]) == [2, 3, 1]
    save("wrapped_generation_aba", initial,
         [read(1, old[0] ^ final_cells[1], 0, 11),
          exchange(0, 2, 3, 4, "w0"), exchange(0, 1, 6, 7, "w1")],
         {"generation_modulus": 2, "generation_samples": [0, 0],
          "samples": [{"at": 2, "edge": 0, "value": old[0]},
                      {"at": 9, "edge": 1, "value": final_cells[1]}]})

    # Value-only double collect: 3 complete identical swaps, no raw sample
    # sees a partially installed representation. Both collects are [1,1].
    save("value_only_double_collect_aba", initial,
         [read(1, 0, 0, 12), exchange(0, 2, 2, 3, "w0"),
          exchange(0, 2, 5, 6, "w1"), exchange(0, 2, 8, 9, "w2")],
         {"samples": [{"at": 1, "edge": 0, "value": 1},
                      {"at": 4, "edge": 1, "value": 1},
                      {"at": 7, "edge": 0, "value": 1},
                      {"at": 10, "edge": 1, "value": 1}],
          "first_collect": [1, 1], "second_collect": [1, 1],
          "middle_label_at_every_completed_state": 2})

    # Each answer is individually possible during the write, but their real
    # time order makes a *single common* atomic-swap history impossible.
    save("two_label_inconsistent_commit", initial,
         [exchange(0, 2, 0, 9), read(0, 3, 2, 3, "r0"),
          read(2, 3, 5, 6, "r2")],
         {"individually_allowed": True,
          "forced_order_cycle": ["w", "r0", "r2", "w"]})

    # Edge-disjoint routes can still share a logical endpoint. Computing both
    # deltas from the same old labels is not a serializable pair of swaps.
    initial_multi = [1, 2, 4]
    final_multi = [1 ^ 3 ^ 5, 2 ^ 3, 4 ^ 5]
    assert final_multi == [7, 1, 1]
    save("edge_disjoint_stale_deltas", initial_multi,
         [exchange(0, 1, 0, 5, "w0"), exchange(0, 2, 1, 6, "w1"),
          read(0, final_multi[0], 7, 8)],
         {"edges": [(0, 1), (0, 2)], "stale_deltas": [3, 5],
          "final_labels": final_multi, "physical_routes_edge_disjoint": True,
          "logical_footprints_share_vertex": 0})

    # All ordered prefix residuals for the smallest nontrivial path lengths.
    prefix_count = 0
    for length in range(1, 7):
        for prefix in range(length + 1):
            degrees = [0] * (length + 1)
            for i in range(prefix):
                degrees[i] ^= 1
                degrees[i + 1] ^= 1
            expected = [0] * (length + 1)
            expected[0] ^= 1
            expected[prefix] ^= 1
            assert degrees == expected
            assert sum(degrees) <= 2
            prefix_count += 1

    positives = [
        {"name": "two_different_labels", "initial": initial, "operations": [
            exchange(0, 2, 0, 11), read(0, 1, 2, 3, "r0"),
            read(2, 1, 7, 8, "r2")]},
        {"name": "paused_across_successive_repairs", "initial": initial,
         "operations": [read(1, 3, 0, 10), exchange(0, 2, 2, 3, "w0"),
                        exchange(0, 1, 5, 6, "w1")]},
    ]
    for positive in positives:
        assert check(positive)["linearizable"]
        damaged = json.loads(json.dumps(positive))
        next(op for op in damaged["operations"] if op["kind"] == "read")["result"] = 99
        assert not check(damaged)["linearizable"]
    return {"negative_controls": controls, "positive_histories": positives,
            "prefix_residual_states": prefix_count,
            "oracle_controls": oracle_controls()}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", type=Path)
    args = parser.parse_args()
    receipt = {"schema": 1, "fixed_parent": "e4743a0748e783bebbd7746edddb78c878ee7ef4",
               "scope": "independent smallest algebraic and abstract-history controls",
               **controls()}
    receipt["source_sha256"] = {path.name: hashlib.sha256(path.read_bytes()).hexdigest()
                                for path in (Path(__file__), Path(__file__).with_name("verify_histories.py"))}
    output = json.dumps(receipt, indent=2) + "\n"
    if args.out:
        args.out.write_text(output)
    else:
        print(output, end="")


if __name__ == "__main__":
    main()
