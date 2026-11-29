#!/usr/bin/env python3
"""Independent uniform-family oracle: polynomial arithmetic, ranks, coefficients.

Consumes the Rust program's streaming certificates; does not import its gain
selection or component propagation. Only aggregate receipts are retained.
"""

import hashlib
import itertools
import json
import pathlib
import subprocess
import sys
import time


def polynomial_product(a, b):
    product = 0
    for bit in range(8):
        if (b >> bit) & 1:
            product ^= a << bit
    for bit in range(14, 7, -1):
        if (product >> bit) & 1:
            product ^= 0x11B << (bit - 8)
    return product


MUL = [[polynomial_product(a, b) for b in range(256)] for a in range(256)]
INV = [0] + [next(b for b in range(1, 256) if MUL[a][b] == 1) for a in range(1, 256)]


def rank(rows):
    if not rows:
        return 0
    matrix = [list(row) for row in rows]
    pivot_row = 0
    for column in range(len(matrix[0])):
        pivot = next((i for i in range(pivot_row, len(matrix)) if matrix[i][column]), None)
        if pivot is None:
            continue
        matrix[pivot], matrix[pivot_row] = matrix[pivot_row], matrix[pivot]
        scale = INV[matrix[pivot_row][column]]
        matrix[pivot_row] = [MUL[scale][a] for a in matrix[pivot_row]]
        for i in range(pivot_row + 1, len(matrix)):
            factor = matrix[i][column]
            if factor:
                matrix[i] = [a ^ MUL[factor][b] for a, b in zip(matrix[i], matrix[pivot_row])]
        pivot_row += 1
        if pivot_row == len(matrix):
            break
    return pivot_row


def exact_probes(columns, h, target, forbidden):
    """Optimize by all available cell subsets, not by coefficient/graph search."""
    l = len(columns)
    cells = [[column[v] for column in columns] for v in range(h)]
    cells += [[int(i == j) for i in range(l)] for j in range(l)
              if j != target and j not in forbidden]
    goal = [int(i == target) for i in range(l)]
    for size in range(len(cells) + 1):
        for chosen in itertools.combinations(cells, size):
            if rank(chosen) == rank([*chosen, goal]):
                return size
    raise AssertionError("construction promised exact retrieval")


