#!/usr/bin/env python3
"""Independent check of the joint-output vector-potential hypothesis.

Enumeration uses binary hint columns directly, never graph contractions or
the root's candidate evaluator. Adaptive DP consumes full cell truth tables.
"""
from collections import Counter
import hashlib
import itertools as it
import json
from pathlib import Path

from acceptance import exact_truth_tree, q_witness, tree_optimum


def dot_labels(column, labels):
    answer = 0
    for i, value in enumerate(labels):
        if column & (1 << i):
            answer ^= value
    return answer


def batch_witness(case):
    columns, h, targets = case["columns"], case["hints"], tuple(case["targets"])
    forbidden = set(case.get("forbidden", []))
    assert targets and len(set(targets)) == len(targets)
    assert set(targets).isdisjoint(forbidden)
    hc = case.get("hint_costs", [1] * h)
    rc = case.get("raw_costs", [1] * len(columns))
    assert all(c >= 0 for c in hc + rc)
    allowed = [i for i in range(len(columns)) if i not in targets and i not in forbidden]
    best = None
    # At most 2^(H*k) assignments; reject accidental unbounded runs.
    assert h * len(targets) <= 20
    for labels in it.product(range(1 << len(targets)), repeat=h):
        if any(dot_labels(columns[t], labels) != 1 << j for j, t in enumerate(targets)):
            continue
        if any(dot_labels(columns[t], labels) for t in forbidden):
            continue
        hs = [i for i, v in enumerate(labels) if v]
        rs = [i for i in allowed if dot_labels(columns[i], labels)]
        cost = sum(hc[i] for i in hs) + sum(rc[i] for i in rs)
        if best is None or (cost, labels) < (best["cost"], tuple(best["labels"])):
            best = {"labels": list(labels), "hints": hs, "raw": rs, "cost": cost}
    return best


def batch_tree(case):
    columns, h, targets = case["columns"], case["hints"], case["targets"]
    assert len(columns) <= 8
    forbidden = set(case.get("forbidden", []))
    allowed = [i for i in range(len(columns)) if i not in targets and i not in forbidden]
    hc = case.get("hint_costs", [1] * h)
    rc = case.get("raw_costs", [1] * len(columns))
    states = range(1 << len(columns))
    tables = [[sum(((column >> row) & 1) * ((x >> t) & 1)
                   for t, column in enumerate(columns)) % 2 for x in states] for row in range(h)]
    tables += [[(x >> t) & 1 for x in states] for t in allowed]
    outputs = [sum(((x >> t) & 1) << j for j, t in enumerate(targets)) for x in states]
    return exact_truth_tree(tables, outputs, hc + [rc[t] for t in allowed])


def verify_batch(case, witness, exhaust_values=True):
    columns, targets = case["columns"], case["targets"]
    h = case["hints"]
    forbidden = set(case.get("forbidden", []))
    allowed = set(range(len(columns))) - set(targets) - forbidden
    assert len(witness["raw"]) == len(set(witness["raw"]))
    assert set(witness["raw"]) <= allowed
    hc = case.get("hint_costs", [1] * h)
    rc = case.get("raw_costs", [1] * len(columns))
    assert witness["cost"] == sum(hc[i] for i in witness["hints"]) + sum(rc[i] for i in witness["raw"])
    coefficients = [dot_labels(g, witness["labels"]) for g in columns]
    cancelled = [v ^ (v if i in witness["raw"] else 0) for i, v in enumerate(coefficients)]
    expected = [0] * len(columns)
    for j, t in enumerate(targets):
        expected[t] = 1 << j
    assert cancelled == expected
    assert witness["hints"] == [i for i, v in enumerate(witness["labels"]) if v]
    if not exhaust_values:
        return
    assert len(columns) <= 12, "explicit raw-value enumeration must have a bounded domain"
    for x in range(1 << len(columns)):
        decoded = 0
        for h in witness["hints"]:
            y = sum(((g >> h) & 1) * ((x >> t) & 1) for t, g in enumerate(columns)) % 2
            if y:
                decoded ^= witness["labels"][h]
        for t in witness["raw"]:
            if (x >> t) & 1:
                decoded ^= coefficients[t]
        assert decoded == sum(((x >> t) & 1) << j for j, t in enumerate(targets))


