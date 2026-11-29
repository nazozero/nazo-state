#!/usr/bin/env python3
"""Complete certificate for the fixed one-bit decoder (not its discovery scan).

State IDs enumerate all physical (selector, exact-array) states, not a quotient.
Successors/ranks are generated after the quotient kernel only as a convenience;
the independent checker must reconstruct the full physical transition relation.
"""
import json
from pathlib import Path
import check_seed as model
import search_selector as search

MASKS = ((3, 5, 9, 3), (3, 5, 6, 3))


def certificate(masks_by_selector=MASKS):
    arrays = model.arrays()
    graph = model.game(arrays)
    allowed = {i for i, s in enumerate(arrays)
               if any(search.accepts(s, masks) for masks in masks_by_selector)}
    winning, layers = search.kernel(allowed, graph)
    rank = {i: r for r, layer in enumerate(layers, start=1) for i in layer}
    physical = [(c, i) for c, masks in enumerate(masks_by_selector)
                for i in sorted(allowed) if search.accepts(arrays[i], masks)]
    index = {p: i for i, p in enumerate(physical)}
    representatives = {i: min(index[(c, i)] for c in range(2) if (c, i) in index)
                       for i in allowed}
    proof = []
    for c, i in physical:
        if i in winning:
            choices = []
            for (kind, key), targets in graph[i]:
                j = min(t for t in targets if t in winning)
                # Retain the old selector when that endpoint permits it.
                successor = index.get((c, j), representatives[j])
                choices.append([kind, key, successor])
            proof.append({"rank": None, "successors": choices})
        else:
            for (kind, key), targets in graph[i]:
                valid = [j for j in targets if j in allowed]
                if all(j in rank and rank[j] < rank[i] for j in valid):
                    proof.append({"rank": rank[i], "spoiler": [kind, key]})
                    break
            else:
                raise AssertionError("no lower-rank spoiling action")
    return {"format": "nazo-selector-safety-v1", "m": 4, "u": 4, "d": 1,
            "home_zero_masks_by_selector": masks_by_selector,
            "state_order": "selector ascending, exact slot array lexicographic",
            "key_encoding": "key=2*residue+home; -1 is canonical empty",
            "selector_cost": "one persistent bit; at most one bit write per update",
            "operation_boundary": "sequential atomic completed operation",
            "states": [[c, list(arrays[i])] for c, i in physical],
            "proof": proof,
            "initial": index[(0, arrays.index((-1, -1, -1, -1)))],
            "self_loop_requests": "get(k); replace(present k); delete(absent k)",
            "unrestricted_zero_metadata_model_decided": False}


if __name__ == "__main__":
    import argparse
    parser = argparse.ArgumentParser()
    parser.add_argument("output", nargs="?")
    parser.add_argument("--negative-control", action="store_true")
    args = parser.parse_args()
    target = Path(args.output) if args.output else None
    result = certificate((MASKS[0], (3, 5, 9, 12)) if args.negative_control else MASKS)
    serialized = json.dumps(result, separators=(",", ":")) + "\n"
    if target is None:
        print(serialized, end="")
    else:
        target.write_text(serialized)
        counts = {}
        for row in result["proof"]:
            r = row["rank"]
            label = "winning" if r is None else f"rank_{r}"
            counts[label] = counts.get(label, 0) + 1
        print(json.dumps({"physical_states": len(result["states"]),
                          "status_counts": counts,
                          "winning_state_requests": sum(len(r.get("successors", []))
                                                        for r in result["proof"]),
                          "certificate_bytes": len(serialized)}))
