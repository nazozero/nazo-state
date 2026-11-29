#!/usr/bin/env python3
"""Produce/replay a complete finite graphic obstruction certificate.

No solver is imported. Run `generate` only after publishing this source.
A proof tree stores one chosen unassigned slot per node. Its children are
ALL feasible edge choices in ascending order, as checked independently by
`verify` using graph traversal rather than the producer's closure tables.
"""

import argparse
import base64
from datetime import datetime, timezone
from functools import lru_cache
import hashlib
from itertools import combinations
import json
from pathlib import Path
import platform
import sys
import time
import zlib

ROOT = Path(__file__).resolve().parent.parent
SLOTS = tuple(combinations(range(6), 3))
EDGES = tuple(combinations(range(6), 2))
ALL = (1 << len(EDGES)) - 1
FORESTS = (
    ((0, 1), (0, 2), (0, 3), (0, 4)),  # star on five, isolated vertex
    ((0, 1), (1, 2), (2, 3), (3, 4)),  # path on five, isolated vertex
    ((0, 1), (0, 2), (0, 3), (3, 4)),  # third five-vertex tree, isolate
    ((0, 1), (0, 2), (0, 3), (4, 5)),  # star on four plus edge
    ((0, 1), (1, 2), (2, 3), (4, 5)),  # path on four plus edge
    ((0, 1), (1, 2), (3, 4), (4, 5)),  # two three-vertex paths
)
ANCHORS = tuple(SLOTS.index((0, 1, r)) for r in range(2, 6))
NEIGHBORS = tuple(tuple(t for t, b in enumerate(SLOTS)
                        if t != s and len(set(a) & set(b)) == 2)
                  for s, a in enumerate(SLOTS))


def sha(data):
    return hashlib.sha256(data).hexdigest()


def stamp():
    return datetime.now(timezone.utc).isoformat()


def save(path, record):
    temporary = path.with_suffix(path.suffix + ".tmp")
    temporary.write_text(json.dumps(record, indent=2, sort_keys=True) + "\n")
    temporary.replace(path)


def bits(mask):
    while mask:
        bit = mask & -mask
        yield bit.bit_length() - 1
        mask ^= bit


@lru_cache(maxsize=None)
def producer_components(mask):
    """Bitset transitive closure on six graph vertices."""
    reachable = [1 << v for v in range(6)]
    for e in bits(mask):
        u, v = EDGES[e]
        reachable[u] |= 1 << v
        reachable[v] |= 1 << u
    for k in range(6):
        for v in range(6):
            if reachable[v] & (1 << k):
                reachable[v] |= reachable[k]
    return tuple(reachable)


@lru_cache(maxsize=None)
def producer_span(mask):
    connected = producer_components(mask)
    return sum(1 << e for e, (u, v) in enumerate(EDGES)
               if connected[u] & (1 << v))


@lru_cache(maxsize=None)
def producer_joining_edges(left, right):
    return sum(1 << e for e, (u, v) in enumerate(EDGES)
               if (left & (1 << u) and right & (1 << v))
               or (left & (1 << v) and right & (1 << u)))


def producer_case(forest_index, choice):
    forest = FORESTS[forest_index]
    anchor_edges = [EDGES.index(e) for e in forest]
    # Cut masks always exclude graph vertex 0, so complements are identified.
    alternatives = []
    for r in range(4):
        candidates = [cut for cut in range(2, 64, 2)
                      if all(((cut >> u) ^ (cut >> v)) & 1 == int(j == r)
                             for j, (u, v) in enumerate(forest))]
        if len(candidates) != 2:
            raise AssertionError("each anchor forest edge must have exactly two cuts")
        alternatives.append(candidates)
    cuts = [alternatives[r][(choice >> r) & 1] for r in range(4)]
    assignment = [-1] * 20
    for s, e in zip(ANCHORS, anchor_edges):
        assignment[s] = e
    domains = [ALL] * 20
    for t in range(20):
        for r, s in enumerate(ANCHORS):
            if t in NEIGHBORS[s]:
                cut = cuts[r]
                domains[t] &= sum(1 << e for e, (u, v) in enumerate(EDGES)
                                  if ((cut >> u) ^ (cut >> v)) & 1 == 0)
    return assignment, domains, cuts


