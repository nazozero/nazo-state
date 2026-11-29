#!/usr/bin/env python3
"""Independent full-physical-state acceptance for the two-slice candidate.

No import from s4/. The state constructor starts from visible residue words;
all edges are reconstructed from exact keyset and position comparisons.
"""
from collections import Counter, defaultdict, deque
from hashlib import sha256
from itertools import combinations, product
import json
from pathlib import Path
import subprocess
import sys

POSITIVE_MASKS = ((3, 5, 9, 3), (3, 5, 6, 3))


def digest(raw):
    return sha256(raw).hexdigest()


def graph(masks):
    states = []
    visible = set()
    for selector in range(2):
        for residues in product(range(-1, 4), repeat=4):
            keys = tuple(-1 if q == -1 else 2 * q + (1 - ((masks[selector][q] >> slot) & 1))
                         for slot, q in enumerate(residues))
            live = [k for k in keys if k >= 0]
            if len(live) != len(set(live)):
                continue
            observation = (selector, residues)
            assert observation not in visible
            visible.add(observation)
            states.append((selector, keys))
    states.sort()
    index = {state: i for i, state in enumerate(states)}
    positions = [{key: slot for slot, key in enumerate(array) if key >= 0}
                 for _, array in states]
    groups = defaultdict(list)
    for i, pos in enumerate(positions):
        groups[frozenset(pos)].append(i)
    expected = {frozenset(c) for n in range(5) for c in combinations(range(8), n)}
    assert set(groups) == expected
    actions = [(kind, key) for kind in ("get", "put", "remove") for key in range(8)]
    adjacency = []
    for i, pos in enumerate(positions):
        old, row = frozenset(pos), []
        for kind, key in actions:
            if (kind == "get" or kind == "put" and (key in old or len(old) == 4)
                    or kind == "remove" and key not in old):
                row.append([i])
                continue
            new = old | {key} if kind == "put" else old - {key}
            survivors = old if kind == "put" else new
            row.append([j for j in groups[new]
                        if sum(pos[k] != positions[j][k] for k in survivors) <= 1])
        adjacency.append(row)
    return states, actions, adjacency, index


def validate_certificate(adjacency, proof):
    rank, spoil, strategy = proof["ranks"], proof["spoils"], proof["strategy"]
    assert proof["schema"] == 1 and len(rank) == len(spoil) == len(strategy) == len(adjacency)
    assert all(type(r) is int and 0 <= r <= len(rank) for r in rank)
    for p, row in enumerate(adjacency):
        if rank[p] == 0:
            assert spoil[p] is None and len(strategy[p]) == len(row)
            assert all(type(q) is int and q in ends and rank[q] == 0
                       for ends, q in zip(row, strategy[p]))
        else:
            assert strategy[p] is None and type(spoil[p]) is int and 0 <= spoil[p] < len(row)
            assert all(0 < rank[q] < rank[p] for q in row[spoil[p]])
            candidates = [1 + max((rank[q] for q in ends), default=0)
                          for ends in row if all(rank[q] != 0 for q in ends)]
            assert candidates and rank[p] == min(candidates)


def validate_external(states, actions, adjacency, independent, external, masks):
    assert external["format"] == "nazo-selector-safety-v1"
    assert (external["m"], external["u"], external["d"]) == (4, 4, 1)
    assert external["home_zero_masks_by_selector"] == [list(x) for x in masks]
    assert external["states"] == [[c, list(s)] for c, s in states]
    assert external["initial"] == 0 and states[0] == (0, (-1, -1, -1, -1))
    assert len(external["proof"]) == len(states)
    ranks = [0 if item["rank"] is None else item["rank"] for item in external["proof"]]
    assert ranks == independent["ranks"]
    verified_requests = 0
    for p, item in enumerate(external["proof"]):
        old = {k for k in states[p][1] if k >= 0}
        legal = {("delete", k) if k in old else ("insert", k)
                 for k in range(8) if k in old or len(old) < 4}
        if ranks[p] == 0:
            chosen = item["successors"]
            assert len(chosen) == len(legal)
            assert {(kind, key) for kind, key, _ in chosen} == legal
            for kind, key, q in chosen:
                action = ("put" if kind == "insert" else "remove", key)
                a = actions.index(action)
                assert type(q) is int and q in adjacency[p][a] and ranks[q] == 0
            verified_requests += len(chosen)
        else:
            assert type(ranks[p]) is int and ranks[p] > 0
            kind, key = item["spoiler"]
            assert (kind, key) in legal
            a = actions.index(("put" if kind == "insert" else "remove", key))
            assert all(0 < ranks[q] < ranks[p] for q in adjacency[p][a])
    return verified_requests


