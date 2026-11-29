#!/usr/bin/env python3
"""Exhaust finite static graph certificates; this is not a TM implementation.

Every directed simple graph on 1..4 vertices is enumerated. The vertex number
is its distinct total rank. Graph reachability/acyclicity and certificate
recurrences use separate algorithms. Full verdict bitsets make every result
recoverable without storing thousands of repeated adjacency lists.
"""

from __future__ import annotations

import argparse
import hashlib
import json
from collections import deque
from pathlib import Path


def acyclic(n: int, edges: list[tuple[int, int]]) -> bool:
    """Independent Kahn topological deletion oracle."""
    outgoing = [[] for _ in range(n)]
    indegree = [0] * n
    for u, v in edges:
        outgoing[u].append(v)
        indegree[v] += 1
    ready = deque(v for v in range(n) if indegree[v] == 0)
    removed = 0
    while ready:
        u = ready.popleft()
        removed += 1
        for v in outgoing[u]:
            indegree[v] -= 1
            if indegree[v] == 0:
                ready.append(v)
    return removed == n


def summarize(n: int, edges: list[tuple[int, int]]) -> dict:
    backwards = [[] for _ in range(n)]
    forwards_in = [[] for _ in range(n)]
    for u, v in edges:
        if u > v:
            backwards[u].append(v)
        else:
            forwards_in[v].append(u)
    pi = list(range(n))
    one_hop = list(range(n))
    for v in range(n):
        pi[v] = min([v] + [pi[w] for w in backwards[v]])
        one_hop[v] = min([v] + backwards[v])
    eta = [max([-1] + forwards_in[v]) for v in range(n)]
    xi = [max([-1] + [pi[u] for u in forwards_in[v]]) for v in range(n)]
    naive_xi = [
        max([-1] + [one_hop[u] for u in forwards_in[v]]) for v in range(n)
    ]
    return {
        "pi": pi,
        "eta": eta,
        "xi": xi,
        "one_hop_pi": one_hop,
        "one_hop_xi": naive_xi,
        "ssn": all(eta[v] < pi[v] for v in range(n)),
        "essn": all(xi[v] < pi[v] for v in range(n)),
        "one_hop": all(naive_xi[v] < one_hop[v] for v in range(n)),
    }


def witness(n: int, mask: int, edges: list[tuple[int, int]], result: dict) -> dict:
    return {"n": n, "mask": mask, "edges": edges, **result}


def run_case(n: int) -> dict:
    edge_order = [(u, v) for u in range(n) for v in range(n) if u != v]
    graphs = 1 << len(edge_order)
    names = ("acyclic", "ssn", "essn", "one_hop")
    bits = {name: bytearray((graphs + 7) // 8) for name in names}
    counts = {name: 0 for name in names}
    counters = {
        "ssn_accepts_cycle": 0,
        "essn_accepts_cycle": 0,
        "ssn_not_essn": 0,
        "essn_not_ssn": 0,
        "essn_rejects_acyclic": 0,
        "one_hop_accepts_cycle": 0,
        "exact_backward_inequality_failure": 0,
    }
    examples: dict[str, dict] = {}
    for mask in range(graphs):
        edges = [edge for k, edge in enumerate(edge_order) if mask & (1 << k)]
        result = summarize(n, edges)
        result["acyclic"] = acyclic(n, edges)
        for name in names:
            if result[name]:
                bits[name][mask // 8] |= 1 << (mask % 8)
                counts[name] += 1
        observations = {
            "ssn_accepts_cycle": result["ssn"] and not result["acyclic"],
            "essn_accepts_cycle": result["essn"] and not result["acyclic"],
            "ssn_not_essn": result["ssn"] and not result["essn"],
            "essn_not_ssn": result["essn"] and not result["ssn"],
            "essn_rejects_acyclic": result["acyclic"] and not result["essn"],
            "one_hop_accepts_cycle": result["one_hop"] and not result["acyclic"],
            "exact_backward_inequality_failure": any(
                result["pi"][u] > result["pi"][v] for u, v in edges if u > v
            ),
        }
        for name, applies in observations.items():
            if applies:
                counters[name] += 1
                old = examples.get(name)
                if old is None or (len(edges), mask) < (len(old["edges"]), old["mask"]):
                    examples[name] = witness(n, mask, edges, result)
    for name in (
        "ssn_accepts_cycle",
        "essn_accepts_cycle",
        "ssn_not_essn",
        "exact_backward_inequality_failure",
    ):
        if counters[name]:
            raise AssertionError((n, name, examples[name]))
    # Independently known labeled-DAG counts are not needed as an assumption.
    # The full oracle verdicts are retained for a separate audit to recompute.
    return {
        "n": n,
        "graphs": graphs,
        "edge_bit_order": edge_order,
        "counts": counts,
        "observations": counters,
        "minimal_examples_by_edge_count_then_mask": examples,
        "verdict_bits_lsb_first_hex": {name: value.hex() for name, value in bits.items()},
    }


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--output",
        type=Path,
        default=Path(__file__).resolve().parents[1] / "results/transaction-certificates.json",
    )
    args = parser.parse_args()
    cases = [run_case(n) for n in range(1, 5)]
    example_edges = [(0, 2), (2, 1), (1, 0)]
    example = summarize(3, example_edges)
    if not example["one_hop"] or example["essn"] or acyclic(3, example_edges):
        raise AssertionError("frozen three-cycle negative control did not separate")
    if not any(c["observations"]["essn_not_ssn"] for c in cases):
        raise AssertionError("no ESSN/SSN separation found within the stated domain")
    result = {
        "scope": "static finite graph certificates, not runtime TM or Rust memory model",
        "source_sha256": hashlib.sha256(Path(__file__).read_bytes()).hexdigest(),
        "total_graphs": sum(c["graphs"] for c in cases),
        "rank_order": "vertex numbers 0..n-1; edges have no self loops",
        "encoding": "For each graph mask, edge k exists iff mask bit k is 1. For each verdict bitset, bit mask%8 of byte mask//8 gives that graph's boolean verdict. Unused final-byte bits are zero.",
        "assumptions": [
            "one immutable fully known graph at evaluation time",
            "distinct total ranks; no incomplete or concurrently changing metadata",
            "pi recurrence uses transitive backward summaries, not neighbor ranks",
            "runtime read values, commit order, callbacks and durability are not modeled",
        ],
        "cases": cases,
        "frozen_negative_control": {"edges": example_edges, **example},
        "status": "all exact static certificates passed; one-hop control refuted",
    }
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(json.dumps(result, indent=2) + "\n")
    print(json.dumps({"output": str(args.output), "total_graphs": result["total_graphs"], "cases": [{"n": c["n"], "counts": c["counts"], "observations": c["observations"]} for c in cases]}))


if __name__ == "__main__":
    main()
