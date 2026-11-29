#!/usr/bin/env python3
"""Exhaustive q oracle for high-girth component costs; no flow implementation.

Optional inherited Rust evaluator is independently compared with every case.
The graph data are generated; only a compact receipt is retained.
"""
import argparse
from collections import Counter, deque
import hashlib
from itertools import combinations
from itertools import product
import json
from pathlib import Path
import subprocess


def cycle(n):
    return [(i, (i + 1) % n) for i in range(n)]


def petersen():
    return ([(i, (i + 1) % 5) for i in range(5)]
            + [(i, i + 5) for i in range(5)]
            + [(i + 5, ((i + 2) % 5) + 5) for i in range(5)])


def girth(n, edges):
    adj = [[] for _ in range(n)]
    for u, v in edges:
        adj[u].append(v)
        adj[v].append(u)
    best = n + 1
    for start in range(n):
        dist, parent = {start: 0}, {start: None}
        todo = deque([start])
        while todo:
            u = todo.popleft()
            for v in adj[u]:
                if v not in dist:
                    dist[v], parent[v] = dist[u] + 1, u
                    todo.append(v)
                elif parent[u] != v:
                    best = min(best, dist[u] + dist[v] + 1)
    return best


def component(n, edges, forbidden, start):
    seen = {start}
    while True:
        nxt = set(seen)
        for i in forbidden:
            u, v = edges[i]
            if u in seen:
                nxt.add(v)
            if v in seen:
                nxt.add(u)
        if nxt == seen:
            return seen
        seen = nxt


def columns(n, edges, omitted):
    vertices = [v for v in range(n) if v != omitted]
    rows = {v: i for i, v in enumerate(vertices)}
    return [sum(1 << rows[v] for v in edge if v in rows)
            for edge in edges]


def catalog(h, cols):
    return [(q, sum(((q & col).bit_count() % 2) << i
                    for i, col in enumerate(cols))) for q in range(1 << h)]


def optimum(candidates, target, forbidden_mask):
    feasible = [(q.bit_count() + boundary.bit_count() - 1, q, boundary)
                for q, boundary in candidates
                if boundary & (1 << target) and not boundary & forbidden_mask]
    return min(feasible) if feasible else None


def frozen_certificate(n, edges, omitted, cols, target, forbidden, q, boundary, cost):
    # Components use the parent's graph numbering: zero is the fixed ground,
    # and 1..H are the stored hint rows. In the all-hint representation zero
    # is isolated and every physical graph vertex is shifted by one.
    vertices = [v for v in range(n) if v != omitted]
    relabel = {v: i + 1 for i, v in enumerate(vertices)}
    if omitted is not None:
        relabel[omitted] = 0
    h = len(vertices)
    graph_edges = [tuple(relabel[v] for v in edge) for edge in edges]
    remaining = set(range(h + 1))
    components = []
    while remaining:
        c = component(h + 1, graph_edges, forbidden, min(remaining))
        components.append(sorted(c))
        remaining -= c
    return {"n": n, "h": h, "omitted": omitted, "physical_edges": edges,
        "columns": cols, "target": target, "forbidden": list(forbidden),
        "hint_costs": [1] * h, "raw_costs": [1] * len(edges),
        "contracted_components": components, "q": q,
        "cut_one_vertices": [i + 1 for i in range(h) if q >> i & 1],
        "raw_support": [i for i in range(len(edges)) if i != target and boundary >> i & 1],
        "cost": cost}


def independent(rows, h):
    pivots = [0] * h
    for row in rows:
        x = row
        while x:
            p = x.bit_length() - 1
            if not pivots[p]:
                pivots[p] = x
                break
            x ^= pivots[p]
        if not x:
            return False
    return True


