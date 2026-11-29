#!/usr/bin/env python3
"""Independent observation-first reconstruction of the finite theorem scopes."""
import hashlib
from itertools import product
import json
from pathlib import Path


def main():
    root = Path(__file__).resolve().parents[1]
    expected = json.loads((root / 'audit/foundations-finite.json').read_text())
    concrete_count = fiber_count = 0
    for source in product(range(2), repeat=3):
        for destination in product(range(2), repeat=3):
            for lower in product(range(5), repeat=2):
                compatible = [state for state in product(range(5), repeat=3)
                              if all(state[i] >= lower[source[i]] for i in range(3))]
                assert compatible
                observed_optimum = []
                formula = []
                for group in range(2):
                    indices = [i for i in range(3) if destination[i] == group]
                    observed_optimum.append(min((min((state[i] for i in indices), default=4)
                                                 for state in compatible), default=4))
                    formula.append(min((lower[source[i]] for i in indices), default=4))
                assert observed_optimum == formula
                concrete_count += len(compatible)
                fiber_count += 1
    assert concrete_count == expected['counts']['transport_concrete_states'] == 57600
    assert fiber_count == expected['counts']['transport_observation_fibers'] == 1600

    def encode(t, anchor):
        return 7 if t is None else min(6, max(0, t - anchor))

    transfers = compatible_deadlines = 0
    for source_anchor in range(-2, 3):
        for destination_anchor in range(-2, 3):
            for bound in range(8):
                states = [t for t in [*range(-8, 17), None] if encode(t, source_anchor) >= bound]
                optimum = min(encode(t, destination_anchor) for t in states)
                claimed = bound if bound in {0, 7} else encode(source_anchor + bound, destination_anchor)
                assert optimum == claimed
                compatible_deadlines += len(states)
                transfers += 1
    assert transfers == expected['counts']['anchor_transfer_states'] == 200
    assert compatible_deadlines == expected['counts']['compatible_deadline_checks'] == 2850

    # The counterexample requires a later destination anchor. A naive raw copy
    # overstates its destination lower bound, whereas the proven conversion is 0.
    native_deadline, a, b, gate = 3, 0, 100, 3
    assert encode(native_deadline, a) >= gate
    assert encode(native_deadline, b) == 0 < gate

    boundary_count = 0
    for bits, stride in product([16, 32, 64], [4, 8, 64, 128, 16384]):
        maximum = (2 ** (bits - 1) - 1) // stride
        for cell in sorted(set([0, maximum - 1])):
            for slot in range(4):
                encoded = cell * 4 + slot + 1
                assert 1 <= encoded <= 2 ** (bits - 1) - 1
                assert divmod(encoded - 1, 4) == (cell, slot)
                boundary_count += 1
    assert boundary_count == expected['counts']['coordinate_boundary_checks'] == 116
    original_checker = root / 'theory/check_foundations.py'
    assert hashlib.sha256(original_checker.read_bytes()).hexdigest() == expected['checker_sha256']
    data = {
        'reviewer': 'lookup_controls; non-author of FOUNDATIONS.md and its checker',
        'method': 'Observation-first concrete-state enumeration; mathematical review remains separate',
        'counts': {'transport_observation_fibers': fiber_count, 'transport_concrete_states': concrete_count,
                   'anchor_transfer_states': transfers, 'compatible_deadline_checks': compatible_deadlines,
                   'coordinate_boundary_checks': boundary_count},
        'foundation_sha256': hashlib.sha256((root / 'theory/FOUNDATIONS.md').read_bytes()).hexdigest(),
        'author_checker_sha256': expected['checker_sha256'],
        'independent_checker_sha256': hashlib.sha256(Path(__file__).read_bytes()).hexdigest(),
        'all_checks_passed': True,
        'scope': 'Finite scalar specification only; no engine timing, proof kernel or originality certification',
    }
    output = root / 'audit/foundations-independent.json'
    output.write_text(json.dumps(data, indent=2) + '\n')
    print(json.dumps(data, indent=2))


if __name__ == '__main__':
    main()
