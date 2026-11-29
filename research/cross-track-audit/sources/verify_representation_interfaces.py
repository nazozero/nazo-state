#!/usr/bin/env python3
"""Exact small witnesses; no imported research checker or benchmark.

The safety-game recurrence is classical. The cycle witness extends the
already recorded #18 three-cycle obstruction; neither is a novelty claim.
"""

from itertools import permutations
import json


def winning_kernel(states, logical, actions, transitions):
    current = set(states)
    layers = [sorted(current)]
    while True:
        nxt = {
            p for p in current
            if all(
                any(q in current and logical[q] == target
                    for q in transitions.get((p, action), ()))
                for action, target in actions[logical[p]].items()
            )
        }
        if nxt == current:
            return sorted(nxt), layers
        current = nxt
        layers.append(sorted(current))


def main():
    states = ("A", "B", "C")
    logical = {"A": 0, "B": 0, "C": 1}
    actions = {0: {"flip": 1}, 1: {"flip": 0}}
    transitions = {("A", "flip"): ("C",), ("C", "flip"): ("B",)}
    assert set(logical.values()) == {0, 1}
    for state, targets in actions.items():
        for action, target in targets.items():
            assert any(logical[p] == state and logical[q] == target
                       for (p, a), qs in transitions.items() if a == action
                       for q in qs)
    kernel, layers = winning_kernel(states, logical, actions, transitions)
    assert kernel == []
    assert layers == [["A", "B", "C"], ["A", "C"], ["A"], []]
    transitions[("B", "flip")] = ("C",)
    repaired, _ = winning_kernel(states, logical, actions, transitions)
    assert repaired == list(states)

    cycles = []
    for n in range(3, 9):
        layouts = [p for p in permutations(range(n))
                   if all(p[i] in (i, (i + 1) % n) for i in range(n))]
        identity = tuple(range(n))
        rotation = tuple((i + 1) % n for i in range(n))
        assert set(layouts) == {identity, rotation}
        edges = []
        for p in layouts:
            for i in range(n):
                for j in range(i + 1, n):
                    q = list(p)
                    q[i], q[j] = q[j], q[i]
                    if tuple(q) in layouts:
                        edges.append([p, q])
        assert edges == []
        moved = sum(a != b for a, b in zip(identity, rotation))
        assert moved == n
        cycles.append({"n": n, "legal_layouts": layouts,
                       "legal_two_record_swaps": 0,
                       "minimum_completed_transition_record_changes": moved})
    print(json.dumps({
        "safety_game": {"static_surjection": True,
                        "every_logical_edge_has_a_physical_witness": True,
                        "elimination_layers": layers,
                        "winning_kernel": kernel,
                        "winning_kernel_after_one_edge_repair": repaired},
        "structural_zero_cycles": cycles,
        "scope": "Exact finite checks; general cycle argument is in the accompanying note."
    }, indent=2))


if __name__ == "__main__":
    main()
