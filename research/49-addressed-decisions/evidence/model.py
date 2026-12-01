"""Independent finite crash oracle. Run with Python 3.10+; stdout is deterministic JSON."""
import json
from collections import Counter
from dataclasses import dataclass
from itertools import combinations, product
from fractions import Fraction
from functools import lru_cache


# Empty string is the root. hot and alias are unequal keys in one routing leaf.
ROUTE = {"hot": "00", "alias": "00", "near": "01", "cold": "10", "gone": "11"}
HOMES = ("", "0", "1", "00", "01", "10", "11")
INDEX = {name: i for i, name in enumerate(HOMES)}
PATH = {key: tuple(INDEX[leaf[:n]] for n in range(len(leaf) + 1))
        for key, leaf in ROUTE.items()}
EMPTY = tuple(() for _ in HOMES)


@dataclass(frozen=True)
class Cell:
    rev: int
    value: str | None
    expires: int | None = None


# A request consists of its already evaluated changes. The reference never reads disk.
OPS = {
    "siblings": (("hot", "old", None), ("near", "N", None)),
    "remote": (("hot", "old", None), ("cold", "C", None)),
    "reverse_remote": (("alias", "A", None), ("gone", "G", None)),
    "leaf_collision": (("alias", "A2", None), ("hot", "H", None)),
    "new_hot": (("hot", "new", None),),
    "delete_hot": (("hot", None, None),),
    "expires_hot": (("hot", "short", 25),),
}
ACTIONS = tuple(OPS) + tuple("vacuum:" + home for home in HOMES)

# Fault model: pre-existing durable name retained until atomic replacement. Both old and
# new complete names are permitted between rename and successful directory sync. Temp
# data never participates. No surviving prior-sync data may tear, disappear or revert.
CUTS = {
    "before_temp": ("old",),
    "partial_temp": ("old",),
    "complete_unsynced_temp": ("old",),
    "after_file_sync": ("old",),
    "after_rename_before_dir_sync": ("old", "new"),
    "after_dir_sync_before_ack": ("new",),
    "after_ack": ("new",),
}


def path_head(image, key, skip=None):
    candidates = [cell for home in PATH[key] if home != skip
                  for k, cell in image[home] if k == key]
    return max(candidates, key=lambda x: x.rev, default=None)


def lca(keys):
    common = ROUTE[keys[0]]
    for key in keys[1:]:
        leaf = ROUTE[key]
        while not leaf.startswith(common):
            common = common[:-1]
    return INDEX[common]


def replace(image, home, rows):
    return image[:home] + (tuple(sorted(rows.items())),) + image[home + 1:]


@lru_cache(None)
def stage(image, action):
    if action.startswith("vacuum:"):
        home = INDEX[action.partition(":")[2]]
        rows = {k: c for k, c in image[home] if c.rev == path_head(image, k).rev}
    else:
        edits = OPS[action]
        home = lca([k for k, _, _ in edits])
        rows = dict(image[home])
        for k, v, until in edits:
            prev = path_head(image, k)
            rows[k] = Cell(prev.rev + 1 if prev else 1, v, until)
    return replace(image, home, rows)


@lru_cache(None)
def oracle(before, action):
    state = dict(before)
    for k, v, until in OPS.get(action, ()):
        state[k] = Cell(state[k].rev + 1 if k in state else 1, v, until)
    return tuple(sorted(state.items()))


def visible(rows, now):
    return {k: c.value for k, c in rows.items()
            if c.value is not None and (c.expires is None or now < c.expires)}


@lru_cache(None)
def verify(image, expected):
    actual = {}
    for key in ROUTE:
        winner = path_head(image, key)
        if winner is not None:
            actual[key] = winner
        records = [cell for bucket in image for k, cell in bucket if k == key]
        assert len({cell.rev for cell in records}) == len(records)
    assert actual == dict(expected)
    for now in (24, 25, 26):
        assert visible(actual, now) == visible(dict(expected), now)
    for home, rows in enumerate(image):
        assert all(home in PATH[key] for key, _ in rows)
    return True


def crash_branches(image, expected, action, counts):
    next_image, next_expected = stage(image, action), oracle(expected, action)
    assert sum(a != b for a, b in zip(image, next_image)) <= 1
    distinct = set()
    for cut, answers in CUTS.items():
        for old_or_new in answers:
            recovered = ((image, expected) if old_or_new == "old"
                         else (next_image, next_expected))
            assert verify(*recovered)
            counts[cut] += 1
            distinct.add(recovered)
    return distinct


