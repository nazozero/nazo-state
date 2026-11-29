#!/usr/bin/env python3
"""Independent exhaustive acceptance of the compiled cell controller.

Does not import the generator. Enumerates concrete physical states, exact
identity endpoints, literal vacancy walks, and the minimum admissible recourse.
The retained receipt is finite evidence, not proof-assistant verification.
"""
from pathlib import Path
from collections import Counter
import ast
import hashlib
import itertools
import json
import re

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def norm(state):
    labels = sorted({x // 2 for x in state if x >= 0})
    return tuple(-1 if x < 0 else 2 * labels.index(x // 2) + (x & 1) for x in state)


def index_of(state, labels=None):
    residues = [0 if x < 0 else (x // 2 if labels is None else labels[x // 2]) for x in state]
    mask = sum((x >= 0) * (1 << i) for i, x in enumerate(state))
    signature = mask * 729
    weight = 1
    for left in range(4):
        for right in range(left + 1, 4):
            value = 1 if residues[left] < residues[right] else 2 if residues[left] > residues[right] else 0
            signature += value * weight
            weight *= 3
    return signature


def execute(old, plan, inserted=None, removed=None):
    assert plan & 0x8000
    cells = list(old)
    if removed is not None:
        assert cells[removed] >= 0
        cells[removed] = -1
    n = plan & 3
    assert n <= 2
    moved = []
    for move in range(n):
        bits = (plan >> (2 + 4 * move)) & 15
        source, destination = bits & 3, bits >> 2
        assert source != destination
        assert cells[source] >= 0
        assert cells[destination] == -1
        moved.append(cells[source])
        cells[destination], cells[source] = cells[source], -1
    assert len(set(moved)) == len(moved)
    if inserted is not None:
        destination = (plan >> 10) & 3
        assert cells[destination] == -1
        cells[destination] = inserted
    return tuple(cells), n


def oracle_minimum(old, exact_keys, selected, deleted=None):
    retained = [key for key in old if key >= 0 and key != deleted]
    best = 5
    for target in set(itertools.permutations(tuple(exact_keys) + (-1,) * (4 - len(exact_keys)))):
        if norm(target) not in selected:
            continue
        changed = [(old.index(key), target.index(key)) for key in retained if old.index(key) != target.index(key)]
        if len(changed) > 2:
            continue
        # At <=2 transfers, the sole possible directed cycle is a two-swap.
        if len(changed) == 2 and changed[0] == changed[1][::-1]:
            continue
        best = min(best, len(changed))
    return best


def check_decoder(old, family, decoder, labels=None):
    expected = norm(old)
    word = decoder[index_of(old, labels)]
    state = word & 255
    assert tuple(family[state]) == expected
    homes = word >> 8
    for slot, key in enumerate(old):
        assert (homes >> slot) & 1 == (0 if key < 0 else key & 1)
    return state


def verify(family, decoder, plans):
    selected = set(map(tuple, family))
    physical = []
    for state in itertools.product(range(-1, 8), repeat=4):
        occupied = [key for key in state if key >= 0]
        if len(set(occupied)) != len(occupied):
            continue
        if norm(state) in selected:
            physical.append(state)
    transitions = 0
    histogram = Counter()
    decoder_checks = 0
    for old in physical:
        state_id = check_decoder(old, family, decoder)
        decoder_checks += 1
        for labels in [(1, 7, 1 << 40, 2**64 - 1), (0, 1, 2**63, 2**64 - 1)]:
            check_decoder(old, family, decoder, labels)
            decoder_checks += 1
        keys = {key for key in old if key >= 0}
        if len(keys) < 4:
            for inserted in set(range(8)) - keys:
                residue, home = divmod(inserted, 2)
                less = sum(key >= 0 and key // 2 < residue for key in old)
                equal = any(key >= 0 and key // 2 == residue for key in old)
                action = 4 * less + 2 * equal + home
                endpoint, moves = execute(old, plans[state_id][action], inserted=inserted)
                expected = keys | {inserted}
                assert {key for key in endpoint if key >= 0} == expected
                assert norm(endpoint) in selected
                check_decoder(endpoint, family, decoder)
                assert moves == oracle_minimum(old, expected, selected)
                transitions += 1
                histogram[moves] += 1
        for deleted in keys:
            slot = old.index(deleted)
            endpoint, moves = execute(old, plans[state_id][16 + slot], removed=slot)
            expected = keys - {deleted}
            assert {key for key in endpoint if key >= 0} == expected
            assert norm(endpoint) in selected
            check_decoder(endpoint, family, decoder)
            assert moves == oracle_minimum(old, expected, selected, deleted)
            transitions += 1
            histogram[moves] += 1
    assert len(physical) == 273
    assert transitions == 1704
    assert histogram == {0: 260, 1: 782, 2: 662}
    return {"physical_states": len(physical), "changing_requests": transitions,
            "direct_decoder_checks": decoder_checks,
            "minimum_survivor_transfer_histogram": dict(sorted(histogram.items()))}


def verify_read_candidates(family, compact, planes, domains):
    selected = set(map(tuple, family))
    offsets = [sum(3 ** (m.bit_count() * (m.bit_count() - 1) // 2) for m in range(mask)) for mask in range(16)]
    states = 0
    tuple_checks = 0
    queries = 0
    fast_hits = 0
    fallback_hits = 0
    no_match_queries = 0
    for old in itertools.product(range(-1, 8), repeat=4):
        keys = [key for key in old if key >= 0]
        if len(set(keys)) != len(keys) or norm(old) not in selected:
            continue
        states += 1
        occupied = sum((key >= 0) << slot for slot, key in enumerate(old))
        live_slots = [slot for slot in range(4) if old[slot] >= 0]
        for labels in [(0, 1, 2, 3), (1, 17, 1 << 40, 2**64 - 1), (0, 7, 2**63 - 1, 2**64 - 1)]:
            for empty in [(0,) * 4, (2**64 - 1,) * 4, (0, 2**64 - 1, 0xDEADBEEF, 3)]:
                residues = [empty[slot] if key < 0 else labels[key // 2] for slot, key in enumerate(old)]
                compressed = offsets[occupied]
                weight = 1
                for left, right in itertools.combinations(live_slots, 2):
                    relation = 1 if residues[left] < residues[right] else 2 if residues[left] > residues[right] else 0
                    compressed += relation * weight
                    weight *= 3
                word = compact[compressed]
                assert tuple(family[word & 255]) == norm(old)
                homes = word >> 8
                assert all(((homes >> slot) & 1) == (key & 1) for slot, key in enumerate(old) if key >= 0)
                tuple_checks += 1
                fresh = next(value for value in [5, 999, 2**64 - 42] if value not in labels)
                for residue in (*labels, fresh):
                    matched = [slot for slot in live_slots if residues[slot] == residue]
                    for home in (0, 1):
                        expected = next((slot for slot in matched if old[slot] & 1 == home), None)
                        actual_compact = next((slot for slot in matched if (homes >> slot) & 1 == home), None)
                        assert actual_compact == expected
                        if not matched:
                            actual_query = None
                            no_match_queries += 1
                        elif len(matched) == 1 and len({residues[slot] for slot in live_slots}) == len(live_slots):
                            slot = matched[0]
                            bits = sum((residues[i] < residues[j]) << p for p, (i, j) in enumerate(itertools.combinations(range(4), 2)))
                            index = occupied * 4 + slot
                            assert (domains[index] >> bits) & 1
                            decoded = (planes[index] >> bits) & 1
                            actual_query = slot if decoded == home else None
                            fast_hits += 1
                        else:
                            actual_query = actual_compact
                            fallback_hits += 1
                        assert actual_query == expected
                        queries += 1
    assert states == 273
    # A full counterexample to using less-than bits alone, even when the query's
    # own equality mask is available. Equality among the other two live records
    # changes the exact home of the queried residue zero.
    a, b = (0, 5, 3, -1), (1, 3, 2, -1)
    assert a in selected and b in selected
    def insufficient_features(row):
        q = [0 if key < 0 else key // 2 for key in row]
        occupied = sum((key >= 0) << i for i, key in enumerate(row))
        less = sum((q[i] < q[j]) << p for p, (i, j) in enumerate(itertools.combinations(range(4), 2)))
        matched = sum((key >= 0 and q[i] == 0) << i for i, key in enumerate(row))
        return occupied, less, matched
    assert insufficient_features(a) == insufficient_features(b) == (7, 3, 1)
    assert a[0] & 1 != b[0] & 1
    return {"physical_states": states, "native_tuples_with_empty_garbage": tuple_checks,
            "query_checks_per_candidate": queries, "query_local_fast_cases": fast_hits,
            "query_local_fallback_cases": fallback_hits, "zero_match_cases": no_match_queries,
            "compact_decoder_bytes": 1720, "query_plane_bytes": 512,
            "less_only_counterexample": {"state_a": a, "state_b": b,
                "occupancy_less_query_match": [7, 3, 1], "queried_residue": 0,
                "home_a": 0, "home_b": 1}}


def main():
    origin = json.loads((HERE / "orbit_family.json").read_text())
    family = origin["family"]
    data = json.loads((HERE / "orbit_plans.json").read_text())
    assert digest(HERE / "orbit_family.json") == data["family_sha256"]
    decoder = dict(data["decoder"])
    # Independently bind the compiled Rust table literals to the checked data.
    # Parsing numeric arrays tolerates rustfmt without trusting the generator.
    rust = (ROOT / "prototype/src/orbit_tables.rs").read_text()
    def rust_array(name):
        match = re.search(r"static " + name + r":.*?=\s*(\[.*?\]);", rust, re.S)
        assert match is not None
        return ast.literal_eval(match.group(1))
    assert rust_array("FAMILY") == family
    assert rust_array("PLANS") == data["plans"]
    original_body = re.search(r"const fn decoder\(\).*?\n\}", rust, re.S).group(0)
    rust_decoder = {int(i): int(v) for i, v in re.findall(r"out\[(\d+)\]\s*=\s*(\d+);", original_body)}
    assert rust_decoder == decoder
    compact = dict(data["compact_decoder"])
    compact_body = re.search(r"const fn compact_decoder\(\).*?\n\}", rust, re.S).group(0)
    rust_compact = {int(i): int(v) for i, v in re.findall(r"out\[(\d+)\]\s*=\s*(\d+);", compact_body)}
    assert rust_compact == compact
    assert rust_array("QUERY_PLANES") == data["query_planes"]
    receipt = verify(family, decoder, data["plans"])
    read_receipt = verify_read_candidates(family, compact, data["query_planes"], data["query_plane_domain"])
    rejected = []
    bad_decoder = dict(decoder)
    bad_decoder[index_of(tuple(family[1]))] ^= 1 << 11
    try:
        verify(family, bad_decoder, data["plans"])
    except AssertionError:
        rejected.append("corrupt home decoder")
    bad_plans = [list(row) for row in data["plans"]]
    bad_plans[0][0] = 0
    try:
        verify(family, decoder, bad_plans)
    except AssertionError:
        rejected.append("missing empty-state insertion plan")
    assert len(rejected) == 2
    bad_planes = list(data["query_planes"])
    bad_planes[8 * 4 + 3] ^= 1
    try:
        verify_read_candidates(family, compact, bad_planes, data["query_plane_domain"])
    except AssertionError:
        rejected.append("corrupt singleton query plane")
    bad_compact = dict(compact)
    bad_compact[0] ^= 1
    try:
        verify_read_candidates(family, bad_compact, data["query_planes"], data["query_plane_domain"])
    except AssertionError:
        rejected.append("corrupt compact empty-state decoder")
    assert len(rejected) == 4
    receipt.update({
        "status": "passed", "fixed_parent": origin["source_commit"],
        "family_states": len(family), "decoder_signatures": len(decoder),
        "decoder_bytes": 23328, "plan_bytes": 3160,
        "rust_literal_binding": "family, both decoders, all 64 query-plane words, and all 1580 plans checked independently",
        "read_candidates": read_receipt,
        "rejected_controls": rejected,
        "evidence_scope": "independent finite reconstruction plus separate parameterized proof; no Lean or external peer review",
        "hashes": {str(path.relative_to(ROOT)): digest(path) for path in [
            HERE / "orbit_family.json", HERE / "orbit_plans.json",
            HERE / "orbit_generate.py", HERE / "orbit_verify.py",
            ROOT / "prototype/src/orbit_tables.rs", ROOT / "prototype/src/orbit_cell.rs",
        ]},
    })
    (HERE / "orbit_verification.json").write_text(json.dumps(receipt, indent=2) + "\n")
    print(json.dumps(receipt))


if __name__ == "__main__":
    main()