class Incomplete(Exception):
    pass


class Witness(Exception):
    def __init__(self, assignment):
        self.assignment = assignment


def produce_tree(assignment, domains, deadline, node_budget):
    tree = bytearray()
    leaves = 0
    levels = [0] * 17
    neighbor_masks = [0] * 20
    for s, e in enumerate(assignment):
        if e >= 0:
            for t in NEIGHBORS[s]:
                neighbor_masks[t] |= 1 << e

    def visit(depth):
        nonlocal leaves
        if len(tree) >= node_budget or time.monotonic() >= deadline:
            raise Incomplete()
        if depth == 16:
            raise Witness(assignment[:])
        blocked = [0] * 20
        for s, e in enumerate(assignment):
            if e < 0:
                continue
            components = producer_components(neighbor_masks[s])
            u, v = EDGES[e]
            if components[u] & (1 << v):
                raise AssertionError("producer reached an invalid assignment")
            joining = producer_joining_edges(components[u], components[v])
            for t in NEIGHBORS[s]:
                blocked[t] |= joining
        selected, candidates, size = -1, 0, 16
        for t, edge in enumerate(assignment):
            if edge >= 0:
                continue
            legal = domains[t] & ~(producer_span(neighbor_masks[t]) | blocked[t])
            count = legal.bit_count()
            if count < size:
                selected, candidates, size = t, legal, count
                if not count:
                    break
        tree.append(selected)
        levels[depth] += 1
        if not candidates:
            leaves += 1
            return
        for e in bits(candidates):
            assignment[selected] = e
            before = [(t, neighbor_masks[t]) for t in NEIGHBORS[selected]]
            for t, value in before:
                neighbor_masks[t] = value | (1 << e)
            visit(depth + 1)
            for t, value in before:
                neighbor_masks[t] = value
            assignment[selected] = -1

    visit(0)
    return bytes(tree), leaves, levels


def generate(args):
    identity = sha(Path(__file__).read_bytes())
    if args.output.exists():
        record = json.loads(args.output.read_text())
        if record.get("producer_sha256") != identity:
            raise SystemExit("Source changed: preserve previous record before a new output path")
        if record.get("status") == "complete_negative_certificate":
            raise SystemExit("Completed search is already preserved; verify it instead")
        if not args.resume:
            raise SystemExit("Output exists; inspect it and pass --resume explicitly")
    else:
        record = {
            "schema": 1, "started_utc": stamp(), "producer_sha256": identity,
            "python": platform.python_version(), "argv": sys.argv,
            "target": {"H": 5, "k": 3, "d": 1, "max_column_weight": 2},
            "scope": "fixed GF(2) scalar hints; unrestricted exact decoder; fixed far raw slots",
            "certificate_encoding": "per-case zlib+base64 preorder; byte is selected slot; all legal edges are children in ascending order",
            "cases_expected": 96, "cases": [], "interruptions": [],
            "independent_verification": "not_yet_run", "novelty_claim": False,
        }
    record["status"] = "prepared_running"
    save(args.output, record)
    deadline = time.monotonic() + args.seconds
    start = time.monotonic()
    for case_id in range(len(record["cases"]), 96):
        forest_index, choice = divmod(case_id, 16)
        assignment, domains, cuts = producer_case(forest_index, choice)
        record["active_case"] = case_id
        save(args.output, record)
        try:
            tree, leaves, levels = produce_tree(assignment, domains, deadline, args.max_nodes)
        except Incomplete:
            record["status"] = "incomplete_no_conclusion"
            record["interruptions"].append({"utc": stamp(), "case": case_id,
                                            "seconds_limit": args.seconds,
                                            "per_case_node_limit": args.max_nodes})
            save(args.output, record)
            print(json.dumps({"status": record["status"], "completed_cases": len(record["cases"])}))
            return
        except Witness as found:
            record["status"] = "witness_requires_independent_check"
            record["witness"] = found.assignment
            save(args.output, record)
            print(json.dumps({"status": record["status"], "case": case_id}))
            return
        compressed = zlib.compress(tree, level=9)
        record["cases"].append({
            "case": case_id, "forest": forest_index, "cut_choice": choice,
            "cut_vertex_masks": cuts, "nodes": len(tree), "leaves": leaves,
            "nodes_by_depth": levels, "tree_sha256": sha(tree),
            "tree_zlib_base64": base64.b64encode(compressed).decode("ascii"),
        })
        save(args.output, record)
        print(json.dumps({"case": case_id, "nodes": len(tree), "leaves": leaves}), flush=True)
    record["status"] = "complete_negative_certificate"
    record["completed_utc"] = stamp()
    record.pop("active_case", None)
    record["total_nodes"] = sum(c["nodes"] for c in record["cases"])
    record["total_leaves"] = sum(c["leaves"] for c in record["cases"])
    record["last_invocation_seconds"] = time.monotonic() - start
    save(args.output, record)
    print(json.dumps({"status": record["status"], "total_nodes": record["total_nodes"]}))