def explicit_controls():
    # A moved tombstone must survive even while a valid superseded remote image exists.
    remote = stage(EMPTY, "remote")
    deleted = stage(remote, "delete_hot")
    leaf = INDEX[ROUTE["hot"]]
    bad_purge = replace(deleted, leaf, {})
    assert path_head(deleted, "hot").value is None
    assert path_head(bad_purge, "hot").value == "old"
    # Leaving out any level can miss an ACK. Cold reads start with *only* known paths.
    omissions = {}
    for action in ("new_hot", "siblings", "remote"):
        im = stage(EMPTY, action)
        home = lca([k for k, _, _ in OPS[action]])
        assert path_head(im, "hot", skip=home) is None
        omissions[HOMES[home] or "root"] = action
    # Whole-head rollback to old valid bytes equals the no-second-request history.
    # Revert the home while retaining other homes (there are no independent new bits).
    twice = stage(remote, "new_hot")
    reverted = twice[:leaf] + (remote[leaf],) + twice[leaf + 1:]
    assert reverted == remote and path_head(twice, "hot") != path_head(reverted, "hot")
    # Local geometry + payload + checksums of these bytes cannot encode which of
    # two conflicting complete decisions won: removing revisions conflates them.
    first_root = stage(stage(EMPTY, "remote"), "new_hot")
    first_leaf = stage(stage(EMPTY, "new_hot"), "remote")
    def strip_versions(image):
        return tuple(tuple((k, c.value, c.expires) for k, c in bucket) for bucket in image)
    assert strip_versions(first_root) == strip_versions(first_leaf)
    assert path_head(first_root, "hot").value == "new"
    assert path_head(first_leaf, "hot").value == "old"
    # Expired current record must not resurrect an older unexpired one at its deadline.
    timed = stage(remote, "expires_hot")
    candidates = [c for bucket in timed for k, c in bucket if k == "hot"]
    def live(c):
        return c.value is not None and (c.expires is None or 25 < c.expires)
    assert not live(path_head(timed, "hot"))
    assert max(filter(live, candidates), key=lambda c: c.rev).value == "old"
    # Short histories exercise stale-only vacuum and cross-home cold-member survival.
    old_root = stage(EMPTY, "remote")
    pair = stage(old_root, "leaf_collision")
    clean = stage(pair, "vacuum:")
    assert clean != pair and dict(clean[INDEX[""]]) == {"cold": Cell(1, "C")}
    assert path_head(clean, "alias").value == "A2"
    # Distinct modified keys can share the root when each transaction spans leaves.
    assert set(k for k, _, _ in OPS["remote"]).isdisjoint(k for k, _, _ in OPS["reverse_remote"])
    assert lca(["hot", "cold"]) == lca(["alias", "gone"]) == INDEX[""]
    return {
        "omit_one_level_loses_value": omissions,
        "remove_max_tombstone_resurrects": "old",
        "removing_conflict_order_merges_histories_with_different_winners": True,
        "drop_expired_versions_before_selecting_max_resurrects": "old",
        "whole_valid_local_head_rollback_equals_other_history": True,
        "stale_only_vacuum_preserves_cold_member_and_colliding_key": True,
        "disjoint_cross_subtree_writes_share_root": True,
    }


def intersection_examples():
    # A point miss must probe the unique address changed by a one-home insertion
    # or its observation before and after is identical. These three finite paths
    # admit every pair of keys without any universally reachable home.
    triangle = (frozenset("AB"), frozenset("BC"), frozenset("AC"))
    assert all(a & b for a, b in combinations(triangle, 2))
    assert not frozenset.intersection(*triangle)
    # Finite sample of the general constructive argument. If there is no common
    # address then each address of the first key has a counter-key missing it.
    families = 0
    failures = 0
    for family in product(tuple(frozenset(h for h, present in zip("ABC", bits) if present)
                                for bits in product((0, 1), repeat=3) if any(bits)),
                          repeat=4):
        families += 1
        if frozenset.intersection(*family):
            continue
        failures += 1
        blockers = [family[0]] + [next(path for path in family if h not in path)
                                  for h in family[0]]
        assert not frozenset.intersection(*blockers)
        assert len(blockers) <= 1 + len(family[0])
    return {"four_key_three_address_families": families,
            "families_with_constructed_infeasible_touch_set": failures,
            "triangle_all_pairs_supported_triple_impossible": True}


def structural_cost():
    # One key in each half, all 512 keys unequal. Count fixed-width live members
    # encoded by complete replacement, excluding headers and storage implementation.
    head = set()
    members_written = 0
    for i in range(256):
        head.update(((0, i), (1, i)))
        members_written += len(head)
    assert members_written == 256 * 257
    # Only the top routing bit matters for the root. Exhaust independent equal-
    # probability top-bit vectors; distinct application keys may share a leaf.
    shares = {}
    for width in (1, 2, 4, 8):
        vectors = list(product((0, 1), repeat=width))
        fraction = Fraction(sum(len(set(bits)) == 2 for bits in vectors), len(vectors))
        shares[str(width)] = str(fraction)
    return {
        "disjoint_cross_half_two_key_transactions": 256,
        "logical_changes": len(head),
        "complete_root_member_writes": members_written,
        "member_write_amplification": str(Fraction(members_written, len(head))),
        "root_probability_by_width_independent_uniform_top_bits": shares,
    }


def main():
    # Build all ordered, ACKed prefixes of exactly two requests. Different logical
    # histories are counted separately. Deduplicate equivalent durable outcomes *only*
    # before advancing from crash one to crash two; counts never imply independence.
    first, second = Counter(), Counter()
    edges = 0
    for prefix in product(OPS, repeat=2):
        image, expected = EMPTY, ()
        for action in prefix:
            image, expected = stage(image, action), oracle(expected, action)
            assert verify(image, expected)
        for a in ACTIONS:
            after_first = crash_branches(image, expected, a, first)
            for im, ref in after_first:
                for b in ACTIONS:
                    crash_branches(im, ref, b, second)
                    edges += 1
    print(json.dumps({
        "schema": 1, "keys": len(ROUTE), "homes": len(HOMES),
        "tree_depth": 2, "point_home_bound": 3,
        "whole_home_replacements_per_step_at_most": 1,
        "acked_prefixes_of_two": len(OPS) ** 2, "actions_per_crash": len(ACTIONS),
        "first_cut_outcomes": dict(sorted(first.items())),
        "first_outcome_total": sum(first.values()),
        "second_outcome_total": sum(second.values()),
        "second_cut_outcomes": dict(sorted(second.items())),
        "second_edges_after_first_equivalence_reduction": edges,
        "distinct_image_reference_pairs_verified": verify.cache_info().currsize,
        "negative_and_guard_controls": explicit_controls(),
        "structural_cost": structural_cost(),
        "single_home_lookup_path_intersections": intersection_examples(),
    }, ensure_ascii=False, indent=2, sort_keys=True))


if __name__ == "__main__":
    main()
