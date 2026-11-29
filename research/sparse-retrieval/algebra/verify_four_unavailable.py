#!/usr/bin/env python3
"""Independent bounded checker for the explicit four-unavailable code.

Uses Python modular arithmetic, Gaussian ranks and cell-subset optimization;
does not import the Rust graph/component implementation.
"""

import hashlib
import itertools
import json
import math
import pathlib
import subprocess
import sys
import time


P = 257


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
        scale = pow(matrix[pivot_row][column], -1, P)
        matrix[pivot_row] = [a * scale % P for a in matrix[pivot_row]]
        for i in range(pivot_row + 1, len(matrix)):
            factor = matrix[i][column]
            if factor:
                matrix[i] = [(a - factor * b) % P for a, b in zip(matrix[i], matrix[pivot_row])]
        pivot_row += 1
        if pivot_row == len(matrix):
            break
    return pivot_row


def exact_probes(columns, h, target, forbidden):
    l = len(columns)
    cells = [[column[v] for column in columns] for v in range(h)]
    cells += [[int(i == j) for i in range(l)] for j in range(l)
              if j != target and j not in forbidden]
    goal = [int(i == target) for i in range(l)]
    for size in range(len(cells) + 1):
        for chosen in itertools.combinations(cells, size):
            if rank(chosen) == rank([*chosen, goal]):
                return size
    raise AssertionError("unrecoverable despite construction")


def exponent(a, b):
    return a * b if a < b else -a * b


def cycles(vertices):
    first, *rest = vertices
    for order in itertools.permutations(rest):
        if order[0] < order[-1]:
            cycle = (first, *order, first)
            yield list(cycle), sum(exponent(a, b) for a, b in zip(cycle, cycle[1:]))


def run(binary, h):
    process = subprocess.Popen([binary, str(h), "--certificates"], stdout=subprocess.PIPE,
                               text=True, encoding="utf-8")
    assert process.stdout is not None
    header = json.loads(next(process.stdout))
    assert header["kind"] == "code" and header["h"] == h
    assert header["prime"] == P and header["alpha"] == 3
    l = header["l"]
    assert l == h * (h - 1) // 2 and 3 * h * h < P - 1
    columns = []
    for id, (u, v, a) in enumerate(header["edges"]):
        assert 0 <= u < v < h
        assert id == v * (v - 1) // 2 + u
        assert a == pow(3, exponent(u + 1, v + 1), P)
        column = [0] * h
        column[u], column[v] = 1, -a % P
        columns.append(column)
    subsets = 0
    for size in range(1, min(4, l) + 1):
        for ids in itertools.combinations(range(l), size):
            assert rank([columns[i] for i in ids]) == size, (h, ids)
            subsets += 1

    checked_cycles = 0
    for size in (3, 4):
        for vertices in itertools.combinations(range(1, h + 1), size):
            for _, value in cycles(vertices):
                assert 0 < abs(value) < 3 * h * h and value % 256
                checked_cycles += 1

    queries = 0
    seen = set()
    digest = hashlib.sha256()
    max_cost = max_hints = 0
    sample = None
    exact_count = 0
    summary = None
    for line in process.stdout:
        item = json.loads(line)
        if item["kind"] == "summary":
            summary = item
            break
        assert item["kind"] == "query"
        digest.update(line.encode())
        target = item["target"]
        forbidden = tuple(item["forbidden"])
        assert 0 <= target < l and len(forbidden) <= 3
        assert len(set(forbidden)) == len(forbidden)
        assert all(0 <= f < l and f != target for f in forbidden)
        key = (target, forbidden)
        assert key not in seen
        seen.add(key)
        q = dict(item["q"])
        assert len(q) == len(item["q"]) <= 4
        assert all(0 <= v < h and 0 < a < P for v, a in q.items())
        actual = []
        for id, column in enumerate(columns):
            coefficient = sum(a * column[v] for v, a in q.items()) % P
            if id == target:
                assert coefficient == 1
            elif id in forbidden:
                assert coefficient == 0
            elif coefficient:
                actual.append([id, coefficient])
        assert actual == item["raw"]
        m = len(q)
        cost = m + len(actual)
        assert cost == m * h - m * (m + 1) // 2
        assert cost <= (4 * h - 10 if h >= 4 else 3)
        if h <= 4:
            assert exact_probes(columns, h, target, forbidden) == cost
            exact_count += 1
        queries += 1
        max_cost, max_hints = max(max_cost, cost), max(max_hints, m)
        if sample is None or cost > sample["cost"]:
            sample = {**item, "cost": cost}

    assert process.wait() == 0 and summary is not None
    expected = l * sum(math.comb(l - 1, k) for k in range(min(3, l - 1) + 1))
    assert expected == queries == summary["queries"]
    assert max_cost == summary["max_cost"] and max_hints == summary["max_hints"]
    for target in range(l):
        others = [i for i in range(l) if i != target]
        for size in range(min(3, len(others)) + 1):
            for forbidden in itertools.combinations(others, size):
                assert (target, forbidden) in seen
    obstruction = None
    if h >= 4:
        assert rank(columns[:5]) == 4
        obstruction = {"columns": list(range(5)), "rank": 4}
    return {
        "h": h, "l": l, "rank_subsets": subsets, "query_certificates": queries,
        "exact_support_subset_optimizations": exact_count,
        "max_probes": max_cost, "max_hint_support": max_hints,
        "short_cycles": checked_cycles, "certificate_stream_sha256": digest.hexdigest(),
        "edges": header["edges"], "max_cost_example": sample,
        "five_column_obstruction": obstruction, "rust_dynamic_steps": summary["dynamic_steps"],
        "rust_growth_added_coordinates": summary["growth_added_coordinates"],
    }


