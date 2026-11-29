#!/usr/bin/env python3
"""Independent static-certificate audit: Floyd closure and backward BFS.

Does not import or execute transaction_certificates.py. The saved original
artifact is comparison input only. This is neither a runtime protocol checker
nor a performance experiment.
"""

from __future__ import annotations

from collections import deque
import hashlib
import json
from pathlib import Path
import platform


ROOT = Path(__file__).resolve().parents[1]
INPUT = ROOT / "results/transaction-certificates.json"
SOURCE = ROOT / "models/transaction_certificates.py"
SOURCE_NOTE = ROOT / "sources/TRANSACTION_CERTIFICATES.md"
OUTPUT = ROOT / "results/transaction-certificates-review.json"
NAMES = ("acyclic", "ssn", "essn", "one_hop")


def evaluate(n: int, edges: list[tuple[int, int]]) -> dict:
    adjacency = [[False] * n for _ in range(n)]
    for u, v in edges:
        adjacency[u][v] = True

    # Floyd-Warshall positive-length reachability, independent of Kahn's
    # topological deletion algorithm in the author's checker.
    closure = [row[:] for row in adjacency]
    for k in range(n):
        for i in range(n):
            for j in range(n):
                closure[i][j] = closure[i][j] or (closure[i][k] and closure[k][j])
    dag = not any(closure[v][v] for v in range(n))

    # Explicit graph searches, not the author's increasing-rank recurrence.
    pi = []
    for start in range(n):
        seen = {start}
        todo = deque([start])
        while todo:
            u = todo.popleft()
            for v in range(u):
                if adjacency[u][v] and v not in seen:
                    seen.add(v)
                    todo.append(v)
        pi.append(min(seen))

    immediate = [min([v] + [u for u in range(v) if adjacency[v][u]]) for v in range(n)]
    forward = [(u, v) for u, v in edges if u < v]
    # Evaluate inequalities edge by edge; no max-summary evaluation is needed
    # to compute these verdicts.
    verdicts = {
        "acyclic": dag,
        "ssn": all(u < pi[v] for u, v in forward),
        "essn": all(pi[u] < pi[v] for u, v in forward),
        "one_hop": all(immediate[u] < immediate[v] for u, v in forward),
    }
    eta = [max([-1] + [u for u, w in forward if w == v]) for v in range(n)]
    xi = [max([-1] + [pi[u] for u, w in forward if w == v]) for v in range(n)]
    hop_xi = [max([-1] + [immediate[u] for u, w in forward if w == v]) for v in range(n)]
    return {
        **verdicts, "pi": pi, "eta": eta, "xi": xi,
        "one_hop_pi": immediate, "one_hop_xi": hop_xi,
    }


def predicates(edges, r):
    return {
        "ssn_accepts_cycle": r["ssn"] and not r["acyclic"],
        "essn_accepts_cycle": r["essn"] and not r["acyclic"],
        "ssn_not_essn": r["ssn"] and not r["essn"],
        "essn_not_ssn": r["essn"] and not r["ssn"],
        "essn_rejects_acyclic": r["acyclic"] and not r["essn"],
        "one_hop_accepts_cycle": r["one_hop"] and not r["acyclic"],
        "exact_backward_inequality_failure": any(r["pi"][u] > r["pi"][v] for u, v in edges if u > v),
    }


def main() -> None:
    saved = json.loads(INPUT.read_text())
    actual_source_hash = hashlib.sha256(SOURCE.read_bytes()).hexdigest()
    assert saved["source_sha256"] == actual_source_hash
    audit_cases = []
    combined_bits = bytearray()
    examples_checked = 0
    for n, old in zip(range(1, 5), saved["cases"], strict=True):
        assert old["n"] == n
        order = [(u, v) for u in range(n) for v in range(n) if u != v]
        assert [list(edge) for edge in order] == old["edge_bit_order"]
        size = 1 << (n * (n - 1))
        assert size == old["graphs"]
        bits = {name: 0 for name in NAMES}
        counts = dict.fromkeys(NAMES, 0)
        observations = dict.fromkeys(old["observations"], 0)
        minima = {}
        for mask in range(size):
            edges = [edge for k, edge in enumerate(order) if mask >> k & 1]
            r = evaluate(n, edges)
            for name in NAMES:
                if r[name]:
                    bits[name] |= 1 << mask
                    counts[name] += 1
            for name, applies in predicates(edges, r).items():
                if applies:
                    observations[name] += 1
                    score = (len(edges), mask)
                    if name not in minima or score < minima[name]:
                        minima[name] = score
        assert counts == old["counts"], (n, counts, old["counts"])
        assert observations == old["observations"], (n, observations, old["observations"])
        digests = {}
        for name in NAMES:
            blob = bits[name].to_bytes((size + 7) // 8, "little")
            assert blob.hex() == old["verdict_bits_lsb_first_hex"][name], (n, name)
            digests[name] = hashlib.sha256(blob).hexdigest()
            combined_bits.extend(blob)
        assert set(minima) == set(old["minimal_examples_by_edge_count_then_mask"])
        for name, example in old["minimal_examples_by_edge_count_then_mask"].items():
            assert minima[name] == (len(example["edges"]), example["mask"])
            edges = [edge for k, edge in enumerate(order) if example["mask"] >> k & 1]
            assert [list(e) for e in edges] == example["edges"]
            r = evaluate(n, edges)
            for field, value in r.items():
                assert example[field] == value, (n, name, field)
            examples_checked += 1
        audit_cases.append({
            "n": n, "graphs": size, "counts": counts, "observations": observations,
            "all_four_verdict_bitsets_match": True, "verdict_bitset_sha256": digests,
            "minimum_witness_scores": minima,
        })

    frozen = saved["frozen_negative_control"]
    r = evaluate(3, [tuple(e) for e in frozen["edges"]])
    for field, value in frozen.items():
        if field != "edges":
            assert r[field] == value, field
    assert not r["acyclic"] and r["one_hop"] and not r["essn"]
    total = sum(c["graphs"] for c in audit_cases)
    assert total == 4165 == saved["total_graphs"]
    report = {
        "audit_date": "2026-11-29", "status": "all_independent_comparisons_passed",
        "python": platform.python_version(),
        "reviewer_source_sha256": hashlib.sha256(Path(__file__).read_bytes()).hexdigest(),
        "author_source_sha256": actual_source_hash,
        "author_result_sha256": hashlib.sha256(INPUT.read_bytes()).hexdigest(),
        "author_note_sha256": hashlib.sha256(SOURCE_NOTE.read_bytes()).hexdigest(),
        "independent_methods": ["Floyd-Warshall reachability", "per-vertex backward-edge BFS", "edgewise acceptance tests", "integer-to-little-endian verdict packing"],
        "total_graphs": total, "boolean_verdicts_compared": 4 * total,
        "minimal_witnesses_fully_checked": examples_checked,
        "combined_verdict_bytes_sha256": hashlib.sha256(combined_bits).hexdigest(),
        "cases": audit_cases,
        "limitations": ["Static immutable graph only", "No concurrent publication, transaction runtime, opacity, callback, native ownership, persistence, or hardware claim", "Independent executable check, not a proof-kernel verification"],
    }
    OUTPUT.write_text(json.dumps(report, indent=2) + "\n")
    print(json.dumps({k: report[k] for k in ("status", "total_graphs", "boolean_verdicts_compared", "minimal_witnesses_fully_checked", "combined_verdict_bytes_sha256")}))


if __name__ == "__main__":
    main()
