"""Independent finite check of the width-two online chain adversary.

This is mathematical evidence, not a Rust prototype or a benchmark.
Run from any directory; output contains every branch, with no timing claim.
"""
import itertools
import json


def comparable(x, y, relation):
    return x == y or (x, y) in relation or (y, x) in relation


def antichains(vertices, relation):
    return [list(xs)
            for k in range(len(vertices) + 1)
            for xs in itertools.combinations(vertices, k)
            if all(not comparable(x, y, relation)
                   for x, y in itertools.combinations(xs, 2))]


def is_chain(xs, relation):
    return all(comparable(x, y, relation)
               for x, y in itertools.combinations(xs, 2))


def main():
    cases = []
    for host in ("a", "b"):
        other = "b" if host == "a" else "a"
        relation = {("a", "c"), ("b", "c"), (host, "d")}
        assert all(not (v, u) in relation for u, v in relation)
        assert all((x, z) in relation
                   for x, y in relation for y2, z in relation if y == y2)
        prefixes = []
        for size in range(1, 5):
            vertices = tuple("abcd"[:size])
            induced = {(x, y) for x, y in relation
                       if x in vertices and y in vertices}
            ac = antichains(vertices, induced)
            assert max(map(len, ac)) <= 2
            assert not any(x == vertices[-1] for x, y in induced)
            prefixes.append({"vertices": vertices,
                             "width": max(map(len, ac))})
        tops = ("c", other)
        assert all((top, "d") not in relation for top in tops)
        repair = [[host, "d"], [other, "c"]]
        assert all(is_chain(xs, relation) for xs in repair)
        cases.append({"c_assigned_after": host,
                      "strict_relation": sorted(map(list, relation)),
                      "prefixes": prefixes,
                      "chain_tops_before_d": tops,
                      "legal_append_choices_for_d": [],
                      "maximum_antichains": [x for x in antichains(tuple("abcd"), relation)
                                             if len(x) == 2],
                      "offline_two_chain_partition": repair})
    print(json.dumps({"status": "all assertions passed",
                      "model": "up-growing; irrevocable chain assignment",
                      "adversary_branches": cases,
                      "third_chain_for_c": "already violates two-chain guarantee"},
                     indent=2))


if __name__ == "__main__":
    main()