def exhaustive_small():
    counts = Counter()
    stream = hashlib.sha256()
    for h in range(1, 4):
        options = [g for g in range(1 << h) if g.bit_count() <= 2]
        for length in [2, 3]:
            for first, second in it.product(options[1:], repeat=2):
                for rest in it.product(options, repeat=length - 2):
                    for forbidden_last in ([False] if length == 2 else [False, True]):
                        for weighted in [False, True]:
                            case = {"hints": h, "columns": [first, second, *rest], "targets": [0, 1],
                                    "forbidden": [2] if forbidden_last else [],
                                    "hint_costs": [i % 3 if weighted else 1 for i in range(h)],
                                    "raw_costs": [(i + 1) % 3 if weighted else 1 for i in range(length)]}
                            witness = batch_witness(case)
                            actual = batch_tree(case)
                            assert actual == (None if witness is None else witness["cost"]), (case, witness, actual)
                            if witness is not None:
                                verify_batch(case, witness)
                            counts[f"H{h}_L{length}"] += 1
                            counts["feasible" if witness is not None else "infeasible"] += 1
                            stream.update(json.dumps([case, witness, actual], sort_keys=True).encode() + b"\n")
    return {"counts": dict(counts), "cases": counts["feasible"] + counts["infeasible"],
            "case_witness_stream_sha256": stream.hexdigest()}


def cycle_cases():
    checked = []
    for n in range(3, 7):
        columns = [(1 << i) | (1 << ((i + 1) % n)) for i in range(n)]
        for k in range(1, min(3, n - 1) + 1):
            case = {"hints": n, "columns": columns, "targets": list(range(k))}
            witness = batch_witness(case)
            adaptive = batch_tree(case)
            assert witness["cost"] == adaptive == k + 1
            verify_batch(case, witness)
            singles = []
            singleton_supports = []
            for j in range(k):
                single = {"hints": n, "columns": columns, "target": j,
                          "forbidden": [t for t in range(k) if t != j]}
                sw = q_witness(single)
                assert sw["cost"] == tree_optimum(single) == 1 + min(j + 1, k - j)
                singles.append(sw["cost"])
                singleton_supports.append(sw)
            sh = set().union(*(set(w["hints"]) for w in singleton_supports))
            sr = set().union(*(set(w["raw"]) for w in singleton_supports))
            checked.append({"n": n, "k": k, "batch": witness, "adaptive": adaptive,
                            "single_costs": singles, "sum_separate_charges": sum(singles),
                            "union_of_chosen_singleton_supports": len(sh) + len(sr)})
        # All n cycle edges independently requested is impossible: XOR of all
        # hint columns is zero, whereas XOR of the required target basis is not.
        if n <= 4:
            impossible = {"hints": n, "columns": columns, "targets": list(range(n))}
            assert batch_witness(impossible) is None and batch_tree(impossible) is None
    return {"cases": checked, "boundary_n_k_plus_one_checked": [[3, 2], [4, 3]],
            "all_cycle_edges_requested": "infeasible for independently enumerated n=3,4",
            "comparison_limit": "quadratic expression is separate charged executions; it is not an optimal shared-union lower bound"}


def three_terminal_controls():
    # Terminals 0,a,b have labels 0,1,2. One nonterminal c has 4 possible
    # binary-vector labels but only 3 terminal labels. Exhaust all K4 costs.
    edges = [(0, 1), (0, 2), (0, 3), (1, 2), (1, 3), (2, 3)]
    columns = [1, 2] + [(0 if u == 0 else 1 << (u - 1)) |
                        (0 if v == 0 else 1 << (v - 1)) for u, v in edges]
    examples = []
    checked = 0
    for costs in it.product(range(3), repeat=len(edges)):
        def value(label):
            values = [0, 1, 2, label]
            return sum(w for (u, v), w in zip(edges, costs) if values[u] != values[v])
        vector_opt = min(value(t) for t in range(4))
        partition_opt = min(value(t) for t in range(3))
        assert vector_opt == partition_opt
        assert value(0) <= value(3)
        checked += 1
        if costs in [(1, 1, 1, 1, 1, 1), (0, 2, 1, 2, 0, 1), (0, 0, 0, 0, 0, 0)]:
            case = {"hints": 3, "columns": columns, "targets": [0, 1],
                    "hint_costs": [0, 0, 0], "raw_costs": [0, 0, *costs]}
            witness = batch_witness(case)
            adaptive = batch_tree(case)
            assert witness["cost"] == adaptive == partition_opt
            verify_batch(case, witness)
            examples.append({"edge_costs": costs, "optimum": partition_opt, "witness": witness})
    return {"K4_edge_cost_assignments": checked, "adaptive_examples": examples,
            "NP_hardness_status": "finite checks validate reduction examples; hardness requires the cited general three-terminal theorem"}


