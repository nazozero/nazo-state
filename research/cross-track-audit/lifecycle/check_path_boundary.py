#!/usr/bin/env python3
"""Independent XOR-incidence / pending-frontier certificate check."""
import argparse
import hashlib
import json
from pathlib import Path


def boundary(length, edge_mask):
    out = [0] * (length + 1)
    for e in range(length):
        if edge_mask >> e & 1:
            out[e] ^= 1
            out[e + 1] ^= 1
    return [v for v, x in enumerate(out) if x]


def labels(c):
    out = [0] * (len(c) + 1)
    for i, x in enumerate(c):
        out[i] ^= x
        out[i + 1] ^= x
    return out


def corrected(c, frontier, delta):
    out = labels(c)
    out[0] ^= delta
    out[frontier] ^= delta
    return out


def main():
    p = argparse.ArgumentParser()
    p.add_argument("--out", type=Path, required=True)
    args = p.parse_args()
    cases = []
    for length in range(1, 15):
        internal_witnesses = 0
        max_boundary = 0
        for mask in range(1 << length):
            b = boundary(length, mask)
            # Count connected nonempty intervals by direct traversal.
            components = 0
            previous = False
            for e in range(length):
                present = bool(mask >> e & 1)
                if present and not previous:
                    components += 1
                previous = present
            assert len(b) == 2 * components
            max_boundary = max(max_boundary, len(b))
            if mask not in (0, (1 << length) - 1):
                assert any(0 < v < length for v in b)
                internal_witnesses += 1
        for prefix in range(length + 1):
            b = boundary(length, (1 << prefix) - 1)
            assert b == ([] if prefix == 0 else [0, prefix])
        cases.append({"edges": length, "all_subsets_checked": 1 << length,
                      "proper_nonempty_subsets_with_internal_ghost": internal_witnesses,
                      "prefixes_checked": length + 1,
                      "maximum_boundary_support": max_boundary})

    # Minimal distinct-label path: labels(1,3) = (1,2,3).
    start = [1, 3]
    delta = 2
    old = labels(start)
    after_edge = [start[0] ^ delta, start[1]]
    final = [x ^ delta for x in start]
    assert old == [1, 2, 3] and labels(final) == [3, 2, 1]
    assert labels(after_edge)[1] == 0  # Logically untouched middle label.
    assert corrected(start, 0, delta) == old
    assert corrected(after_edge, 1, delta) == old
    assert corrected(final, 2, delta) == old
    edge_first = corrected(after_edge, 0, delta)
    meta_first = corrected(start, 1, delta)
    assert edge_first != old and meta_first != old
    assert edge_first == meta_first == [3, 0, 3]
    result = {"classification": "finite algebra check, not a concurrent implementation proof",
              "source_sha256": hashlib.sha256(Path(__file__).read_bytes()).hexdigest(),
              "cases": cases,
              "minimal_trace": {
                  "old_edges": start, "old_labels": old, "delta": delta,
                  "first_edge_changed": after_edge, "raw_intermediate_labels": labels(after_edge),
                  "final_edges": final, "final_labels": labels(final),
                  "stable_prefix_with_matching_certificate": corrected(after_edge, 1, delta),
                  "edge_first_with_old_frontier": edge_first,
                  "metadata_first_with_old_edges": meta_first,
                  "logical_middle_label_before_and_after": 2,
              },
              "checked_identity": "boundary(prefix length p) = {start,frontier} for p>0; empty for p=0"}
    args.out.write_text(json.dumps(result, indent=2) + "\n")
    print(json.dumps({"all_edge_subsets": sum(r["all_subsets_checked"] for r in cases),
                      "proper_subsets": sum(r["proper_nonempty_subsets_with_internal_ghost"] for r in cases),
                      "prefixes": sum(r["prefixes_checked"] for r in cases),
                      "publication_gap_negative_controls": 2}))


if __name__ == "__main__":
    main()
