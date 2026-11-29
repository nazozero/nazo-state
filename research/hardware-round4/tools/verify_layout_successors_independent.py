#!/usr/bin/env python3
"""Independent forward-move search for the four-slot line-cost audit.

Freeze: all exact IDs 0..7, all rank-lifted 79-family states, every legal
insert/delete, zero to two individual survivor moves into a vacancy.
No imported producer functions; no performance measurements.
"""
import ast
import hashlib
import itertools
import json
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SOURCE = ROOT / "harness/src/layouts/family.rs"


def normalized(state):
    values = sorted({value >> 1 for value in state if value >= 0})
    ordinal = {value: i for i, value in enumerate(values)}
    return tuple(-1 if value < 0 else (ordinal[value >> 1] << 1) | (value & 1)
                 for value in state)


def main():
    text = SOURCE.read_text()
    matrix = text[text.index("= [") + 2:text.rindex("];") + 1]
    family = set(map(tuple, ast.literal_eval(matrix)))
    assert len(family) == 79
    projected = {}
    for state in family:
        visible = tuple(value >> 1 if value >= 0 else -1 for value in state)
        assert visible not in projected
        projected[visible] = state
    accepted = {state for state in itertools.product(range(-1, 8), repeat=4)
                if len([v for v in state if v >= 0]) == len({v for v in state if v >= 0})
                and normalized(state) in family}
    requests = 0
    candidate_count = 0
    forward_states = 0
    for before in sorted(accepted):
        present = {v for v in before if v >= 0}
        for key in range(8):
            deletion = key in present
            if not deletion and -1 not in before:
                continue
            survivor = present - {key} if deletion else present
            target = survivor if deletion else survivor | {key}
            initial = tuple(-1 if deletion and v == key else v for v in before)
            distance = {initial: 0}
            frontier = [initial]
            for depth in range(2):
                following = []
                for state in frontier:
                    for src in range(4):
                        if state[src] not in survivor:
                            continue
                        for dst in range(4):
                            if state[dst] != -1:
                                continue
                            next_state = list(state)
                            next_state[src], next_state[dst] = -1, state[src]
                            next_state = tuple(next_state)
                            if next_state not in distance:
                                distance[next_state] = depth + 1
                                following.append(next_state)
                frontier = following
            forward_states += len(distance)
            found = {}
            for partial, moves in distance.items():
                completions = [partial] if deletion else [
                    partial[:hole] + (key,) + partial[hole + 1:]
                    for hole in range(4) if partial[hole] == -1]
                for after in completions:
                    if after in accepted:
                        found[after] = min(moves, found.get(after, 3))
            # Separate endpoint predicate, matching the claimed safe-successor grammar.
            endpoints = {}
            for after in set(itertools.permutations(tuple(sorted(target)) + (-1,) * (4 - len(target)))):
                if after not in accepted:
                    continue
                shifts = [(before.index(v), after.index(v)) for v in survivor
                          if before.index(v) != after.index(v)]
                if len(shifts) <= 2 and not (
                        len(shifts) == 2 and shifts[0][0] == shifts[1][1]
                        and shifts[0][1] == shifts[1][0]):
                    endpoints[after] = len(shifts)
            assert found == endpoints and found
            requests += 1
            candidate_count += len(found)
    assert (len(accepted), requests, candidate_count) == (273, 1704, 2364)
    before = (0, 3, 2, 1)
    after_one = (1, 3, 2, -1)
    after_two = (2, -1, 3, 1)
    assert all(state in accepted for state in (before, after_one, after_two))
    def byte_lines(after):
        changed = [i for i in range(4) if before[i] != after[i]]
        return sorted({byte // 64 for i in changed for byte in range(40 * i, 40 * (i + 1))})
    assert byte_lines(after_one) == [0, 1, 2]
    assert byte_lines(after_two) == [0, 1]
    report = {
        "kind": "independent_forward_vacancy_move_search",
        "checker_sha256": hashlib.sha256(Path(__file__).read_bytes()).hexdigest(),
        "family_sha256": hashlib.sha256(SOURCE.read_bytes()).hexdigest(),
        "normalized_family": len(family), "unique_visible_decoders": len(projected),
        "concrete_states": len(accepted), "requests": requests,
        "reachable_safe_endpoints": candidate_count,
        "forward_partial_states_across_requests": forward_states,
        "max_individual_moves": 2,
        "counterexample": {
            "before": before, "deleted_exact_key": 0,
            "declared_slot_bytes": 40, "declared_block_bytes": 64, "base_offset": 0,
            "one_move": {"trace": [[3, 0]], "after": after_one, "full_slot_line_envelope": byte_lines(after_one)},
            "two_moves": {"trace": [[2, 0], [1, 2]], "after": after_two, "full_slot_line_envelope": byte_lines(after_two)},
        },
        "hardware_measurement": False,
        "scope": "Exact finite keys and homes, sequential vacancy transfers, full-slot geometric envelope only. No instruction/store/cache-miss/coherence or long-horizon optimum claim.",
    }
    print(json.dumps(report, indent=2, sort_keys=True))


if __name__ == "__main__":
    main()
