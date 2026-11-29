#!/usr/bin/env python3
"""Second, standalone certificate review by GF(2) rank, not graph-path pruning.

Publish before execution. Does not import the certificate producer/verifier.
Also exhausts the 1,365 four-edge subsets of K6 to check forest coverage.
Only a complete 96-case replay writes passed=true. No solver or benchmark.
"""
import argparse
import base64
from collections import Counter
from datetime import datetime, timezone
import hashlib
from itertools import combinations
import json
from pathlib import Path
import platform
import subprocess
import zlib

ROOT = Path(__file__).resolve().parent.parent
REPO = ROOT.parent.parent
TRIPLES = list(combinations(range(6), 3))
PAIRS = list(combinations(range(6), 2))
# Here vertex 5, rather than vertex 0, is the omitted incidence row.
COLUMNS = [sum(1 << v for v in pair if v < 5) for pair in PAIRS]
REPRESENTATIVES = [
    [(0, 1), (0, 2), (0, 3), (0, 4)],
    [(0, 1), (1, 2), (2, 3), (3, 4)],
    [(0, 1), (0, 2), (0, 3), (3, 4)],
    [(0, 1), (0, 2), (0, 3), (4, 5)],
    [(0, 1), (1, 2), (2, 3), (4, 5)],
    [(0, 1), (1, 2), (3, 4), (4, 5)],
]


def insist(value, message):
    if not value:
        raise ValueError(message)


def rank(vectors):
    pivots = {}
    for vector in vectors:
        while vector:
            pivot = vector.bit_length() - 1
            if pivot not in pivots:
                pivots[pivot] = vector
                break
            vector ^= pivots[pivot]
    return len(pivots)


def forest_signature(edges):
    components = [{v} for v in range(6)]
    degrees = Counter(v for edge in edges for v in edge)
    for u, v in edges:
        a = next(c for c in components if u in c)
        b = next(c for c in components if v in c)
        if a is not b:
            components.remove(a)
            components.remove(b)
            components.append(a | b)
    return tuple(sorted(tuple(sorted(degrees[v] for v in c)) for c in components))


def forest_audit():
    counts = Counter()
    for edges in combinations(PAIRS, 4):
        if rank([COLUMNS[PAIRS.index(e)] for e in edges]) == 4:
            counts[forest_signature(edges)] += 1
    signatures = [forest_signature(edges) for edges in REPRESENTATIVES]
    insist(len(set(signatures)) == 6, "representatives are not six different types")
    insist(set(counts) == set(signatures), "missing forest type")
    # For <=5 vertices these component degree sequences uniquely determine trees;
    # this mathematical fact and label/ground symmetry are reviewed in the prose.
    return {"four_edge_sets_examined": 1365,
            "forests": sum(counts.values()),
            "types": [{"representative": i, "signature": s, "labeled_forests": counts[s]}
                      for i, s in enumerate(signatures)]}


