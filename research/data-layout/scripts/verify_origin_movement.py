#!/usr/bin/env python3
"""Check the finite mask lemma; does not enumerate dictionary algorithms."""

import json


def verify(m):
    assert m >= 2
    all_slots = (1 << m) - 1
    capacity = m // 2
    witness_size = capacity + 1
    partial_pairs = 0
    completed_patterns = set()

    # Both homes must be able to represent a singleton. Unused slots are
    # permitted here and are explicitly assigned to side zero on completion.
    for allowed_zero in range(1, all_slots):
        complement = all_slots ^ allowed_zero
        allowed_one = complement
        while allowed_one:
            assert allowed_zero & allowed_one == 0
            partition_one = allowed_one
            partition_zero = all_slots ^ partition_one
            assert allowed_zero & ~partition_zero == 0
            assert allowed_one & ~partition_one == 0
            assert partition_zero and partition_one
            assert partition_zero | partition_one == all_slots
            assert partition_zero & partition_one == 0
            smaller = min(partition_zero.bit_count(), partition_one.bit_count())
            assert smaller <= capacity < witness_size
            completed_patterns.add(partition_one)
            partial_pairs += 1
            allowed_one = (allowed_one - 1) & complement

    pattern_count = (1 << m) - 2
    assert len(completed_patterns) == pattern_count
    assert partial_pairs == 3**m - 2 * 2**m + 1

    # Extremal pattern multiplicities below the stated threshold, followed by
    # one extra residue. This is a concrete witness for the counting step.
    multiplicities = {pattern: capacity for pattern in completed_patterns}
    universe_before_extra = sum(multiplicities.values())
    assert universe_before_extra == capacity * pattern_count
    repeated = (1 << capacity) - 1
    assert repeated in completed_patterns
    multiplicities[repeated] += 1
    repeated_count = multiplicities[repeated]
    partition_sizes = (m - repeated.bit_count(), repeated.bit_count())
    selected_home = min(range(2), key=partition_sizes.__getitem__)
    available_slots = partition_sizes[selected_home]
    assert repeated_count == witness_size > available_slots
    assert sum(multiplicities.values()) == universe_before_extra + 1

    # The static split supports all possible distributions of at most capacity
    # live keys. Residue identity is checked by exact scanning in each half.
    static_split = (capacity, m - capacity)
    count_distributions = 0
    for live in range(capacity + 1):
        for home_zero_count in range(live + 1):
            home_one_count = live - home_zero_count
            assert home_zero_count <= static_split[0]
            assert home_one_count <= static_split[1]
            count_distributions += 1

    return {
        "slots": m,
        "partial_pairs_checked": partial_pairs,
        "completed_patterns": pattern_count,
        "guaranteed_capacity_upper_bound": capacity,
        "sufficient_residue_universe": universe_before_extra + 1,
        "witness_distinct_residues": repeated_count,
        "witness_home": selected_home,
        "witness_allowed_slots": available_slots,
        "static_split_count_distributions_checked": count_distributions,
    }


def verify_two_runs(m):
    checks = 0

    def decode(slots, zero_count, one_count):
        result = {}
        for index, item in enumerate(slots):
            if index < zero_count:
                home = 0
            elif index >= m - one_count:
                home = 1
            else:
                assert item is None
                continue
            assert item is not None
            residue, payload = item
            assert payload == 42
            key = (home, residue)
            assert key not in result
            result[key] = index
        return result

    for zero_count in range(m + 1):
        for one_count in range(m - zero_count + 1):
            slots = [None] * m
            for q in range(zero_count):
                slots[q] = (q, 42)
            for q in range(one_count):
                slots[m - one_count + q] = (q, 42)
            before = decode(slots, zero_count, one_count)
            for key, index in before.items():
                after_slots = slots.copy()
                z, o = zero_count, one_count
                boundary = z - 1 if key[0] == 0 else m - o
                after_slots[index] = after_slots[boundary]
                after_slots[boundary] = None
                if key[0] == 0:
                    z -= 1
                else:
                    o -= 1
                after = decode(after_slots, z, o)
                assert set(after) == set(before) - {key}
                assert sum(after[k] != before[k] for k in after) <= 1
                checks += 1
            if zero_count + one_count < m:
                for home in (0, 1):
                    after_slots = slots.copy()
                    z, o = zero_count, one_count
                    new_key = (home, m + 1)
                    if home == 0:
                        after_slots[z] = (new_key[1], 42)
                        z += 1
                    else:
                        after_slots[m - o - 1] = (new_key[1], 42)
                        o += 1
                    after = decode(after_slots, z, o)
                    assert set(after) == set(before) | {new_key}
                    assert all(after[k] == before[k] for k in before)
                    checks += 1
    return checks


if __name__ == "__main__":
    print(
        json.dumps(
            {
                "scope": "finite combinatorial checks, not algorithm enumeration",
                "cases": [
                    {**verify(m), "two_run_transitions_checked": verify_two_runs(m)}
                    for m in (2, 4, 8)
                ],
            },
            indent=2,
        )
    )