def run(binary, h):
    process = subprocess.Popen([binary, str(h), "--certificates"], stdout=subprocess.PIPE,
                               text=True, encoding="utf-8")
    assert process.stdout is not None
    header = json.loads(next(process.stdout))
    assert header["kind"] == "code" and header["h"] == h
    l = header["l"]
    assert l == h * (h - 1)
    columns = []
    for id, (u, v, a) in enumerate(header["edges"]):
        assert 0 <= u < v < h and 0 < a < 256
        assert a == (2 if id % 2 == 0 else 8)
        assert id == v * (v - 1) + 2 * u + id % 2
        column = [0] * h
        column[u], column[v] = 1, a
        columns.append(column)
    subsets = 0
    for size in (1, 2, 3):
        for indices in itertools.combinations(range(l), size):
            assert rank([columns[i] for i in indices]) == size, (h, indices)
            subsets += 1

    digest = hashlib.sha256()
    queries = 0
    max_cost = 0
    max_hints = 0
    seen = set()
    gap_histogram = {}
    example = None
    summary = None
    h4_local = None
    for line in process.stdout:
        item = json.loads(line)
        if item["kind"] == "summary":
            summary = item
            break
        assert item["kind"] == "query"
        digest.update(line.encode())
        target = item["target"]
        forbidden = tuple(item["forbidden"])
        assert 0 <= target < l and len(forbidden) <= 2 and len(set(forbidden)) == len(forbidden)
        assert all(0 <= f < l and f != target for f in forbidden)
        key = (target, forbidden)
        assert key not in seen
        seen.add(key)
        q = dict(item["q"])
        assert len(q) == len(item["q"]) <= 3
        assert all(0 <= v < h and 0 < a < 256 for v, a in q.items())
        actual = []
        for id, column in enumerate(columns):
            coefficient = 0
            for v, a in q.items():
                coefficient ^= MUL[a][column[v]]
            if id == target:
                assert coefficient == 1
            elif id in forbidden:
                assert coefficient == 0
            elif coefficient:
                actual.append([id, coefficient])
        assert item["raw"] == actual
        cost = len(q) + len(actual)
        assert cost <= 6 * h - 12
        assert cost == len(q) * (2 * h - len(q) - 1)
        max_cost = max(max_cost, cost)
        max_hints = max(max_hints, len(q))
        if example is None or cost > example["cost"]:
            example = {**item, "cost": cost}
        if h == 3:
            optimum = exact_probes(columns, h, target, forbidden)
            assert optimum <= cost
            gap = cost - optimum
            gap_histogram[str(gap)] = gap_histogram.get(str(gap), 0) + 1
            assert gap == 0
        if h == 4 and target == 3 and forbidden == (0, 4):
            h4_local = {**item, "cost": cost}
        queries += 1
    assert process.wait() == 0
    assert summary is not None
    expected = l * (1 + (l - 1) + (l - 1) * (l - 2) // 2)
    assert queries == expected == summary["queries"]
    assert max_cost == summary["max_cost"] and max_hints == summary["max_hints"]
    # This proves coverage, not merely a count: all valid pairs are present.
    for target in range(l):
        other = [i for i in range(l) if i != target]
        for size in (0, 1, 2):
            for forbidden in itertools.combinations(other, size):
                assert (target, forbidden) in seen

    # Four distinct columns on (0,1) and (0,2) live in three rows.
    obstruction = [i for i, (u, v, _) in enumerate(header["edges"])
                   if u == 0 and v in (1, 2)]
    assert len(obstruction) == 4
    assert rank([columns[i] for i in obstruction]) == 3
    singleton = [1] + [0] * (h - 1)
    assert rank([singleton, columns[0], columns[1]]) == 2
    assert rank([columns[0], columns[0]]) == 1

    exception = None
    if h == 4:
        q = [4, 2, 1, INV[2]]
        scale = INV[12]
        q = [MUL[a][scale] for a in q]
        coefficients = []
        for column in columns:
            value = 0
            for a, b in zip(q, column):
                value ^= MUL[a][b]
            coefficients.append(value)
        assert coefficients[3] == 1 and coefficients[0] == coefficients[4] == 0
        raw_support = [[id, a] for id, a in enumerate(coefficients) if id != 3 and a]
        dense_cost = sum(a != 0 for a in q) + len(raw_support)
        assert dense_cost == 11 and h4_local["cost"] == 12
        assert exact_probes(columns, h, 3, (0, 4)) == dense_cost
        exception = {"target": 3, "forbidden": [0, 4], "normalized_q": q,
                     "raw": raw_support, "cost": dense_cost, "local": h4_local,
                     "independent_exact_subset_optimum": dense_cost}

    return {
        "h": h, "l": l, "xor_only_capacity": (h + 1) ** 2 // 4,
        "rank_subsets": subsets, "query_certificates": queries,
        "max_constructed_probes": max_cost, "max_hint_support": max_hints,
        "query_stream_sha256": digest.hexdigest(), "edges": header["edges"],
        "max_cost_example": example, "exact_h3_probe_gap_histogram": gap_histogram,
        "four_column_obstruction": obstruction, "negative_controls": 3,
        "rust_dynamic_steps": summary["dynamic_steps"],
        "rust_capacity_growth_coordinates": summary["growth_added_coordinates"],
        "h4_counterexample": exception,
        "independent_dynamic_history_checked": False,
    }


def main():
    binary, receipt_path = sys.argv[1:]
    started = time.monotonic()
    batches = []
    assert {2, 8}.isdisjoint({MUL[a][b] for a in (2, 8) for b in (2, 8)})
    for h in range(3, 129):
        if h == 4:
            continue
        f = lambda k: 2 * k * h - k * k - (k * k // 4) - 1
        for m in (1, 2, 3):
            assert min(f(k) for k in range(m, h + 1)) == f(m)
    for h in range(3, 9):
        batches.append(run(binary, h))
        print(json.dumps({"completed_h": h,
                          "query_certificates": batches[-1]["query_certificates"]}), flush=True)
        assert time.monotonic() - started < 120, "frozen batch budget exceeded"
    here = pathlib.Path(__file__).parent
    result = {
        "status": "pass", "field": "GF(256), polynomial 0x11b", "batch": batches,
        "uniform_product_free_set": {"S": [2, 8], "SS": [4, 16, 64]},
        "exactness_numeric_inequality_h": [3, 128], "excluded_h": [4],
        "total_query_certificates": sum(b["query_certificates"] for b in batches),
        "total_rank_subsets": sum(b["rank_subsets"] for b in batches),
        "total_rust_dynamic_steps": sum(b["rust_dynamic_steps"] for b in batches),
        "independent_checker": "Python polynomial multiplication, Gaussian ranks, coefficient identities",
        "exact_probe_optimizer": "all available cell subsets for every H=3 query",
        "evidence_limits": ["no formal proof-kernel run", "no concurrent publication check",
                            "dynamic value history is Rust same-source evidence",
                            "not a hardware benchmark or a worldwide-priority result"],
        "source_sha256": {name: hashlib.sha256((here / name).read_bytes()).hexdigest()
                          for name in ("gain_family.rs", "verify_gain_family.py")},
    }
    pathlib.Path(receipt_path).write_text(json.dumps(result, indent=2) + "\n")
    print(json.dumps({k: result[k] for k in ("status", "total_query_certificates", "total_rank_subsets")}))


if __name__ == "__main__":
    main()