def main():
    if len(sys.argv) != 3:
        raise SystemExit("usage: check_selector_lift.py kernel-executable candidate-certificate.json")
    external_bytes = Path(sys.argv[2]).read_bytes()
    external = json.loads(external_bytes)
    masks = tuple(tuple(row) for row in external["home_zero_masks_by_selector"])
    assert len(masks) == 2 and all(len(row) == 4 for row in masks)
    assert all(type(mask) is int and 0 <= mask < 16 and mask.bit_count() == 2
               for row in masks for mask in row)
    states, actions, adjacency, index = graph(masks)
    stream = [str(len(states))]
    for row in adjacency:
        stream.append(str(len(row)))
        for ends in row:
            stream += [str(len(ends)), *(str(x) for x in ends)]
    raw = (" ".join(stream) + "\n").encode()
    proof_bytes = subprocess.check_output([str(Path(sys.argv[1]).resolve())], input=raw, timeout=45)
    proof = json.loads(proof_bytes)
    validate_certificate(adjacency, proof)
    external_requests = validate_external(states, actions, adjacency, proof, external, masks)
    rank, strategy = proof["ranks"], proof["strategy"]
    fibers = defaultdict(list)
    for i, (_, array) in enumerate(states):
        fibers[array].append(i)
    # Stronger than equal winning status: every selector lift has exactly the
    # same finite deletion rank. This checks the proposed quotient explicitly.
    assert all(len({rank[i] for i in ids}) == 1 for ids in fibers.values())
    projected_winning = sorted(array for array, ids in fibers.items() if rank[ids[0]] == 0)
    projected_layers = Counter(rank[ids[0]] for ids in fibers.values())
    if masks == POSITIVE_MASKS:
        assert len(fibers) == 697 and len(projected_winning) == 641
        assert projected_layers == Counter({0: 641, 1: 48, 2: 8})
    initial_wins = rank[index[(0, (-1, -1, -1, -1))]] == 0
    assert (rank[index[(1, (-1, -1, -1, -1))]] == 0) == initial_wins
    reachable = set()
    queue = deque([index[(0, (-1, -1, -1, -1))]] if initial_wins else [])
    while queue:
        p = queue.popleft()
        if p in reachable:
            continue
        reachable.add(p)
        queue.extend(strategy[p])
    logical = {frozenset(k for k in states[i][1] if k >= 0) for i in reachable}
    if initial_wins:
        assert logical == {frozenset(c) for n in range(5) for c in combinations(range(8), n)}
    max_moves = max_selector = 0
    selector_writes, membership_requests = 0, 0
    flip_survivors = Counter()
    sensitive_residues = {q for q in range(4) if masks[0][q] ^ masks[1][q] == 15}
    for p, row in enumerate(strategy):
        if row is None:
            continue
        old_selector, old = states[p]
        old_pos = {k: slot for slot, k in enumerate(old) if k >= 0}
        for (kind, key), q in zip(actions, row):
            new_selector, new = states[q]
            new_pos = {k: slot for slot, k in enumerate(new) if k >= 0}
            survivors = old_pos.keys() & new_pos.keys()
            max_moves = max(max_moves, sum(old_pos[k] != new_pos[k] for k in survivors))
            max_selector = max(max_selector, int(old_selector != new_selector))
            if set(old_pos) != set(new_pos):
                membership_requests += 1
                selector_writes += int(old_selector != new_selector)
            if old_selector != new_selector:
                sensitive = [k for k in survivors if k // 2 in sensitive_residues]
                assert all(old_pos[k] != new_pos[k] for k in sensitive)
                assert len(sensitive) <= 1
                flip_survivors[len(sensitive)] += 1
    # An independent malformed-proof control exercises the new model's checker.
    first_winner = next((i for i, r in enumerate(rank) if r == 0), None)
    wrong = json.loads(proof_bytes)
    if first_winner is not None:
        wrong["strategy"][first_winner][0] = len(states)
    else:
        wrong["spoils"][0] = len(actions)
    try:
        validate_certificate(adjacency, wrong)
    except AssertionError:
        pass
    else:
        raise AssertionError("accepted invalid selector successor/spoiling request")
    wrong_external = json.loads(external_bytes)
    if first_winner is not None:
        wrong_external["proof"][first_winner]["successors"].pop()
    else:
        wrong_external["proof"][0]["rank"] = 0
    try:
        validate_external(states, actions, adjacency, proof, wrong_external, masks)
    except AssertionError:
        pass
    else:
        raise AssertionError("accepted omitted request or corrupt external rank")
    result = {"schema": 1, "checker_sha256": digest(Path(__file__).read_bytes()),
              "decoder_home0_masks": masks, "full_physical_states": len(states),
              "full_winning_states": rank.count(0), "full_deletion_histogram": dict(sorted(Counter(rank).items())),
              "projected_exact_arrays": len(fibers), "projected_winning_arrays": len(projected_winning),
              "projected_deletion_histogram": dict(sorted(projected_layers.items())),
              "all_selector_lifts_have_equal_ranks": True,
              "initial_winning": initial_wins,
              "initial_failure_within_requests": None if initial_wins else rank[0],
              "initial_spoiling_request": None if initial_wins else external["proof"][0]["spoiler"],
              "statically_covered_logical_sets": len({frozenset(k for k in s if k >= 0) for _, s in states}),
              "statically_covered_full_sets": len({frozenset(s) for _, s in states if -1 not in s}),
              "winning_state_requests": rank.count(0) * len(actions),
              "reached_physical_states": len(reachable), "reached_logical_sets": len(logical),
              "maximum_survivor_relocations": max_moves if rank.count(0) else None,
              "maximum_selector_bit_writes": max_selector if rank.count(0) else None,
              "chosen_membership_transitions": membership_requests,
              "chosen_membership_transitions_changing_selector": selector_writes,
              "selector_flips_by_surviving_sensitive_residue_keys": dict(sorted(flip_survivors.items())),
              "full_graph_sha256": digest(raw), "full_proof_sha256": digest(proof_bytes),
              "projected_winning_arrays_sha256": digest((json.dumps(projected_winning, separators=(",", ":")) + "\n").encode()),
              "candidate_certificate_sha256": digest(external_bytes),
              "candidate_membership_request_successors_verified": external_requests,
              "candidate_ranks_equal_independent_full_graph": True,
              "corrupt_successor_or_spoiling_request_rejected": True,
              "omitted_candidate_request_or_corrupt_rank_rejected": True,
              "zero_selector_model_decided": False,
              "scope": "Completed sequential operations. One stored visible selector bit is charged; no concurrency or crash-state claim."}
    print(json.dumps(result, indent=2))


if __name__ == "__main__":
    assert __debug__, "run without Python -O"
    main()
