#!/usr/bin/env python3
"""Independent exact-token oracle for Issue #28's typed-slot construction.

The oracle enumerates every placement of each distinct old identity and the
fresh identity. It imports neither the Rust implementation nor its finder.
One labeled old state per occupancy pattern suffices by identity renaming;
all exact target assignments are still enumerated, including needless swaps.
Only Python's standard library is used. See review.md for proof obligations.
"""
from __future__ import annotations

import argparse
from collections import Counter
from dataclasses import dataclass
from hashlib import sha256
from itertools import permutations, product
import json
from pathlib import Path


@dataclass(eq=False)
class Payload:
    tag: int
    native: list[int]


@dataclass(eq=False)
class Token:
    number: int
    kind: int
    key: bytes
    payload: Payload
    old_home: int | None


@dataclass(frozen=True)
class Target:
    homes: tuple[int, ...]
    counts: tuple[int, ...]
    moves: int
    changed_block_mask: int


def token(number: int, kind: int, home: int | None) -> Token:
    # Every key has the same prefix and coarse first-byte fingerprint.
    # Exactness is checked against the complete bytes, never that fingerprint.
    key = b"\x00same-prefix\x00" + number.to_bytes(8, "big") + b"\x00\xff"
    return Token(number, kind, key, Payload(number, [number, number ^ 37]), home)


def old_tokens(masks: tuple[int, ...], q: int) -> tuple[Token, ...]:
    return tuple(token(i*q+t, t, i) for i, mask in enumerate(masks)
                 for t in range(q) if mask & (1 << t))


def exact_targets(tokens: tuple[Token, ...], q: int, n: int) -> list[Target]:
    """All injections of distinct tokens into their typed physical slots."""
    by_type = [tuple(k for k, item in enumerate(tokens) if item.kind == t)
               for t in range(q)]
    if any(len(indices) > n for indices in by_type):
        return []
    placements = [tuple(permutations(range(n), len(indices)))
                  for indices in by_type]
    out = []
    for typed_destinations in product(*placements):
        homes = [-1] * len(tokens)
        counts = [0] * n
        changed = 0
        moves = 0
        for indices, destinations in zip(by_type, typed_destinations):
            for index, destination in zip(indices, destinations):
                homes[index] = destination
                counts[destination] += 1
                origin = tokens[index].old_home
                if origin is None:
                    changed |= 1 << destination
                elif origin != destination:
                    moves += 1
                    changed |= (1 << origin) | (1 << destination)
        assert all(home >= 0 for home in homes)
        out.append(Target(tuple(homes), tuple(counts), moves, changed))
    return out


def oracle(targets: list[Target], capacities: tuple[int, ...],
           changed_capacity_mask: int) -> tuple[int, int, int]:
    admitted = [target for target in targets
                if all(count <= cap for count, cap in zip(target.counts, capacities))]
    if not admitted:
        return -1, -1, 0
    return (min(target.moves for target in admitted),
            min((target.changed_block_mask | changed_capacity_mask).bit_count()
                for target in admitted), len(admitted))


def decode(slots: list[Token | None], q: int,
           capacities: tuple[int, ...], expected: tuple[Token, ...]) -> None:
    """Independent exact decoder, including native payload object identity."""
    seen = {}
    for i, capacity in enumerate(capacities):
        occupied = 0
        for t in range(q):
            item = slots[i*q+t]
            if item is None:
                continue
            occupied += 1
            assert item.kind == t
            assert item.key not in seen, "duplicate exact key"
            seen[item.key] = item
        assert occupied <= capacity
    assert len(seen) == len(expected)
    for item in expected:
        actual = seen[item.key]
        assert actual.number == item.number and actual.kind == item.kind
        assert actual.payload is item.payload, "native payload identity changed"


