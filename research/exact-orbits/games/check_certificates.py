#!/usr/bin/env python3
"""Independent semantic and rank-certificate checker; imports no generator.

All permitted endpoints are rebuilt by pairwise exact-key position comparison.
The Rust graph solver and the procedural move generator are outside its trust
boundary. Assertions are intentionally active: run without Python -O.
"""
from collections import Counter, deque
from copy import deepcopy
from hashlib import sha256
from itertools import combinations, product
import json
from pathlib import Path
import subprocess
import sys

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[2]
MATH_SHA = "01e9e2854fe21bc0289307db580907ab8b51921b"


def digest(raw):
    return sha256(raw).hexdigest()


def inherited_family(model):
    """Independently bind the complete state universe, not just proof edges."""
    name = model["name"]
    if name.startswith("sat_"):
        r, d = model["residues"], model["moves"]
        assert (name, r, d) in (("sat_u2_d0", 2, 0), ("sat_u3_d1", 3, 1))
        path = f"research/round2-math-foundations/results/origin/anchors/m4-u{r}-d{d}.json"
        raw = subprocess.check_output(["git", "show", f"{MATH_SHA}:{path}"], cwd=REPO)
        assert model["input_source"] == {"commit": MATH_SHA, "path": path, "sha256": digest(raw)}
        return sorted(tuple(s) for s in json.loads(raw)["selected_states"])
    assert (name, model["residues"], model["moves"]) in (
        ("k4_all", 3, 1), ("k4_closed", 3, 1), ("k4_zero_moves", 3, 0))
    # Home bits decoded by residue and absolute position, independently coded
    # as a table rather than the generator's exact-key edge enumeration.
    homes = ((0, 0, 1, 1), (0, 1, 0, 1), (0, 1, 1, 0))
    states = []
    for state in product(range(-1, 6), repeat=4):
        live = [key for key in state if key != -1]
        if len(live) != len(set(live)):
            continue
        if any(key != -1 and homes[key // 2][pos] != key % 2 for pos, key in enumerate(state)):
            continue
        if name == "k4_closed" and len(live) == 3:
            allowed = [set(pos for pos in range(4) if homes[key // 2][pos] == key % 2) for key in live]
            centers = set.intersection(*allowed)
            if centers and any(state[pos] != -1 for pos in centers):
                continue
        states.append(state)
    return states


def all_edges(model):
    if model["type"] == "static":
        repaired = model["name"] == "static_repaired"
        assert model == {"name": "static_repaired" if repaired else "static_failure", "type": "static",
                         "states": ["A", "B", "C"], "logical": [0, 0, 1],
                         "requests": [["flip"]], "initial": 0, "repaired": repaired}
        return [[[2]], [[2] if repaired else []], [[1]]], None
    assert model["type"] == "layout" and model["slots"] == 4
    states = [tuple(s) for s in model["states"]]
    assert states == inherited_family(model)
    assert states[model["initial"]] == (-1, -1, -1, -1)
    requests = [(kind, key) for kind in ("get", "put", "remove") for key in range(2 * model["residues"])]
    assert model["requests"] == [list(a) for a in requests]
    projections, keys, positions = set(), [], []
    for s in states:
        assert len(s) == 4
        p = tuple(-1 if x == -1 else x // 2 for x in s)
        assert p not in projections, "ambiguous visible array"
        projections.add(p)
        k = frozenset(x for x in s if x != -1)
        assert len(k) == sum(x != -1 for x in s)
        keys.append(k)
        positions.append({key: i for i, key in enumerate(s) if key != -1})
    expected = {frozenset(c) for n in range(5)
                for c in combinations(range(2 * model["residues"]), n)}
    assert set(keys) == expected, "static logical coverage missing"
    graph, outcomes = [], []
    for p, old in enumerate(keys):
        row, returned = [], []
        for kind, key in requests:
            present = key in old
            if kind == "get":
                target, survivors, answer, unchanged = old, old, ["old", key] if present else ["absent"], True
            elif kind == "put" and present:
                target, survivors, answer, unchanged = old, old, ["replaced", key], True
            elif kind == "put" and len(old) == 4:
                target, survivors, answer, unchanged = old, old, ["full"], True
            elif kind == "put":
                target, survivors, answer, unchanged = old | {key}, old, ["inserted", key], False
            elif present:
                target, survivors, answer, unchanged = old - {key}, old - {key}, ["removed", key], False
            else:
                target, survivors, answer, unchanged = old, old, ["absent"], True
            ends = [p] if unchanged else [q for q, new in enumerate(keys)
                if new == target and sum(positions[p][k] != positions[q][k] for k in survivors) <= model["moves"]]
            row.append(ends)
            returned.append(answer)
        graph.append(row)
        outcomes.append(returned)
    return graph, outcomes


def verify(certificate):
    model, proof = certificate["model"], certificate["proof"]
    graph, outcomes = all_edges(model)
    tokens = [str(len(graph))]
    for row in graph:
        tokens.append(str(len(row)))
        for ends in row:
            tokens += [str(len(ends))] + [str(q) for q in ends]
    assert digest((" ".join(tokens) + "\n").encode()) == certificate["graph_sha256"], "incomplete/wrong transition graph"
    n = len(graph)
    rank, spoil, strategy = proof["ranks"], proof["spoils"], proof["strategy"]
    assert proof["schema"] == 1 and len(rank) == len(spoil) == len(strategy) == n
    assert all(type(r) is int and 0 <= r <= n for r in rank)
    for p, actions in enumerate(graph):
        if rank[p] == 0:
            assert spoil[p] is None and len(strategy[p]) == len(actions)
            for ends, chosen in zip(actions, strategy[p]):
                assert type(chosen) is int and chosen in ends and rank[chosen] == 0
        else:
            assert strategy[p] is None and type(spoil[p]) is int and 0 <= spoil[p] < len(actions)
            assert all(0 < rank[q] < rank[p] for q in actions[spoil[p]])
            # Also require exact earliest deletion rounds, not arbitrarily
            # inflated well-founded ranks.
            candidates = [1 + max((rank[q] for q in ends), default=0)
                          for ends in actions if all(rank[q] != 0 for q in ends)]
            assert candidates and min(candidates) == rank[p]
    win = [p for p, r in enumerate(rank) if r == 0]
    reachable = set()
    if rank[model["initial"]] == 0:
        queue = deque([model["initial"]])
        while queue:
            p = queue.popleft()
            if p in reachable:
                continue
            reachable.add(p)
            queue.extend(strategy[p])
    if model["type"] == "layout" and win:
        # The chosen controller, not merely the whole winning family, reaches
        # every legal dictionary from the physically empty representation.
        expected = {frozenset(c) for k in range(5)
                    for c in combinations(range(2 * model["residues"]), k)}
        assert {frozenset(k for k in model["states"][p] if k != -1) for p in reachable} == expected
    return {"name": model["name"], "states": n, "winning": len(win),
            "deletion_histogram": dict(sorted(Counter(rank).items())),
            "winning_requests": sum(len(graph[p]) for p in win),
            "reachable_by_certified_strategy": len(reachable),
            "return_contract_sha256": digest(json.dumps(outcomes, separators=(",", ":")).encode())}


def last_hole():
    """Exhaust all placements of the fixed 3-key prefix, not all decoders."""
    old_keys = (0, 1, 2)  # residues 0,0,1; neither home of residue 2 exists
    witnesses = []
    from itertools import permutations
    for state in set(permutations((*old_keys, -1))):
        hole = state.index(-1)
        a, b = list(state), list(state)
        a[hole], b[hole] = 4, 5
        visible_a = [-1 if x == -1 else x // 2 for x in a]
        visible_b = [-1 if x == -1 else x // 2 for x in b]
        assert visible_a == visible_b and set(a) != set(b)
        # Opaque survivor values are equal between continuations, and the two
        # inserted values are chosen equal. Payload bytes cannot distinguish.
        witnesses.append([list(state), a, b])
    assert len(witnesses) == 24
    return {"all_prefix_placements": 24, "witness": sorted(witnesses)[0],
            "scope": "Any fixed decoder, canonical empties, zero survivor movement, no payload encoding; m=4,U=3. Parameterized proof in README.md."}


def main():
    directory = Path(sys.argv[1]) if len(sys.argv) > 1 else HERE / "certificates"
    certificates = [json.loads(p.read_text()) for p in sorted(directory.glob("*.json"))
                    if p.name not in ("build.json", "verification.json")]
    assert {c["model"]["name"] for c in certificates} == {
        "k4_all", "k4_closed", "k4_zero_moves", "sat_u2_d0", "sat_u3_d1", "static_failure", "static_repaired"}
    receipts = [verify(c) for c in certificates]
    by_name = {c["model"]["name"]: c for c in certificates}
    all_k4, closed = by_name["k4_all"], by_name["k4_closed"]
    extracted = [s for s, r in zip(all_k4["model"]["states"], all_k4["proof"]["ranks"]) if r == 0]
    assert extracted == closed["model"]["states"] and len(extracted) == 151
    assert all(by_name["k4_zero_moves"]["proof"]["ranks"])
    assert by_name["static_failure"]["proof"]["ranks"] == [3, 1, 2]
    rejected = []
    corruptions = []
    c = deepcopy(closed); c["proof"]["strategy"][0][0] = len(c["model"]["states"]); corruptions.append(("endpoint_outside_graph", c))
    c = deepcopy(closed); c["model"]["states"][0][0] = 0; corruptions.append(("changed_physical_universe", c))
    c = deepcopy(by_name["static_failure"]); c["proof"]["ranks"][0] = 1; corruptions.append(("nondecreasing_loss_rank", c))
    c = deepcopy(by_name["static_failure"]); c["proof"]["spoils"][1] = 1; corruptions.append(("nonexistent_spoiling_request", c))
    c = deepcopy(closed); c["graph_sha256"] = "0" * 64; corruptions.append(("unbound_transition_graph", c))
    c = deepcopy(closed); c["proof"]["strategy"][0] = []; corruptions.append(("omitted_legal_request", c))
    for name, c in corruptions:
        try:
            verify(c)
        except (AssertionError, IndexError, KeyError, TypeError, ValueError):
            rejected.append(name)
        else:
            raise AssertionError(f"accepted corrupt certificate: {name}")
    result = {"schema": 1, "checker_source_sha256": digest(Path(__file__).read_bytes()),
              "games": receipts, "k4_invariant_recovered_exactly": True,
              "last_hole": last_hole(), "corruptions_rejected": rejected,
              "proof_assistant_formalization": False}
    print(json.dumps(result, indent=2))


if __name__ == "__main__":
    assert __debug__, "run the checker without Python -O"
    main()
