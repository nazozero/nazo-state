#!/usr/bin/env python3
"""Construct exact finite controls and feed their explicit graph to Rust.

The checker does not import this procedural move generator.
"""
from hashlib import sha256
from itertools import combinations, product
import json
from pathlib import Path
import subprocess
import sys

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[2]
MATH_SHA = "01e9e2854fe21bc0289307db580907ab8b51921b"
EDGES = ((0, 1), (2, 3), (0, 2), (1, 3), (0, 3), (1, 2))


def digest(data):
    return sha256(data).hexdigest()


def k4_states(star_rule):
    result = []
    for size in range(5):
        for keys in combinations(range(6), size):
            degree = [sum(v in EDGES[key] for key in keys) for v in range(4)]
            for positions in product(*(EDGES[key] for key in keys)):
                if len(set(positions)) != size:
                    continue
                if star_rule and size == 3 and 3 in degree and degree.index(3) in positions:
                    continue
                state = [-1] * 4
                for key, pos in zip(keys, positions):
                    state[pos] = key
                result.append(tuple(state))
    return sorted(result)


def move_one(state, budget):
    yield state
    if budget:
        for src, key in enumerate(state):
            if key == -1:
                continue
            for dst, empty in enumerate(state):
                if empty == -1:
                    out = list(state)
                    out[dst], out[src] = key, -1
                    yield tuple(out)


def successors(state, kind, key, budget):
    present = key in state
    if kind == "get" or (kind == "put" and present) or (kind == "remove" and not present):
        return {state}
    if kind == "put":
        if -1 not in state:
            return {state}
        result = set()
        for moved in move_one(state, budget):
            for pos, value in enumerate(moved):
                if value == -1:
                    out = list(moved)
                    out[pos] = key
                    result.add(tuple(out))
        return result
    out = list(state)
    out[out.index(key)] = -1
    return set(move_one(tuple(out), budget))


def layout_model(name, states, residues, budget, source):
    index = {s: i for i, s in enumerate(states)}
    requests = [(kind, key) for kind in ("get", "put", "remove") for key in range(2 * residues)]
    graph = [[sorted(index[t] for t in successors(s, kind, key, budget) if t in index)
              for kind, key in requests] for s in states]
    return {"name": name, "type": "layout", "slots": 4, "residues": residues,
            "moves": budget, "states": states, "requests": requests,
            "initial": index[(-1,) * 4], "input_source": source}, graph


def main():
    if len(sys.argv) != 3:
        raise SystemExit("usage: build_games.py kernel-executable output-directory")
    binary, out = Path(sys.argv[1]).resolve(), Path(sys.argv[2]).resolve()
    out.mkdir(parents=True, exist_ok=True)
    fixtures = []
    for name, star, budget in (("k4_all", False, 1), ("k4_closed", True, 1),
                               ("k4_zero_moves", False, 0)):
        fixtures.append(layout_model(name, k4_states(star), 3, budget,
                                     {"kind": "K4 endpoint enumeration", "star_rule": star}))
    for residues, budget in ((2, 0), (3, 1)):
        path = f"research/round2-math-foundations/results/origin/anchors/m4-u{residues}-d{budget}.json"
        raw = subprocess.check_output(["git", "show", f"{MATH_SHA}:{path}"], cwd=REPO)
        report = json.loads(raw)
        states = sorted(tuple(s) for s in report["selected_states"])
        fixtures.append(layout_model(f"sat_u{residues}_d{budget}", states, residues, budget,
                                     {"commit": MATH_SHA, "path": path, "sha256": digest(raw)}))
    for repaired in (False, True):
        fixtures.append(({"name": "static_repaired" if repaired else "static_failure", "type": "static",
                          "states": ["A", "B", "C"], "logical": [0, 0, 1],
                          "requests": [["flip"]], "initial": 0, "repaired": repaired},
                         [[[2]], [[2] if repaired else []], [[1]]]))
    receipt = {"schema": 1, "kernel_source_sha256": digest((HERE / "kernel.rs").read_bytes()),
               "builder_source_sha256": digest(Path(__file__).read_bytes()), "games": []}
    for model, graph in fixtures:
        tokens = [str(len(graph))]
        for row in graph:
            tokens.append(str(len(row)))
            for ends in row:
                tokens.extend([str(len(ends)), *(str(q) for q in ends)])
        graph_bytes = (" ".join(tokens) + "\n").encode()
        proof = json.loads(subprocess.check_output([str(binary)], input=graph_bytes, timeout=45))
        certificate = {"model": model, "graph_sha256": digest(graph_bytes), "proof": proof}
        raw = (json.dumps(certificate, separators=(",", ":")) + "\n").encode()
        path = out / (model["name"] + ".json")
        path.write_bytes(raw)
        receipt["games"].append({"name": model["name"], "states": len(graph),
                                 "requests": sum(map(len, graph)), "edges": sum(len(v) for row in graph for v in row),
                                 "winning": proof["ranks"].count(0), "maximum_rank": max(proof["ranks"]),
                                 "bytes": len(raw), "sha256": digest(raw)})
    (out / "build.json").write_text(json.dumps(receipt, indent=2) + "\n")
    print(json.dumps(receipt, indent=2))


if __name__ == "__main__":
    main()
