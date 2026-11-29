"""Independent finite set/graph oracle for Issue #29 mathematical lemmas.

No imports from the Rust construction. Natural labels are arrival positions.
Every predecessor mask is a downset of the preceding prefix.
"""
from collections import Counter, deque
import hashlib
import json
from pathlib import Path


def incomparable(p, a, b):
    return a != b and not (p[max(a, b)] >> min(a, b)) & 1


def chain(p, vertices):
    return all(not incomparable(p, a, b)
               for a in vertices for b in vertices if a < b)


def components(p):
    remaining = set(range(len(p)))
    result = []
    while remaining:
        first = min(remaining)
        remaining.remove(first)
        todo = [first]
        component = {first}
        while todo:
            a = todo.pop()
            neighbors = {b for b in remaining if incomparable(p, a, b)}
            remaining -= neighbors
            component |= neighbors
            todo.extend(neighbors)
        result.append(component)
    return result


def bipartition(p, vertices):
    colors = {}
    for first in sorted(vertices):
        if first in colors:
            continue
        colors[first] = 0
        todo = deque([first])
        while todo:
            a = todo.popleft()
            for b in sorted(vertices):
                if incomparable(p, a, b):
                    if b in colors:
                        assert colors[b] != colors[a]
                    else:
                        colors[b] = 1 - colors[a]
                        todo.append(b)
    return [{a for a in vertices if colors[a] == color} for color in (0, 1)]


def downsets(p):
    for mask in range(1 << len(p)):
        if all(not (mask >> a) & 1 or not p[a] & ~mask
               for a in range(len(p))):
            yield mask


def assert_components(p, cs):
    for c in cs:
        assert c == set(range(min(c), max(c) + 1))
    for i, c in enumerate(cs):
        for d in cs[i + 1:]:
            assert all((p[b] >> a) & 1 for a in c for b in d)


def extension_check(p, predecessor_mask, old_components):
    n = len(p)
    q = p + (predecessor_mask,)
    new_components = components(q)
    assert_components(q, new_components)
    nontrivial = [c for c in old_components if len(c) > 1]
    active = nontrivial[-1] if nontrivial else set()
    tail_start = max(active) + 1 if active else 0
    tail = set(range(tail_start, n))
    missing = set(range(n)) - {a for a in range(n)
                               if (predecessor_mask >> a) & 1}
    assert chain(p, missing)
    # Earlier nontrivial components and the components before the active one
    # are literally unchanged, not just isomorphic.
    for c in old_components:
        if active and max(c) < min(active):
            assert c in new_components
    touched_nontrivial = [c for c in nontrivial if c & missing]
    assert len(touched_nontrivial) <= 1
    if touched_nontrivial:
        assert touched_nontrivial == [active]
        assert tail <= missing
        sides = bipartition(p, active)
        touched = [i for i, s in enumerate(sides) if s & missing]
        assert len(touched) == 1
        i = touched[0]
        after = [sides[i] | tail, sides[1 - i] | {n}]
        assert all(chain(q, s) for s in after)
        assert set.union(*after) == active | tail | {n}
        assert active | tail | {n} in new_components
        assert min(active | tail | {n}) == min(active)
        # Component maxima must be incomparable; two comparisons determine
        # whether and on which side this case occurs.
        tops = [max(s) for s in sides]
        assert incomparable(p, *tops)
        assert ((predecessor_mask >> tops[1 - i]) & 1)
        assert not ((predecessor_mask >> tops[i]) & 1)
        return "active_component_join"
    assert missing <= tail
    if missing:
        assert missing == set(range(min(missing), n))
        after = [missing, {n}]
        assert all(chain(q, s) for s in after)
        assert missing | {n} in new_components
        if active:
            assert active in new_components
        return "tail_suffix_join"
    assert {n} in new_components
    return "universal_append"


def threshold_step(p, old_colors, predecessor_mask, budget):
    """Executable online upper strategy; every input is present-prefix data."""
    n = len(p)
    cs = components(p)
    nontrivial = [c for c in cs if len(c) > 1]
    active = nontrivial[-1] if nontrivial else set()
    tail_start = max(active) + 1 if active else 0
    tail = set(range(tail_start, n))
    missing = set(range(n)) - {a for a in range(n)
                               if (predecessor_mask >> a) & 1}
    colors = list(old_colors)
    if not missing:
        new_color = 0 if len(active) <= budget else len(tail) % 2
    elif missing & active:
        sample = min(missing & active)
        neighbor_color = colors[sample]
        assert all(colors[a] == neighbor_color for a in missing & active)
        if len(active) <= budget:
            assert all(colors[a] == 0 for a in tail)
            if neighbor_color:
                for a in active:
                    colors[a] ^= 1
            new_color = 1
        else:
            for a in tail:
                colors[a] = neighbor_color
            new_color = 1 - neighbor_color
    else:
        assert missing <= tail
        ones = sum(colors[a] for a in missing)
        majority = int(2 * ones > len(missing))
        for a in missing:
            colors[a] = majority
        new_color = 1 - majority
    recourse = sum(a != b for a, b in zip(colors, old_colors))
    colors.append(new_color)
    q = p + (predecessor_mask,)
    assert all(chain(q, [a for a, c in enumerate(colors) if c == color])
               for color in (0, 1))
    return tuple(colors), recourse


