#!/usr/bin/env python3
"""Targeted peer-review attempts, not a repeated exhaustive test matrix."""
import hashlib
import json
from pathlib import Path
import re
import subprocess
import sys

HERE = Path(__file__).resolve().parent
ORBITS = HERE.parent / "orbits"


def digest(raw):
    return hashlib.sha256(raw).hexdigest()


def main():
    candidate = ORBITS / "rank-two-vacancy-candidate.json"
    family = [tuple(s) for s in json.loads(candidate.read_text())["selected_normalized_exact_states"]]
    rust_table = ORBITS / "rank_two_family.rs"
    table_text = rust_table.read_text()
    declaration = re.search(r"\b(static|const) FAMILY:\s*\[\[i8; 4\]; 79\]", table_text)
    assert declaration and declaration.group(1) == "static"
    parsed = [tuple(map(int, line.split(","))) for line in re.findall(r"^\s*\[([^\]]+)\],$", table_text, re.M)]
    assert parsed == family and len(family) == 79
    decoder = {tuple(-1 if k < 0 else k // 2 for k in s): s for s in family}
    assert len(decoder) == len(family)

    def decode(cells):
        residues = sorted({q for q, _ in cells if q is not None})
        visible = tuple(-1 if q is None else residues.index(q) for q, _ in cells)
        assignment = decoder[visible]
        return {(q, assignment[i] & 1): (i, value) for i, (q, value) in enumerate(cells) if q is not None}

    maximum = (1 << 64) - 1
    three = next(s for s in family if sum(k >= 0 for k in s) == 3 and len({k // 2 for k in s if k >= 0}) == 3)
    singleton = next(s for s in family if sum(k >= 0 for k in s) == 1)
    full = next(s for s in family if -1 not in s)
    specs = []

    def add(name, state, labels, action, key):
        cells = [(None, None) if k < 0 else (labels[k // 2], 1000 + k) for k in state]
        before = decode(cells)
        encoded = ",".join("_" if q is None else f"{q}:{v}" for q, v in cells)
        specs.append((name, f"{encoded} {action} {key[1]} {key[0]} 99999", cells, before, action, key))

    smallest = next(k for k in three if k >= 0 and k // 2 == 0)
    add("delete_smallest_renumbers_all_survivors", three, [0, maximum - 1, maximum], "D", (0, smallest & 1))
    add("insert_new_minimum_with_u64_extremes", three, [1, maximum - 1, maximum], "P", (0, 0))
    home = next(k & 1 for k in singleton if k >= 0)
    add("opposite_home_same_maximum_residue", singleton, [maximum], "P", (maximum, 1 - home))
    add("replace_native_value_at_maximum_residue", singleton, [maximum], "P", (maximum, home))
    distinct = len({k // 2 for k in full})
    add("full_rejects_absent_maximum_residue", full, list(range(distinct)), "P", (maximum, 1))
    add("absent_other_home_query", singleton, [maximum], "Q", (maximum, 1 - home))
    add("absent_other_home_delete", singleton, [maximum], "D", (maximum, 1 - home))
    two = (-1, -1, 2, 0)
    assert two in family
    add("two_survivors_use_distinct_vacancies", two, [0, maximum], "P", (0, 1))
    add("length_two_path_executes_backward_from_hole", two, [0, maximum - 1], "P", (maximum, 1))
    binary = Path(sys.argv[1]).resolve()
    output = subprocess.check_output([str(binary), "--cases"],
        input="\n".join(item[1] for item in specs) + "\n", text=True, timeout=45)
    lines = output.splitlines()
    assert len(lines) == len(specs)
    checked = []
    for spec, line in zip(specs, lines):
        name, _, cells, before, action, key = spec
        status, returned, moved, transfers, temporary, physical = line.split()
        moved, transfers, temporary = map(int, (moved, transfers, temporary))
        returned = None if returned == "_" else int(returned)
        expected = {k: value for k, (_, value) in before.items()}
        old_value = expected.get(key)
        full_failure = action == "P" and key not in expected and len(expected) == 4
        assert status == ("full" if full_failure else "ok")
        assert returned == (None if full_failure else old_value)
        if action == "P" and not full_failure:
            expected[key] = 99999
        if action == "D":
            expected.pop(key, None)
        after_cells = [(None, None) if token == "_" else tuple(map(int, token.split(":")))
                       for token in physical.split(",")]
        after = decode(after_cells)
        assert {k: value for k, (_, value) in after.items()} == expected
        survivors = before.keys() & after.keys()
        assert moved == sum(before[k][0] != after[k][0] for k in survivors)
        assert moved == transfers <= 2 and temporary == 0
        if name in ("two_survivors_use_distinct_vacancies", "length_two_path_executes_backward_from_hole"):
            assert transfers == 2
        if action == "Q" or full_failure or action == "D" and old_value is None:
            assert after_cells == cells
        checked.append({"name": name, "survivor_transfers": transfers})
    print(json.dumps({"scope": "Nine targeted boundary/identity/vacancy-path cases; complete coverage belongs to the separate accepted orbit certificate checker.",
        "candidate_sha256": digest(candidate.read_bytes()),
        "rust_table_sha256": digest(rust_table.read_bytes()),
        "rust_source_sha256": digest((ORBITS / "rank_blocks.rs").read_bytes()),
        "binary_sha256": digest(binary.read_bytes()),
        "review_checker_sha256": digest(Path(__file__).read_bytes()),
        "generated_rust_table_matches_79_certificate_rows": True,
        "family_storage": "static",
        "counterexample_attempts_rejected_by_correct_results": checked,
        "output_sha256": digest(output.encode())}, indent=2))


if __name__ == "__main__":
    assert __debug__, "run without -O"
    main()