def independent_assignment(assigned):
    for s, edge in assigned.items():
        columns = [COLUMNS[e] for t, e in assigned.items()
                   if t != s and len(set(TRIPLES[s]) & set(TRIPLES[t])) == 2]
        if rank(columns + [COLUMNS[edge]]) == rank(columns):
            return False
    return True


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--certificate", type=Path,
                        default=ROOT / "evidence/graphic-obstruction.json")
    parser.add_argument("--output", type=Path,
                        default=ROOT / "evidence/graphic-obstruction-rank-review.json")
    args = parser.parse_args()
    insist(not args.output.exists(), "review output already exists")
    certificate_bytes = args.certificate.read_bytes()
    certificate = json.loads(certificate_bytes)
    insist(certificate["schema"] == 1 and certificate["cases_expected"] == 96,
            "certificate schema/expected cases")
    insist(certificate["status"] == "complete_negative_certificate", "certificate incomplete")
    insist(certificate["target"] == {"H": 5, "k": 3, "d": 1, "max_column_weight": 2},
            "wrong target")
    insist(len(certificate["cases"]) == 96, "wrong case count")
    coverage = forest_audit()
    result = {"passed": False, "status": "replaying", "forest_coverage": coverage,
              "source_sha256": hashlib.sha256(Path(__file__).read_bytes()).hexdigest(),
              "certificate_sha256": hashlib.sha256(certificate_bytes).hexdigest(),
              "source_commit": subprocess.check_output(["git", "rev-parse", "HEAD"],
                                                        cwd=REPO, text=True).strip(),
              "python": platform.python_version(), "cases": [],
              "method": "standalone binary rank increment for every target and every branch",
              "solver_used": False, "lean_formalization": False}

    def save():
        temporary = args.output.with_suffix(".tmp")
        temporary.write_text(json.dumps(result, indent=2) + "\n")
        temporary.replace(args.output)

    save()
    for number, case in enumerate(certificate["cases"]):
        forest_number, selection = divmod(number, 16)
        insist((case["case"], case["forest"], case["cut_choice"]) ==
               (number, forest_number, selection), "case coverage/order")
        anchor_edges = REPRESENTATIVES[forest_number]
        anchors = [TRIPLES.index((0, 1, r)) for r in range(2, 6)]
        cuts = []
        for r in range(4):
            alternatives = []
            for mask in range(64):
                if mask & 1:
                    continue
                crossing = [sum((mask >> v) & 1 for v in edge) % 2
                            for edge in anchor_edges]
                if crossing == [int(j == r) for j in range(4)]:
                    alternatives.append(mask)
            insist(len(alternatives) == 2, "anchor decoder alternatives")
            cuts.append(alternatives[(selection >> r) & 1])
        insist(cuts == case["cut_vertex_masks"], "cut disagreement")
        domains = []
        for s, triple in enumerate(TRIPLES):
            domain = []
            for edge, pair in enumerate(PAIRS):
                if all(s == anchor or len(set(triple) & set(TRIPLES[anchor])) != 2 or
                       sum((cuts[r] >> v) & 1 for v in pair) % 2 == 0
                       for r, anchor in enumerate(anchors)):
                    domain.append(edge)
            domains.append(domain)
        assigned = {s: PAIRS.index(edge) for s, edge in zip(anchors, anchor_edges)}
        insist(independent_assignment(assigned), "anchor independence")
        tree = zlib.decompress(base64.b64decode(case["tree_zlib_base64"], validate=True))
        insist(len(tree) == case["nodes"] and
               hashlib.sha256(tree).hexdigest() == case["tree_sha256"], "tree integrity")
        cursor, leaves = 0, 0
        depths = [0] * 17

        def replay(depth):
            nonlocal cursor, leaves
            insist(len(assigned) < 20, "complete valid assignment contradicts certificate")
            insist(cursor < len(tree), "missing branch")
            slot = tree[cursor]
            cursor += 1
            insist(slot < 20 and slot not in assigned, "invalid chosen variable")
            depths[depth] += 1
            children = 0
            for edge in domains[slot]:
                assigned[slot] = edge
                if independent_assignment(assigned):
                    children += 1
                    replay(depth + 1)
                del assigned[slot]
            leaves += children == 0

        replay(0)
        insist(cursor == len(tree) and leaves == case["leaves"] and
               depths == case["nodes_by_depth"], "incomplete tree or wrong statistics")
        result["cases"].append({"case": number, "nodes": cursor, "leaves": leaves})
        save()
        print(json.dumps(result["cases"][-1]), flush=True)
    result["total_nodes"] = sum(c["nodes"] for c in result["cases"])
    result["total_leaves"] = sum(c["leaves"] for c in result["cases"])
    insist(result["total_nodes"] == certificate["total_nodes"] and
           result["total_leaves"] == certificate["total_leaves"], "total mismatch")
    result.update(passed=True, status="complete", checked_utc=datetime.now(timezone.utc).isoformat())
    save()
    print(json.dumps({"passed": True, "cases": 96, "nodes": result["total_nodes"],
                      "output": str(args.output)}))


if __name__ == "__main__":
    main()