def fixed_orientation_step(p, old_colors, predecessor_mask):
    """Set-based simulation of symbolic rules, including conceptual recolours."""
    n = len(p)
    nontrivial = [c for c in components(p) if len(c) > 1]
    active = nontrivial[-1] if nontrivial else set()
    tail_start = max(active) + 1 if active else 0
    tail = set(range(tail_start, n))
    assert all(old_colors[a] == 0 for a in tail)
    missing = set(range(n)) - {a for a in range(n)
                               if (predecessor_mask >> a) & 1}
    colors = list(old_colors)
    if missing & active:
        neighbor_color = colors[min(missing & active)]
        assert all(colors[a] == neighbor_color for a in missing & active)
        for a in tail:
            colors[a] = neighbor_color
        new_color = 1 - neighbor_color
    elif missing:
        assert missing <= tail
        new_color = 1
    else:
        new_color = 0
    changed = {a for a in range(n) if colors[a] != old_colors[a]}
    assert all(old_colors[a] == 0 and colors[a] == 1 for a in changed)
    colors.append(new_color)
    q = p + (predecessor_mask,)
    assert all(chain(q, [a for a, c in enumerate(colors) if c == color])
               for color in (0, 1))
    return tuple(colors), changed


def all_small_posets(max_n=8):
    counts = Counter({0: 1})
    shapes = Counter()
    levels = [((), ((), (), ()), (), frozenset())]
    strategy_counts = Counter()
    strategy_max = Counter()
    cumulative_max = Counter()
    one_step_max = Counter()
    for n in range(max_n):
        following = []
        for p, strategy_colors, fixed_colors, previously_changed in levels:
            cs = components(p)
            assert_components(p, cs)
            for downset in downsets(p):
                missing = [a for a in range(n) if not (downset >> a) & 1]
                # Since old width is <=2, the extension has width <=2 iff
                # its incomparable-to-new vertices are a chain.
                if not chain(p, missing):
                    continue
                shapes[extension_check(p, downset, cs)] += 1
                next_colors = []
                for r, old_colors in enumerate(strategy_colors):
                    colors, recourse = threshold_step(p, old_colors, downset, r)
                    horizon = 3 if r == 0 else 3 * r + 2
                    if n + 1 <= horizon:
                        assert recourse <= r
                        strategy_counts[r] += 1
                        strategy_max[r] = max(strategy_max[r], recourse)
                    next_colors.append(colors)
                fixed_next, changed = fixed_orientation_step(p, fixed_colors, downset)
                assert not changed & previously_changed
                changed_total = previously_changed | changed
                assert len(changed_total) <= max(0, n - 2)
                cumulative_max[n + 1] = max(cumulative_max[n + 1], len(changed_total))
                one_step_max[n + 1] = max(one_step_max[n + 1], len(changed))
                following.append((p + (downset,), tuple(next_colors),
                                  fixed_next, frozenset(changed_total)))
        counts[n + 1] = len(following)
        levels = following
    return {"naturally_labelled_posets_by_size": dict(counts),
            "all_insertions_checked": sum(shapes.values()),
            "cases": dict(shapes),
            "maximum_n": max_n,
            "threshold_strategy_within_proved_horizon": {
                r: {"insertions": strategy_counts[r],
                    "maximum_recourse": strategy_max[r],
                    "horizon_checked": min(max_n, 3 if r == 0 else 3 * r + 2)}
                for r in range(3)},
            "fixed_orientation_strategy": {
                "every_event_changes_at_most_once": True,
                "every_change_is_zero_to_one": True,
                "max_cumulative_recourse_by_n": dict(cumulative_max),
                "max_single_step_recourse_by_n": dict(one_step_max)}}


def lower_bound_controls():
    output = []
    for r in range(1, 6):
        a_count = r
        b = a_count
        base_size = a_count + 1
        tail_size = 2 * r + 1
        old_n = base_size + tail_size
        # Chain A then incomparable b then a chain above both old sides.
        p = tuple((1 << i) - 1 for i in range(a_count)) + (0,)
        p += tuple((1 << i) - 1 for i in range(base_size, old_n))
        tail = list(range(base_size, old_n))
        checked = 0
        minimum_required = old_n
        witness = None
        for base_orientation in (0, 1):
            for tail_bits in range(1 << tail_size):
                old = ([base_orientation] * a_count
                       + [1 - base_orientation]
                       + [(tail_bits >> j) & 1 for j in range(tail_size)])
                majority = int(sum(old[i] for i in tail) > tail_size // 2)
                neighbor_color = 1 - majority
                neighbor_side = (set(range(a_count))
                                 if base_orientation == neighbor_color else {b})
                predecessors = set(range(base_size)) - neighbor_side
                q = p + (sum(1 << i for i in predecessors),)
                assert len(components(q)) == 1
                # Independent graph two-colouring, not the adversary's formula.
                sides = bipartition(q, set(range(old_n + 1)))
                final = [int(i in sides[1]) for i in range(old_n + 1)]
                recourse = min(sum(old[i] != final[i] for i in range(old_n)),
                               sum(old[i] == final[i] for i in range(old_n)))
                assert recourse >= r + 1
                assert all(chain(q, s) for s in sides)
                minimum_required = min(minimum_required, recourse)
                if witness is None or recourse < witness["required_recourse"]:
                    witness = {"old_colors": old, "last_predecessors": sorted(predecessors),
                               "required_recourse": recourse}
                checked += 1
        output.append({"r": r, "events": old_n + 1,
                       "all_legal_old_colorings_checked": checked,
                       "least_forced_recourse": minimum_required,
                       "witness": witness})
    return output


def main():
    source = Path(__file__)
    print(json.dumps({"status": "all assertions passed",
                      "source_sha256": hashlib.sha256(source.read_bytes()).hexdigest(),
                      "structural_controls": all_small_posets(),
                      "explicit_recourse_adversary": lower_bound_controls(),
                      "arbitrary_size_proof": "RESULTS.md; not established by enumeration",
                      "rust_or_concurrent_validation": False}, indent=2))


if __name__ == "__main__":
    main()