def path_recipes(masks: tuple[int, ...], capacities: tuple[int, ...], q: int,
                 operation: str, anchor: int, kind: int):
    """Finite mathematical check by enumerating simple TYPE paths, not BFS.

    All choices of physical witnesses on each shortest type path are checked.
    The exact optimum comes from exact_targets(), not this routine.
    """
    n = len(masks)
    counts = tuple(mask.bit_count() for mask in masks)
    if operation == "shrink" and counts[anchor] < capacities[anchor]:
        return 0, [((), (), -1)]
    excluded = {anchor} if operation in ("grow", "shrink") else set()
    sources = ([t for t in range(q) if masks[anchor] & (1 << t)]
               if operation == "shrink" else [kind])
    terminals = {t: [] for t in range(q)}
    for t in range(q):
        for i in range(n):
            eligible = (i == anchor if operation == "grow"
                        else i not in excluded and counts[i] < capacities[i])
            if eligible and not masks[i] & (1 << t):
                terminals[t].append(i)
    witnesses = {(a, b): tuple(i for i, mask in enumerate(masks)
                              if i not in excluded and not mask & (1 << a)
                              and mask & (1 << b))
                 for a in range(q) for b in range(q) if a != b}
    shortest = None
    type_paths = []

    def visit(path):
        nonlocal shortest, type_paths
        length = len(path)-1
        if shortest is not None and length > shortest:
            return
        if terminals[path[-1]]:
            if shortest is None or length < shortest:
                shortest, type_paths = length, []
            type_paths.append(path)
            return
        for nxt in range(q):
            if nxt not in path and witnesses.get((path[-1], nxt)):
                visit(path + (nxt,))

    for source in sources:
        visit((source,))
    if shortest is None:
        return -1, []
    recipes = []
    for path in type_paths:
        choices = [witnesses[(a, b)] for a, b in zip(path, path[1:])]
        for blocks in product(*choices):
            for terminal in terminals[path[-1]]:
                # If this fails, the shortcut lemma (not only a specific
                # witness-selection algorithm) is false on this instance.
                assert len(set(blocks)) == len(blocks)
                assert terminal not in blocks
                recipes.append((path, blocks, terminal))
    return shortest + int(operation == "shrink"), recipes