# The independent verifier below does not call producer_case/components/span/
# joining_edges or use the producer's NEIGHBORS table, domains or pruning.
# It explicitly traverses graph paths for each candidate and every target.
def verifier_path(edges, source, destination):
    adjacency = {v: set() for v in range(6)}
    for left, right in edges:
        adjacency[left].add(right)
        adjacency[right].add(left)
    visited, queue = {source}, [source]
    for vertex in queue:
        for neighbor in adjacency[vertex]:
            if neighbor == destination:
                return True
            if neighbor not in visited:
                visited.add(neighbor)
                queue.append(neighbor)
    return source == destination


def verifier_legal(assigned, slot, edge, targets, pairs):
    extended = dict(assigned)
    extended[slot] = edge
    for s, pair in extended.items():
        target = set(targets[s])
        forbidden_edges = [pairs[e] for t, e in extended.items()
                           if t != s and len(target.intersection(targets[t])) >= 2]
        u, v = pairs[pair]
        if verifier_path(forbidden_edges, u, v):
            return False
    return True


def verify(args):
    record = json.loads(args.output.read_text())
    if record.get("schema") != 1 or record.get("cases_expected") != 96:
        raise ValueError("wrong certificate schema or declared case count")
    if record.get("target") != {"H": 5, "k": 3, "d": 1, "max_column_weight": 2}:
        raise ValueError("wrong certificate target")
    if record.get("status") != "complete_negative_certificate":
        raise SystemExit("Only a complete negative certificate can prove nonexistence")
    if len(record["cases"]) != 96:
        raise ValueError("missing cases")
    # Fresh set-based construction of labels and edges; no producer adjacency.
    targets = list(combinations(range(6), 3))
    pairs = list(combinations(range(6), 2))
    total_nodes, total_leaves = 0, 0
    case_checks = []
    started = time.monotonic()
    for case_id, case in enumerate(record["cases"]):
        forest_index, choice = divmod(case_id, 16)
        if (case["case"], case["forest"], case["cut_choice"]) != (case_id, forest_index, choice):
            raise ValueError("case order/coverage mismatch")
        forest = FORESTS[forest_index]
        anchors = [targets.index((0, 1, r)) for r in range(2, 6)]
        cuts = []
        for r in range(4):
            alternatives = []
            for subset_size in range(1, 6):
                for vertices in combinations(range(1, 6), subset_size):
                    side = set(vertices)
                    crossings = [int((u in side) != (v in side)) for u, v in forest]
                    if crossings == [int(j == r) for j in range(4)]:
                        alternatives.append(sum(2 ** v for v in vertices))
            alternatives.sort()
            if len(alternatives) != 2:
                raise ValueError("incorrect forest/cut reduction")
            cuts.append(alternatives[(choice // (2 ** r)) % 2])
        if cuts != case["cut_vertex_masks"]:
            raise ValueError("cut certificate mismatch")
        allowed = []
        for t, target in enumerate(targets):
            choices = []
            for e, (u, v) in enumerate(pairs):
                valid = True
                for r, s in enumerate(anchors):
                    if s != t and len(set(target) & set(targets[s])) >= 2:
                        side = {a for a in range(6) if cuts[r] & (2 ** a)}
                        if (u in side) != (v in side):
                            valid = False
                if valid:
                    choices.append(e)
            allowed.append(choices)
        assigned = {s: pairs.index(e) for s, e in zip(anchors, forest)}
        tree = zlib.decompress(base64.b64decode(case["tree_zlib_base64"], validate=True))
        if len(tree) != case["nodes"] or sha(tree) != case["tree_sha256"]:
            raise ValueError("tree length or checksum mismatch")
        position, leaves = 0, 0
        levels = [0] * 17

        def replay(depth):
            nonlocal position, leaves
            if len(assigned) == 20:
                raise ValueError("certificate concealed a complete feasible assignment")
            if position >= len(tree):
                raise ValueError("truncated certificate")
            slot = tree[position]
            position += 1
            levels[depth] += 1
            if slot >= 20 or slot in assigned:
                raise ValueError("invalid branch variable")
            choices = [e for e in allowed[slot]
                       if verifier_legal(assigned, slot, e, targets, pairs)]
            if not choices:
                leaves += 1
                return
            for e in choices:
                assigned[slot] = e
                replay(depth + 1)
                del assigned[slot]

        replay(0)
        if position != len(tree) or leaves != case["leaves"] or levels != case["nodes_by_depth"]:
            raise ValueError("extra tree bytes or incorrect certificate statistics")
        total_nodes += position
        total_leaves += leaves
        case_checks.append({"case": case_id, "nodes": position, "leaves": leaves, "passed": True})
        print(json.dumps(case_checks[-1]), flush=True)
    if total_nodes != record["total_nodes"] or total_leaves != record["total_leaves"]:
        raise ValueError("incorrect overall statistics")
    result = {
        "passed": True, "checked_utc": stamp(), "verifier_sha256": sha(Path(__file__).read_bytes()),
        "certificate_sha256": sha(args.output.read_bytes()), "python": platform.python_version(),
        "method": "complete proof-tree replay; independent set-based constraints and BFS reachability",
        "cases": case_checks, "total_nodes": total_nodes, "total_leaves": total_leaves,
        "seconds": time.monotonic() - started, "solver_used": False,
        "scope": "nonexistence only for k=3,d=1,H=5,column-weight<=2,GF(2),fixed linear hints",
        "not_lean_formalization": True,
    }
    if args.review.exists():
        raise SystemExit("Verification output exists; choose a new --review path")
    save(args.review, result)
    print(json.dumps({k: v for k, v in result.items() if k != "cases"}))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("action", choices=("plan", "generate", "verify"), nargs="?", default="plan")
    parser.add_argument("--output", type=Path, default=ROOT / "evidence" / "graphic-obstruction.json")
    parser.add_argument("--review", type=Path, default=ROOT / "evidence" / "graphic-obstruction-review.json")
    parser.add_argument("--seconds", type=float, default=120)
    parser.add_argument("--max-nodes", type=int, default=1000000)
    parser.add_argument("--resume", action="store_true")
    args = parser.parse_args()
    if args.seconds <= 0 or args.max_nodes <= 0:
        parser.error("limits must be positive")
    if args.action == "generate":
        generate(args)
    elif args.action == "verify":
        verify(args)
    else:
        print(json.dumps({"status": "not_run", "cases": 96,
                          "node_limit_per_case": args.max_nodes,
                          "seconds_per_invocation": args.seconds,
                          "certificate": "complete preorder branch trees; independent BFS replay"}))


if __name__ == "__main__":
    main()