def sparse_basis_checks():
    cases = [("K4", 4, list(combinations(range(4), 2))),
             ("W5", 5, cycle(4) + [(i, 4) for i in range(4)])]
    receipt = []
    for name, n, edges in cases:
        h = n - 1
        cols = columns(n, edges, n - 1)
        vertex_star_rows = {*[1 << i for i in range(h)], (1 << h) - 1}
        invertible = accepted = 0
        for rows in product(range(1, 1 << h), repeat=h):
            if not independent(rows, h):
                continue
            invertible += 1
            transformed = [sum(((row & c).bit_count() % 2) << i
                               for i, row in enumerate(rows)) for c in cols]
            sparse = all(c.bit_count() <= 2 for c in transformed)
            row_deletion = all(row in vertex_star_rows for row in rows)
            assert sparse == row_deletion, (name, rows, transformed)
            accepted += sparse
        receipt.append({"graph": name, "h": h, "invertible_bases": invertible,
                        "sparse_bases": accepted,
                        "all_sparse_bases_are_vertex_row_deletions": True})
    assert [(r["invertible_bases"], r["sparse_bases"]) for r in receipt] == [(168, 24), (20160, 120)]
    return receipt


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--binary", type=Path)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    generated = [(f"C{n}", n, cycle(n), n - 2) for n in range(3, 9)]
    generated += [("Petersen", 10, petersen(), 1)]
    checks, coefficient_checks = 0, 0
    summaries, rust_lines, expected_rust = [], [], []
    examples = []
    for name, n, edges, fmax in generated:
        degrees = [sum(v in e for e in edges) for v in range(n)]
        assert min(degrees) == max(degrees)
        d, g = degrees[0], girth(n, edges)
        assert g >= (d - 1) * (fmax + 1) + 1
        rows = []
        for omitted in [None, *range(n)]:
            cols = columns(n, edges, omitted)
            h = n - (omitted is not None)
            candidates = catalog(h, cols)
            by_f = {f: [] for f in range(fmax + 1)}
            for target, (u, v) in enumerate(edges):
                others = [i for i in range(len(edges)) if i != target]
                for f in range(fmax + 1):
                    for forbidden in combinations(others, f):
                        mask = sum(1 << i for i in forbidden)
                        cu = component(n, edges, forbidden, u)
                        cv = component(n, edges, forbidden, v)
                        assert cu.isdisjoint(cv)
                        allowed_components = [c for c in [cu, cv] if omitted not in c]
                        k = min(map(len, allowed_components))
                        predicted = (d - 1) * k + 1
                        result = optimum(candidates, target, mask)
                        assert result is not None
                        observed, q, boundary = result
                        assert observed == predicted, (name, omitted, target, forbidden, observed, predicted)
                        raw_support = boundary ^ (1 << target)
                        reconstructed = 0
                        for i in range(h):
                            if q & (1 << i):
                                reconstructed ^= sum(((col >> i) & 1) << j
                                                     for j, col in enumerate(cols))
                        reconstructed ^= raw_support
                        assert reconstructed == (1 << target)
                        coefficient_checks += len(edges)
                        checks += 1
                        by_f[f].append(observed)
                        if name == "Petersen" and omitted in [None, 0] and len(examples) < 3:
                            if (omitted is None and f == 1 and not examples) or (omitted == 0 and observed == 5):
                                cert = frozen_certificate(n, edges, omitted, cols, target,
                                                          forbidden, q, boundary, observed)
                                cert["graph"] = name
                                examples.append(cert)
                        # All targets and missing-set choices are emitted, not only witnesses.
                        allowed = [i for i in others if i not in forbidden]
                        rust_lines.append("|".join([str(h), str(cols[target]), ",".join(["1"] * h),
                            ",".join(str(cols[i]) for i in forbidden),
                            ",".join(f"{cols[i]}:1" for i in allowed)]))
                        expected_rust.append(observed)
            for f, values in by_f.items():
                worst = ((d - 1) * ((f + 2) // 2) + 1 if omitted is None
                         else (d - 1) * (f + 1) + 1)
                assert max(values) == worst
                rows.append({"omitted": omitted, "forbidden_count": f,
                             "cases": len(values), "worst": worst,
                             "histogram": dict(sorted(Counter(values).items()))})
        summaries.append({"graph": name, "n": n, "m": len(edges), "degree": d,
                          "girth": g, "fmax": fmax, "all_target_results": rows})

    # Deliberately violate the forest-size hypothesis: an internal allowed cycle
    # reduces the real optimum by two. This preserves recoverability.
    edges = list(combinations(range(4), 2))
    cols = columns(4, edges, 0)
    target = edges.index((0, 1))
    forbidden = [edges.index((1, 2)), edges.index((2, 3))]
    observed, q, boundary = optimum(catalog(3, cols), target, sum(1 << i for i in forbidden))
    assert observed == 5 and (3 - 1) * 3 + 1 == 7
    negative = {"graph": "K4", "omitted": 0, "edges": edges, "target": target,
                "forbidden": forbidden, "actual_cost": observed,
                "false_without_girth_bound": 7, "q": q,
                "reason": "selected three vertices induce an allowed triangle"}

    rust_receipt = None
    data = "\n".join(rust_lines) + "\n"
    if args.binary:
        run = subprocess.run([str(args.binary.resolve())], input=data, text=True,
                             capture_output=True, check=True)
        lines = run.stdout.splitlines()
        assert len(lines) == len(expected_rust)
        for expected, line in zip(expected_rust, lines):
            assert line != "none"
            observed, _ = map(int, line.split(","))
            assert observed == expected
        rust_receipt = {"cases": len(lines), "output_sha256": hashlib.sha256(run.stdout.encode()).hexdigest()}
    out = {"status": "passed", "scope": "all-target finite graph families, arbitrary forbidden subsets within stated budget",
           "q_enumeration_cases": checks, "basis_coefficients": coefficient_checks,
           "input_sha256": hashlib.sha256(data.encode()).hexdigest(),
           "source_sha256": hashlib.sha256(Path(__file__).read_bytes()).hexdigest(),
           "rust_evaluator": rust_receipt, "families": summaries,
           "sparse_basis_rigidity": sparse_basis_checks(),
           "representative_witnesses": examples, "negative_control": negative,
           "global_originality_claim": False, "engine_performance_claim": False,
           "protected_search_executed": False}
    args.output.write_text(json.dumps(out, indent=2) + "\n")
    print(json.dumps({"status": "passed", "cases": checks,
                      "basis_coefficients": coefficient_checks,
                      "rust_evaluator": rust_receipt}))


if __name__ == "__main__":
    main()