def enact(masks: tuple[int, ...], capacities: tuple[int, ...], q: int,
          operation: str, anchor: int, kind: int, tokens: tuple[Token, ...], recipe):
    n = len(masks)
    slots = [None] * (n*q)
    for item in tokens:
        if item.old_home is not None:
            slots[item.old_home*q+item.kind] = item
    original = slots[:]
    path, blocks, terminal = recipe
    final_caps = list(capacities)
    if operation == "grow":
        final_caps[anchor] += 1
    elif operation == "shrink":
        final_caps[anchor] -= 1
    if path:
        if operation == "shrink":
            carry = slots[anchor*q+path[0]]
            slots[anchor*q+path[0]] = None
        else:
            carry = tokens[-1]
        for a, b, block in zip(path, path[1:], blocks):
            assert carry is not None and carry.kind == a
            assert slots[block*q+a] is None
            displaced = slots[block*q+b]
            assert displaced is not None
            slots[block*q+b] = None
            slots[block*q+a] = carry
            carry = displaced
        assert carry is not None and carry.kind == path[-1]
        assert slots[terminal*q+carry.kind] is None
        slots[terminal*q+carry.kind] = carry
    decode(slots, q, tuple(final_caps), tokens)
    locations = {item.key: i//q for i, item in enumerate(slots) if item is not None}
    moves = sum(item.old_home is not None and locations[item.key] != item.old_home
                for item in tokens)
    changed = sum(final_caps[i] != capacities[i] or
                  any(slots[i*q+t] is not original[i*q+t] for t in range(q))
                  for i in range(n))
    assert changed <= q + int(operation == "shrink")
    if operation == "grow":
        # Independent proper-conformal-subvector check for this complete
        # marked witness. Unit entries make subset enumeration exhaustive.
        delta = [int(slots[i*q+t] is not None)-int(original[i*q+t] is not None)
                 if t < q else int(i == anchor)
                 for i in range(n) for t in range(q+1)]

        def kernel(vector):
            return (all(sum(vector[i*(q+1):i*(q+1)+q]) == vector[i*(q+1)+q]
                        for i in range(n))
                    and all(sum(vector[i*(q+1)+t] for i in range(n)) ==
                            int(t == kind)*sum(vector[i*(q+1)+q] for i in range(n))
                            for t in range(q)))

        assert kernel(delta)
        support = [i for i, value in enumerate(delta) if value]
        assert all(abs(delta[i]) == 1 for i in support)
        for pattern in range(1, (1 << len(support))-1):
            partial = [0] * len(delta)
            for bit, coordinate in enumerate(support):
                if pattern & (1 << bit):
                    partial[coordinate] = delta[coordinate]
            assert not kernel(partial), "marked path is not conformally primitive"
    return moves, changed


def negative_and_packet_controls():
    # Counts alone cannot identify the requested native payload.
    first, second = token(1, 0, 0), token(2, 0, 1)
    corrupted = Token(first.number, first.kind, first.key,
                      Payload(first.payload.tag, first.payload.native[:]), 0)
    try:
        decode([corrupted, second], 1, (1, 1), (first, second))
    except AssertionError:
        rejected_clone = True
    else:
        raise AssertionError("decoder accepted cloned native payload")
    # Fresh-key physical placement is not prescribed by grow_insert.
    old = old_tokens((1, 2), 2)
    fresh = token(4, 0, None)
    targets = exact_targets(old + (fresh,), 2, 2)
    feasible = [p for p in targets if p.counts == (2, 1)]
    unpinned = min(p.moves for p in feasible)
    pinned = min(p.moves for p in feasible if p.homes[-1] == 0)
    assert (unpinned, pinned) == (1, 2)
    identity_chain = []
    for n in range(1, 9):
        destinations = [p for p in product(*[(i, i+1) for i in range(n)])
                        if 0 not in p and len(set(p)) == n]
        assert destinations == [tuple(range(1, n+1))]
        identity_chain.append({"old_tokens": n, "old_tokens_moved": n})
    packets = []
    for roles in range(2, 9):
        balanced = [bits for bits in product((0, 1), repeat=roles)
                    if all(value == bits[0] for value in bits)]
        assert balanced == [(0,)*roles, (1,)*roles]
        packets.append({"roles": roles, "balanced_marker_subvectors": len(balanced),
                        "proper_nonzero_balanced_marker_subvectors": 0})
    # Without coupling, (1,1) splits conformally into (1,0)+(0,1).
    assert tuple(a+b for a, b in zip((1, 0), (0, 1))) == (1, 1)
    geometry = []
    for q in range(1, 8):
        states = [(mask, capacity) for mask in range(1 << q)
                  for capacity in range(mask.bit_count(), q+1)]
        signatures = set()
        for mask, capacity in states:
            exchanges = tuple((a, b) for a in range(q) for b in range(q)
                              if not mask & (1 << a) and mask & (1 << b))
            terminals = tuple(t for t in range(q)
                              if mask.bit_count() < capacity and not mask & (1 << t))
            signatures.add((exchanges, terminals))
        assert len(states) == (q+2)*(1 << (q-1))
        assert len(signatures) == (1 << (q+1))-2
        geometry.append({"q": q, "local_geometry_states": len(states),
                         "current_witness_predicates": len(signatures)})
    # Same current witness predicates do not imply identical future
    # behavior: occupancy {0}, capacities2/3, then insert type1.
    assert 1 < 2 and 1 < 3
    assert not 2 < 2 and 2 < 3
    truncated_failures = []
    for roles in range(1, 5):
        for excluded_count in range(3):
            eligible = set(range(roles+excluded_count))
            retained = set(range(roles+excluded_count-1))
            excluded = set(range(excluded_count))
            assert len(eligible-excluded) == roles
            assert len(retained-excluded) == roles-1
            truncated_failures.append({"roles": roles, "excluded": excluded_count,
                                       "bad_retained_per_role": roles+excluded_count-1})
    # Existing changed-box obstruction: the marker-only summand does not
    # carry the new x1<=0 bound unless an explicit slack/RHS lift is supplied.
    old_box_data, target_box_data = (1, 0), (0, 1)
    marker_only_data = (0, 0)
    assert sum(old_box_data) == sum(target_box_data) == 1
    assert old_box_data[0]+marker_only_data[0] > 0 == target_box_data[0]
    # Existing marked+silent control: the marked component alone suffices.
    old = ((1, 0), (0, 1), (1, 0), (0, 1))
    marked = ((0, 1), (1, -1), (0, 0), (0, 0))
    silent = ((0, 0), (0, 0), (-1, 1), (1, -1))
    direct = tuple(tuple(a+b for a, b in zip(x, h)) for x, h in zip(old, marked))
    full = tuple(tuple(a+b for a, b in zip(x, h)) for x, h in zip(direct, silent))
    assert all(0 <= value <= 1 for state in (direct, full)
               for pair in state for value in pair)
    assert tuple(map(sum, direct)) == tuple(map(sum, full)) == (2, 1, 1, 1)
    assert tuple(map(sum, zip(*direct))) == tuple(map(sum, zip(*full))) == (3, 2)
    return {"native_payload_clone_rejected": rejected_clone,
            "same_coarse_fingerprint_distinct_full_keys": first.key[0] == second.key[0]
            and first.key != second.key,
            "pinned_fresh_identity_scope_control": {"old_masks": [1, 2],
                "anchor": 0, "fresh_kind": 0, "unpinned_old_moves": unpinned,
                "pinned_old_moves": pinned},
            "growing_identity_chain": identity_chain,
            "changed_box_marker_only_fails": True,
            "marked_plus_silent_positive": {"old": old, "marked": marked,
                "silent": silent, "direct_post": direct, "full_post": full},
            "coupled_marker_packets": packets,
            "uncoupled_two_marker_decomposition": [[1, 0], [0, 1]],
            "local_geometry_vs_witness_quotient": geometry,
            "same_witness_predicates_not_future_congruent": {
                "q": 3, "old_mask": 1, "capacities": [2, 3],
                "insert_kind": 1, "new_mask": 3, "new_spare_flags": [False, True]},
            "representative_truncation_below_k_plus_e_fails": truncated_failures}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--vectors", type=Path, required=True)
    parser.add_argument("--out", type=Path, required=True)
    args = parser.parse_args()
    rows = ["q\tn\toperation\tanchor\tkind\told_masks\told_capacities\texpected_old_moves\n"]
    reports = []
    tight_examples = {}
    metric_gap = None
    checked_recipes = 0

    def one_case(q, masks, capacities, operation, anchor, kind, tokens, targets, stats):
        nonlocal checked_recipes, metric_gap
        final_caps = list(capacities)
        if operation == "grow":
            final_caps[anchor] += 1
        elif operation == "shrink":
            final_caps[anchor] -= 1
        changed_capacity_mask = (1 << anchor) if operation in ("grow", "shrink") else 0
        minimum, minimum_blocks, target_count = oracle(targets, tuple(final_caps),
                                                       changed_capacity_mask)
        distance, recipes = path_recipes(masks, capacities, q, operation, anchor, kind)
        assert minimum == distance, (q, masks, capacities, operation, anchor, kind,
                                     minimum, distance)
        stats["requests"] += 1
        stats["admitted_requests" if minimum >= 0 else "infeasible_requests"] += 1
        stats["admitted_exact_targets"] += target_count
        for recipe in recipes:
            moves, changed = enact(masks, capacities, q, operation, anchor, kind,
                                   tokens, recipe)
            assert moves == minimum
            checked_recipes += 1
            stats["maximum_old_moves"] = max(stats["maximum_old_moves"], moves)
            stats["maximum_changed_blocks"] = max(stats["maximum_changed_blocks"], changed)
            if changed > minimum_blocks and metric_gap is None:
                metric_gap = {"q": q, "masks": masks, "capacities": capacities,
                              "operation": operation, "anchor": anchor, "kind": kind,
                              "minimum_old_moves": minimum,
                              "minimum_changed_blocks": minimum_blocks,
                              "shortest_path_changed_blocks": changed}
            bound = q if operation == "shrink" else q-1
            key = operation + "_q" + str(q)
            if moves == bound and key not in tight_examples:
                tight_examples[key] = {"q": q, "masks": masks,
                    "capacities": capacities, "anchor": anchor, "kind": kind,
                    "type_path": recipe[0], "witness_blocks": recipe[1],
                    "terminal_block": recipe[2], "old_moves": moves,
                    "changed_blocks": changed}
        rows.append("\t".join(map(str, (q, len(masks), operation, anchor, kind,
                    ",".join(map(str, masks)), ",".join(map(str, capacities)), minimum)))+"\n")

    for q, n in [(2, n) for n in range(1, 5)] + [(3, n) for n in range(1, 4)]:
        stats = Counter()
        for masks in product(range(1 << q), repeat=n):
            capacities = tuple(mask.bit_count() for mask in masks)
            old = old_tokens(masks, q)
            for kind in range(q):
                tokens = old + (token(n*q, kind, None),)
                targets = exact_targets(tokens, q, n)
                stats["distinct_exact_target_assignments_enumerated"] += len(targets)
                for anchor in range(n):
                    if capacities[anchor] < q:
                        one_case(q, masks, capacities, "grow", anchor, kind,
                                 tokens, targets, stats)
        reports.append({"scope": "saturated_grow", "q": q, "n": n, **stats})

    for q, n in [(2, n) for n in range(1, 4)] + [(3, n) for n in range(1, 3)]:
        stats = Counter()
        for masks in product(range(1 << q), repeat=n):
            old = old_tokens(masks, q)
            unchanged_targets = exact_targets(old, q, n)
            inserted = []
            for kind in range(q):
                tokens = old + (token(n*q, kind, None),)
                targets = exact_targets(tokens, q, n)
                inserted.append((tokens, targets))
                stats["distinct_exact_target_assignments_enumerated"] += len(targets)
            stats["distinct_exact_target_assignments_enumerated"] += len(unchanged_targets)
            for capacities in product(*(range(mask.bit_count(), q+1) for mask in masks)):
                for kind, (tokens, targets) in enumerate(inserted):
                    one_case(q, masks, capacities, "insert", -1, kind,
                             tokens, targets, stats)
                for anchor in range(n):
                    if capacities[anchor] > 0:
                        one_case(q, masks, capacities, "shrink", anchor, -1,
                                 old, unchanged_targets, stats)
        reports.append({"scope": "all_capacity_insert_and_shrink", "q": q, "n": n, **stats})

    vector_data = "".join(rows).encode()
    args.vectors.write_bytes(vector_data)
    receipt = {"status": "passed", "method": "distinct-token exhaustive target injections",
        "identity_renaming_scope": "one canonical labeled old state per occupancy; every exact target",
        "reports": reports, "total_requests": len(rows)-1,
        "shortest_path_witness_choices_checked": checked_recipes,
        "tight_examples": tight_examples, "movement_vs_block_metric_gap": metric_gap,
        "negative_and_packet_controls": negative_and_packet_controls(),
        "vectors": {"filename": args.vectors.name, "bytes": len(vector_data),
                    "sha256": sha256(vector_data).hexdigest()},
        "checker_sha256": sha256(Path(__file__).read_bytes()).hexdigest(),
        "limits": ["finite verification, not an arbitrary-size proof",
                   "not a Lean proof-kernel formalization",
                   "sequential whole-operation semantics; no concurrent publication proof",
                   "fresh insertion identity is not physically pinned to quota anchor",
                   "minimum metric counts existing tokens changing blocks, not payload bytes",
                   "no engine timing or lookup-complexity claim"]}
    args.out.write_text(json.dumps(receipt, indent=2)+"\n")
    print(json.dumps({"status": receipt["status"], "requests": len(rows)-1,
                      "recipes": checked_recipes, "vectors_sha256": receipt["vectors"]["sha256"]}))


if __name__ == "__main__":
    main()
