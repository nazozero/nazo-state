#!/usr/bin/env python3
"""Bounded exhaustive search: optimal individual decoders need not share well."""
from collections import Counter
import hashlib
import itertools as it
import json
from pathlib import Path

from acceptance import xor_dot
from batch_acceptance import batch_tree, batch_witness, verify_batch


def candidate_decoders(columns, h, target, forbidden):
    forbidden = set(forbidden) | {1 - target}
    allowed = set(range(len(columns))) - forbidden - {target}
    result = []
    for q in range(1 << h):
        coeff = [xor_dot(q, g) for g in columns]
        if coeff[target] != 1 or any(coeff[i] for i in forbidden):
            continue
        raw = [i for i in allowed if coeff[i]]
        support = q | sum(1 << (h + i) for i in raw)
        result.append({"q": q, "hints": [i for i in range(h) if q & (1 << i)],
                       "raw": raw, "support_mask": support, "cost": support.bit_count()})
    return result


def search():
    checked = Counter()
    generated = Counter()
    stream = hashlib.sha256()
    for h in [2, 3]:
        options = [g for g in range(1 << h) if g.bit_count() <= 2]
        for length in [2, 3, 4]:
            key = f"H{h}_L{length}"
            for a, b in it.product(options[1:], repeat=2):
                if a == b:
                    continue
                for rest in it.product(options, repeat=length - 2):
                    for mask in range(1 << (length - 2)):
                        forbidden = [i + 2 for i in range(length - 2) if mask & (1 << i)]
                        columns = [a, b, *rest]
                        generated[key] += 1
                        all_decoders = [candidate_decoders(columns, h, t, forbidden) for t in [0, 1]]
                        if any(not values for values in all_decoders):
                            continue
                        checked[key] += 1
                        minimums = [min(v["cost"] for v in values) for values in all_decoders]
                        optimal = [[v for v in values if v["cost"] == best]
                                   for values, best in zip(all_decoders, minimums)]
                        scalar_union = min((x["support_mask"] | y["support_mask"]).bit_count()
                                           for x in optimal[0] for y in optimal[1])
                        full_union = min((x["support_mask"] | y["support_mask"]).bit_count()
                                         for x in all_decoders[0] for y in all_decoders[1])
                        stream.update(json.dumps([h, columns, forbidden, scalar_union, full_union]).encode() + b"\n")
                        if scalar_union > full_union:
                            case = {"hints": h, "columns": columns, "targets": [0, 1], "forbidden": forbidden}
                            witness = batch_witness(case)
                            assert witness["cost"] == full_union == batch_tree(case)
                            verify_batch(case, witness)
                            return {"status": "strict_gap_found", "case": case,
                                    "all_scalar_decoders": all_decoders, "all_individually_optimal": optimal,
                                    "minimum_union_of_individually_optimal": scalar_union,
                                    "joint_optimal": witness, "exact_adaptive_optimum": full_union,
                                    "generated_before_stop": dict(generated), "feasible_checked": dict(checked),
                                    "stream_sha256": stream.hexdigest(),
                                    "budget": "deterministic H=2,3; L=2..4; at most 5880 H3,L4 cases; stop at first strict gap",
                                    "minimality": "first in increasing H,L scan; H3,L<=3 exhausted; no global novelty claim"}
    raise AssertionError("bounded search failed to regenerate retained witness")


if __name__ == "__main__":
    result = search()
    result["source_sha256"] = {p.name: hashlib.sha256(p.read_bytes()).hexdigest()
                               for p in [Path(__file__), Path(__file__).with_name("acceptance.py"),
                                         Path(__file__).with_name("batch_acceptance.py")]}
    Path(__file__).with_name("scalar-union-gap.json").write_text(json.dumps(result, indent=2) + "\n")
    print(json.dumps({k: result[k] for k in ["status", "case", "minimum_union_of_individually_optimal", "exact_adaptive_optimum"]}))