def main():
    binary, receipt_path = sys.argv[1:]
    started = time.monotonic()
    assert all(P % divisor for divisor in range(2, math.isqrt(P) + 1))
    assert pow(3, 128, P) == P - 1 and pow(3, 256, P) == 1
    h5 = list(cycles(range(1, 6)))
    assert len(h5) == 12 and all(0 < abs(value) <= 35 for _, value in h5)
    assert [value for _, value in h5] == [35, -1, 8, 12, 5, -23, 20, -17, 12, 12, 12, -9]
    # Independent finite check of the integer Moore-based lower bound.
    for h in range(6, 129):
        for k in range(5, h + 1):
            zero_bound = math.isqrt(k * k * (k - 1)) // 2
            lower = k * h - k * (k - 1) // 2 - zero_bound - 1
            assert lower >= 4 * h - 10

    # The H=4 support-uniqueness extension is false, independently of gains.
    support = [{0, 1}, {0, 1}, {2, 3}, {2, 3}, {0, 2}, {1, 3}]
    for size in range(1, 5):
        for chosen in itertools.combinations(support, size):
            assert len(set.union(*chosen)) >= size
    equality_ranks = []
    for h in range(4, 13):
        pairs = list(itertools.combinations(range(h), 2))
        rows = [[int(set(pair) <= set(triple)) for pair in pairs]
                for triple in itertools.combinations(range(h), 3)]
        observed = rank(rows)
        assert observed == (4 if h == 4 else len(pairs))
        equality_ranks.append({"h": h, "pairs": len(pairs), "rank_mod257": observed})

    batches = []
    for h in range(3, 7):
        batches.append(run(binary, h))
        print(json.dumps({"completed_h": h, "query_certificates": batches[-1]["query_certificates"]}), flush=True)
        assert time.monotonic() - started < 60, "frozen finite budget exceeded"
    here = pathlib.Path(__file__).parent
    result = {
        "status": "pass", "field": "F_257", "primitive_alpha": 3,
        "alpha_order_verified": 256, "batch": batches,
        "total_query_certificates": sum(b["query_certificates"] for b in batches),
        "total_rank_subsets": sum(b["rank_subsets"] for b in batches),
        "total_exact_support_subset_optimizations": sum(b["exact_support_subset_optimizations"] for b in batches),
        "total_rust_dynamic_steps": sum(b["rust_dynamic_steps"] for b in batches),
        "h5_cycles": [{"cycle": cycle, "exponent": value} for cycle, value in h5],
        "equality_triangle_matrix_ranks": equality_ranks,
        "h4_non_simple_hall_support": [sorted(s) for s in support],
        "source_sha256": {name: hashlib.sha256((here / name).read_bytes()).hexdigest()
                          for name in ("four_unavailable.rs", "verify_four_unavailable.py")},
        "evidence_limits": ["no proof-kernel formalization", "no hardware timings",
                            "dynamic updates/growth are same-source Rust evidence",
                            "no arbitrary-bit payload or concurrent state engine"],
    }
    pathlib.Path(receipt_path).write_text(json.dumps(result, indent=2) + "\n")
    print(json.dumps({key: result[key] for key in ("status", "total_query_certificates", "total_rank_subsets")}))


if __name__ == "__main__":
    main()
