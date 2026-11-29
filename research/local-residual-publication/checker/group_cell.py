#!/usr/bin/env python3
"""Independent coherent checks for one fixed visible-group seal cell.

Enumerate all 2-bit delta vectors for two fixed odd leaf groups. For every
nonzero epsilon, construct the tree increment independently by routing the
remaining visible residual, and compare its support with the cut/mode formula.
Execute a minimum-support candidate against a direct visible array. This is
depth-one algebra plus one short mixed sequence, not concurrent reader histories,
Rust validation, arbitrary matrices, or a universal publication lower bound.
"""

from __future__ import annotations

import argparse
import hashlib
import itertools
import json
import time
from collections import Counter
from pathlib import Path


class Failure(Exception):
    def __init__(self, certificate):
        self.certificate = certificate
        super().__init__(json.dumps(certificate, sort_keys=True))


class BudgetExceeded(Exception):
    pass


def require(condition, **certificate):
    if not condition:
        raise Failure(certificate)


def xor_sum(values):
    result = 0
    for value in values:
        result ^= value
    return result


def make_model(n, group):
    tree = [(0 if vertex <= 3 else (vertex - 2) // 2, vertex)
            for vertex in range(1, n)]
    require(all(sum(vertex in edge for edge in tree) == 1 for vertex in group),
            reason="group_member_not_leaf", n=n, group=group)
    final_column = tuple(sorted((*group, *((0,) if len(group) % 2 else ()))))
    columns = tree + [final_column]
    rows = [[cell for cell, support in enumerate(columns) if vertex in support]
            for vertex in range(n)]
    require(max(map(len, rows[1:])) <= 3, reason="visible_degree_exceeded", rows=rows)
    cuts = []
    for removed, (_, child) in enumerate(tree):
        seen, todo = {child}, [child]
        while todo:
            vertex = todo.pop()
            for edge, support in enumerate(tree):
                if edge != removed and vertex in support:
                    neighbor = support[0] ^ support[1] ^ vertex
                    if neighbor not in seen:
                        seen.add(neighbor)
                        todo.append(neighbor)
        require(0 not in seen, reason="bad_tree_cut", edge=removed)
        cuts.append(seen)
    parity = [len(set(group) & cut) % 2 for cut in cuts]
    return {"n": n, "group": tuple(group), "tree": tree, "columns": columns,
            "rows": rows, "cuts": cuts, "parity": parity}


def route_encode(model, full_values):
    """Independent tree encoding by routing every visible value to the root."""
    require(xor_sum(full_values) == 0, reason="nonzero_total_tree_residual", values=full_values)
    cells = [0] * len(model["tree"])
    for target in range(1, model["n"]):
        vertex = target
        while vertex:
            cells[vertex - 1] ^= full_values[target]
            vertex = model["tree"][vertex - 1][0]
    return cells


def initial(model):
    visible = [vertex % 4 for vertex in range(1, model["n"])]
    values = (xor_sum(visible), *visible)
    words = tuple((value, 0, 0, 0) for value in route_encode(model, values)) + ((0, 0, 0, 0),)
    return values, words


def decode(model, words, vertex):
    footprint = [words[cell] for cell in model["rows"][vertex]]
    if not footprint:
        return 0
    maximum = max(word[2] for word in footprint)
    projected = xor_sum(base ^ delta for base, delta, _, _ in footprint)
    if not any(seal for _, _, generation, seal in footprint if generation == maximum):
        projected ^= xor_sum(delta for _, delta, generation, _ in footprint if generation == maximum)
    return projected


def candidate_family(model, deltas):
    group = model["group"]
    residual = [0] * model["n"]
    for vertex, delta in zip(group, deltas):
        residual[vertex] = delta
    residual[0] = xor_sum(deltas)
    q0 = [xor_sum(residual[vertex] for vertex in cut) for cut in model["cuts"]]
    parity = model["parity"]
    support = [edge for edge, bit in enumerate(parity) if bit]
    fixed = sum(bool(q0[edge]) for edge, bit in enumerate(parity) if not bit)
    frequencies = Counter(q0[edge] for edge in support if q0[edge] != 0)
    candidates = []
    for epsilon in (1, 2, 3):
        remaining = list(residual)
        for vertex in model["columns"][-1]:
            remaining[vertex] ^= epsilon
        routed = route_encode(model, remaining)
        affine = [value ^ (epsilon if bit else 0) for value, bit in zip(q0, parity)]
        require(routed == affine, reason="cut_routing_disagreement", n=model["n"],
                deltas=deltas, epsilon=epsilon, routed=routed, affine=affine)
        plan = [(edge, delta) for edge, delta in enumerate(routed) if delta]
        plan.append((len(model["tree"]), epsilon))
        actual = len(plan)
        formula = 1 + fixed + len(support) - frequencies[epsilon]
        require(actual == formula, reason="support_formula", deltas=deltas,
                epsilon=epsilon, plan=plan, actual=actual, formula=formula)
        full = [0] * model["n"]
        for cell, delta in plan:
            for vertex in model["columns"][cell]:
                full[vertex] ^= delta
        require(full == residual, reason="incorrect_complete_residual", deltas=deltas,
                epsilon=epsilon, computed=full, expected=residual)
        candidates.append({"epsilon": epsilon, "stores": actual, "plan": plan})
    maximum_frequency = max(frequencies.values(), default=0)
    mode_minimum = 1 + fixed + len(support) - maximum_frequency
    brute_minimum = min(candidate["stores"] for candidate in candidates)
    require(mode_minimum == brute_minimum, reason="nonzero_mode_not_optimal", deltas=deltas,
            mode_minimum=mode_minimum, candidates=candidates)
    winner = min(candidates, key=lambda candidate: (candidate["stores"], candidate["epsilon"]))
    return winner, {"F": fixed, "S_size": len(support),
                    "nonzero_frequencies": dict(frequencies), "family_minimum": brute_minimum,
                    "candidate_costs": {str(item["epsilon"]): item["stores"] for item in candidates}}


def execute(model, values, words, plan, desired, generation, inspect, context):
    require(len(set(cell for cell, _ in plan)) == len(plan), reason="duplicate_install", plan=plan)
    current = list(words)
    if not plan:
        require(tuple(values) == tuple(desired), reason="empty_plan_changes_value", context=context)
        inspect(model, current, values, context)
        return tuple(values), tuple(current)
    changed_visible = {vertex for vertex in range(1, model["n"]) if values[vertex] != desired[vertex]}
    require(changed_visible <= set(model["columns"][plan[-1][0]]),
            reason="final_cell_coverage", changed=sorted(changed_visible), plan=plan)
    for position, (cell, delta) in enumerate(plan):
        base, previous_delta, previous_generation, _ = current[cell]
        require(delta != 0 and generation > previous_generation,
                reason="invalid_install", cell=cell, generation=generation, word=current[cell], delta=delta)
        final = position + 1 == len(plan)
        current[cell] = base ^ previous_delta, delta, generation, int(final)
        inspect(model, current, desired if final else values,
                {**context, "installed_cell": cell, "committed": final})
    projection = [xor_sum(current[cell][0] ^ current[cell][1] for cell in row) for row in model["rows"]]
    require(projection == list(desired), reason="committed_projection", context=context,
            image=current, projected=projection, expected=desired)
    return tuple(desired), tuple(current)


def target_values(values, group, deltas):
    desired = list(values)
    for vertex, delta in zip(group, deltas):
        desired[vertex] ^= delta
    desired[0] = xor_sum(desired[1:])
    return desired


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", type=Path)
    parser.add_argument("--seconds", type=float, default=10.0)
    parser.add_argument("--max-images", type=int, default=20_000)
    args = parser.parse_args()
    receipt = {"schema": 1, "scope": "one fixed odd leaf-group cell; 2-bit coherent algebra",
               "delta_alphabet": [0, 1, 2, 3], "epsilon_alphabet": [1, 2, 3],
               "reader_interleavings": False, "rust_implementation_checked": False,
               "fresh_serial_generations": True, "dynamic_groups": False,
               "operand_scope": "prepared exact deltas at serial quiescent boundaries",
               "optimality_scope": "only the fixed-f, epsilon-nonzero affine family",
               "all_zero_request": "normalize to zero stores; family minimum still checked",
               "limits": {"seconds": args.seconds, "max_images": args.max_images},
               "cases": [], "mixed_sequence": [], "controls": {}, "unexpected": [],
               "checked_images": 0, "visible_label_checks": 0, "complete": False,
               "source_sha256": {Path(__file__).name: hashlib.sha256(Path(__file__).read_bytes()).hexdigest()}}
    deadline = time.monotonic() + args.seconds
    digest = hashlib.sha256()

    def save():
        if args.out:
            args.out.write_text(json.dumps(receipt, indent=2) + "\n")

    def inspect(model, words, expected, context):
        receipt["checked_images"] += 1
        if receipt["checked_images"] > args.max_images or time.monotonic() > deadline:
            raise BudgetExceeded("coherent-image or elapsed-time limit reached")
        for vertex in range(1, model["n"]):
            actual = decode(model, words, vertex)
            require(actual == expected[vertex], reason="visible_value_mismatch", n=model["n"],
                    group=model["group"], vertex=vertex, actual=actual,
                    expected=expected, image=words, context=context)
        receipt["visible_label_checks"] += model["n"] - 1
        digest.update(json.dumps((model["n"], words, expected), separators=(",", ":")).encode())

    save()
    try:
        for n, group in ((6, (2, 4, 5)), (9, (4, 5, 6, 7, 8))):
            model = make_model(n, group)
            values, initial_words = initial(model)
            counts = {"delta_vectors": 0, "epsilon_candidates": 0, "nonzero_requests": 0,
                      "noops": 0, "installation_stores": 0, "one_store_requests": 0}
            histogram = Counter()
            first_image_count = receipt["checked_images"]
            inspect(model, initial_words, values, {"initial": True})
            for deltas in itertools.product(range(4), repeat=len(group)):
                winner, formula = candidate_family(model, deltas)
                counts["delta_vectors"] += 1
                counts["epsilon_candidates"] += 3
                if not any(deltas):
                    counts["noops"] += 1
                    plan = []
                    receipt["controls"][f"n{n}_zero_request"] = {"family_minimum": formula["family_minimum"],
                        "actual_normalized_stores": 0, "generation_consumed": False}
                else:
                    counts["nonzero_requests"] += 1
                    plan = winner["plan"]
                    counts["one_store_requests"] += int(len(plan) == 1)
                counts["installation_stores"] += len(plan)
                histogram[len(plan)] += 1
                execute(model, values, initial_words, plan, target_values(values, group, deltas), 1,
                        inspect, {"deltas": deltas, "epsilon": winner["epsilon"]})
            require(counts["delta_vectors"] == 4 ** len(group), reason="incomplete_delta_enumeration", counts=counts)
            require(counts["one_store_requests"] == 3, reason="unexpected_one_store_class", counts=counts)
            receipt["cases"].append({"vertices": n, "hidden_root": 0, "group": group,
                "initial_visible": values[1:], "final_column": model["columns"][-1],
                "group_parity": len(group) % 2, "p": model["parity"],
                "max_visible_incidence": max(map(len, model["rows"][1:])),
                "parameterized_16bit_group_payload_bits": 16 * len(group),
                "tests_enumerate_only_2bit_values": True, "request_depth": 1,
                "counts": counts, "actual_store_histogram": dict(histogram),
                "checked_images": receipt["checked_images"] - first_image_count,
                "complete_delta_epsilon_space": True})
            save()

        # A zero q0 mode cannot be selected as the mandatory nonzero final-cell
        # increment. This also shows the family optimum need not beat a single.
        small = make_model(6, (2, 4, 5))
        winner, formula = candidate_family(small, (1, 0, 0))
        require(winner["stores"] == 3, reason="zero_mode_control", formula=formula)
        receipt["controls"]["zero_mode_is_not_admissible"] = {
            "vertices": 6, "group": small["group"], "deltas": [1, 0, 0],
            "family": formula, "if_zero_were_wrongly_admitted": 2,
            "ordinary_single_tree_stores": 1,
            "meaning": "nonzero-family optimum is not a universal publication lower bound"}

        # One short serial sequence exercises both directions of interoperation,
        # retained old seals, and absorption of an earlier group-cell delta.
        model = make_model(9, (4, 5, 6, 7, 8))
        values, words = initial(model)
        sequence = [("single", 1, 3), ("group", (1, 0, 2, 3, 1)),
                    ("single", 4, 1), ("group", (2, 2, 2, 2, 2))]
        for generation, request in enumerate(sequence, 1):
            if request[0] == "single":
                _, vertex, delta = request
                desired = target_values(values, (vertex,), (delta,))
                path, cursor = [], vertex
                while cursor:
                    path.append(cursor - 1)
                    cursor = model["tree"][cursor - 1][0]
                plan = [(cell, delta) for cell in reversed(path)]
                details = {"kind": "single", "vertex": vertex, "delta": delta}
            else:
                deltas = request[1]
                winner, _ = candidate_family(model, deltas)
                plan = winner["plan"]
                desired = target_values(values, model["group"], deltas)
                details = {"kind": "group", "deltas": deltas, "epsilon": winner["epsilon"]}
            values, words = execute(model, values, words, plan, desired, generation, inspect, details)
            receipt["mixed_sequence"].append({**details, "generation": generation, "stores": len(plan),
                                               "visible_after": values[1:]})
        receipt["complete"] = True
        receipt["coherent_image_sha256"] = digest.hexdigest()
    except Failure as error:
        receipt["unexpected"].append(error.certificate)
    except BudgetExceeded as error:
        receipt["budget_error"] = str(error)
    save()
    if not args.out:
        print(json.dumps(receipt, indent=2))
    if not receipt["complete"]:
        raise SystemExit(1)


if __name__ == "__main__":
    main()