def grounded_cycle_cases():
    counts = Counter()
    examples = []
    stream = hashlib.sha256()
    for n in range(3, 7):
        for k in range(1, min(3, n - 1) + 1):
            for ground in range(n):
                remaining = [v for v in range(n) if v != ground]
                labels = {v: 1 << i for i, v in enumerate(remaining)}
                labels[ground] = 0
                columns = [labels[i] | labels[(i + 1) % n] for i in range(n)]
                case = {"hints": n - 1, "columns": columns, "targets": list(range(k))}
                witness = batch_witness(case)
                adaptive = batch_tree(case)
                expected = k + 1 + int(0 < ground < k and n > k + 1)
                assert witness["cost"] == adaptive == expected, (n, k, ground, witness, expected)
                verify_batch(case, witness)
                counts["extra_one_read" if expected == k + 2 else "no_read_penalty"] += 1
                item = {"n": n, "k": k, "ground": ground, "optimum": expected,
                        "witness": witness}
                stream.update(json.dumps(item, sort_keys=True).encode() + b"\n")
                if n == 4 and k == 2:
                    examples.append(item)
    return {"cases": sum(counts.values()), "counts": dict(counts),
            "formula": "k+1 + [ground is strictly inside target path and n>k+1]",
            "witness_stream_sha256": stream.hexdigest(), "examples": examples}


def unit_clone_controls():
    edges = [(0, 1), (0, 2), (0, 3), (1, 2), (1, 3), (2, 3)]
    h, multiplier = 3, 4
    checked = 0
    stream = hashlib.sha256()
    examples = []
    for subset in range(1 << len(edges)):
        selected = [edge for i, edge in enumerate(edges) if subset & (1 << i)]
        columns = [1, 2]
        for u, v in selected:
            g = (0 if u == 0 else 1 << (u - 1)) | (0 if v == 0 else 1 << (v - 1))
            columns.extend([g] * multiplier)
        case = {"hints": h, "columns": columns, "targets": [0, 1]}
        witness = batch_witness(case)
        verify_batch(case, witness, exhaust_values=False)
        def cut(label):
            values = [0, 1, 2, label]
            return sum(values[u] != values[v] for u, v in selected)
        exact_cut = min(cut(label) for label in range(3))
        assert witness["cost"] // multiplier == exact_cut
        assert witness["cost"] == multiplier * cut(witness["labels"][2]) + len(witness["hints"])
        item = {"edges": selected, "minimum_cut": exact_cut, "decoder_cost": witness["cost"],
                "raw_columns": len(columns), "witness": witness}
        stream.update(json.dumps(item, sort_keys=True).encode() + b"\n")
        if subset in [0, 21, 63]:
            examples.append(item)
        checked += 1
    return {"graphs": checked, "H": h, "M": multiplier, "all_cell_costs": 1,
            "actual_independent_parallel_raw_columns": True,
            "verification": "complete label enumeration and full coordinate coefficients; no large truth table",
            "case_stream_sha256": stream.hexdigest(), "examples": examples}


def main():
    out = Path(__file__).with_name("batch-receipt.json")
    receipt = {"status": "passed", "hypothesis": "root batch vector-potential characterization",
               "scope": "independent GF(2) raws, fixed encoding, fixed nonnegative cell costs, all outputs required",
               "small": exhaustive_small(), "cycles": cycle_cases(),
               "one_redundant_hint_removed": grounded_cycle_cases(),
               "multiway_cut": three_terminal_controls(),
               "unit_parallel_reduction": unit_clone_controls(),
               "source_sha256": {p.name: hashlib.sha256(p.read_bytes()).hexdigest()
                                 for p in [Path(__file__), Path(__file__).with_name("acceptance.py")]},
               "graph_cut_imported": False, "H5_search_executed": False, "timings": False}
    out.write_text(json.dumps(receipt, indent=2) + "\n")
    print(json.dumps({"status": "passed", "small_cases": receipt["small"]["cases"],
                      "cycle_cases": len(receipt["cycles"]["cases"]),
                      "grounded_cycle_cases": receipt["one_redundant_hint_removed"]["cases"],
                      "unit_parallel_graphs": receipt["unit_parallel_reduction"]["graphs"],
                      "terminal_weight_cases": receipt["multiway_cut"]["K4_edge_cost_assignments"]}))


if __name__ == "__main__":
    main()
