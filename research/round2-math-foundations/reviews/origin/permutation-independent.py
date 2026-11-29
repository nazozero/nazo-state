#!/usr/bin/env python3
"""Independent exact-key/slot check of the fixed 48-state subsystem witness."""
import hashlib
import json
import pathlib
import sys

source = pathlib.Path(sys.argv[1])
data = json.loads(source.read_text())["witness"]
full = data["full_residue_to_position_by_h"]
faces = data["face_placeholder_to_position"]
states = {}
full_keys = {}
face_keys = {}

def add(positions, homes, missing=None):
    assert sorted(positions) == list(range(4))
    exact = [-1] * 4
    for q, position in enumerate(positions):
        if q != missing:
            exact[position] = 2 * q + ((homes >> q) & 1)
    exact = tuple(exact)
    projection = tuple(-1 if k < 0 else k // 2 for k in exact)
    assert projection not in states
    states[projection] = exact
    return exact

for h, positions in enumerate(full):
    full_keys[h] = add(positions, h)
for q, rows in enumerate(faces):
    for i, positions in enumerate(rows):
        bits = [(i >> j) & 1 for j in range(3)]
        h = sum(bit << r for bit, r in zip(bits, [r for r in range(4) if r != q]))
        face_keys[q, h] = add(positions, h, q)

assert len(states) == 48
transitions = []
for h, before in full_keys.items():
    for q in range(4):
        after = face_keys[q, h & ~(1 << q)]
        removed = 2 * q + ((h >> q) & 1)
        present = set(before)
        survivors = set(after) - {-1}
        assert present - {removed} == survivors
        moved = [k for k in survivors if before.index(k) != after.index(k)]
        assert len(moved) <= 1
        # The sole survivor can move into the hole just created by deletion.
        if moved:
            assert after.index(moved[0]) == before.index(removed)
        transitions.append({"home_bits": h, "missing_residue": q, "survivor_moves": len(moved)})

print(json.dumps({
    "kind": "independent exact-key/slot replay, no group formula or SAT solver",
    "source_sha256": hashlib.sha256(source.read_bytes()).hexdigest(),
    "visible_arrays": len(states), "full_states": len(full_keys),
    "face_states": len(face_keys), "checked_incidences": len(transitions),
    "directed_delete_and_reverse_insert_transitions": 2 * len(transitions),
    "max_survivor_moves": max(t["survivor_moves"] for t in transitions),
    "full_model_decided": False, "incidences": transitions,
}, indent=2))
