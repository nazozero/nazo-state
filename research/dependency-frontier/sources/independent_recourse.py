"""Independent width-two recourse oracle; standard library only.

Does not import candidate/math code. Incoming ideals and legal colorings are
enumerated directly; finite minimax is independent of the constructive policy.
No performance claims. Intended budget: timeout 55s python3 this_file.py.
"""

from functools import cache
import json


def bits(mask):
    while mask:
        bit = mask & -mask
        yield bit.bit_length() - 1
        mask -= bit


def adjacent(pred, a, b):
    """Incomparability, computed independently from transitive predecessor sets."""
    if a > b:
        a, b = b, a
    return a != b and not (pred[b] >> a & 1)


@cache
def extensions(pred):
    n = len(pred)
    full = (1 << n) - 1
    legal = []
    for down in range(1 << n):
        if any(pred[i] & ~down for i in bits(down)):
            continue
        outside = tuple(bits(full ^ down))
        # Adding a maximal x preserves width <= 2 precisely when its
        # incomparable old elements form a chain (old width <= 2 by induction).
        if any(adjacent(pred, a, b)
               for j, a in enumerate(outside) for b in outside[j + 1:]):
            continue
        legal.append(down)
    return tuple(legal)


@cache
def components(pred):
    remaining = set(range(len(pred)))
    answer = []
    while remaining:
        seed = min(remaining)
        remaining.remove(seed)
        todo = [seed]
        found = [seed]
        while todo:
            a = todo.pop()
            for b in tuple(remaining):
                if adjacent(pred, a, b):
                    remaining.remove(b)
                    todo.append(b)
                    found.append(b)
        answer.append(tuple(sorted(found)))
    return tuple(answer)


@cache
def legal_colorings(pred):
    """All proper two-colorings, constructed by independent graph BFS."""
    choices = [0]
    for comp in components(pred):
        side = {comp[0]: 0}
        todo = [comp[0]]
        while todo:
            a = todo.pop()
            for b in comp:
                if adjacent(pred, a, b):
                    if b in side:
                        assert side[b] != side[a]
                    else:
                        side[b] = 1 - side[a]
                        todo.append(b)
        mask = sum(1 << x for x in comp)
        one = sum(1 << x for x, color in side.items() if color)
        choices = [old | choice for old in choices for choice in (one, one ^ mask)]
    return tuple(choices)


def is_proper(pred, coloring):
    return all((coloring >> a & 1) != (coloring >> b & 1)
               for b in range(len(pred)) for a in range(b)
               if adjacent(pred, a, b))


def solve(horizon, budget):
    states = 0
    @cache
    def win(pred, color):
        nonlocal states
        states += 1
        if len(pred) == horizon:
            return True
        oldmask = (1 << len(pred)) - 1
        for down in extensions(pred):
            child = pred + (down,)
            successors = [c for c in legal_colorings(child)
                          if ((c ^ color) & oldmask).bit_count() <= budget]
            if not any(win(child, min(c, c ^ ((1 << len(child)) - 1)))
                       for c in successors):
                return False
        return True
    result = win((), 0)
    return {"horizon": horizon, "budget": budget,
            "online_winning": result, "minimax_states": states}


def policy(pred, color, down, budget):
    n = len(pred)
    cc = components(pred)
    rigid = [c for c in cc if len(c) > 1]
    active = rigid[-1] if rigid else ()
    boundary = max(active) + 1 if active else 0
    tail = tuple(range(boundary, n))
    # Independently audit the claimed interval structure instead of merely
    # relying on it to build the graph or enumerate legal requests.
    assert all(tuple(range(min(c), max(c) + 1)) == c for c in cc)
    assert all(len(c) == 1 for c in cc if c[0] >= boundary)
    outside = set(range(n)) - set(bits(down))
    assert outside <= set(active) | set(tail)
    s = len(active)
    if s <= budget:
        assert all(not (color >> x & 1) for x in tail)
    else:
        assert all((color >> x & 1) == (i % 2) for i, x in enumerate(tail))
    result = color
    if not outside:
        new = 0 if s <= budget else len(tail) % 2
    elif outside & set(active):
        assert set(tail) <= outside
        touched = outside & set(active)
        neighbor_colors = {color >> x & 1 for x in touched}
        assert len(neighbor_colors) == 1
        neighbor = next(iter(neighbor_colors))
        if s <= budget:
            if neighbor:
                result ^= sum(1 << x for x in active)
            new = 1
        else:
            for x in tail:
                if neighbor:
                    result |= 1 << x
                else:
                    result &= ~(1 << x)
            new = 1 - neighbor
    else:
        assert outside <= set(tail)
        suffix = tuple(sorted(outside))
        assert suffix == tuple(range(min(suffix), n))
        ones = sum(color >> x & 1 for x in suffix)
        neighbor = int(2 * ones > len(suffix))
        for x in suffix:
            if neighbor:
                result |= 1 << x
            else:
                result &= ~(1 << x)
        new = 1 - neighbor
    return result | new << n


def check_policy(horizon, budget):
    counts = [0] * (horizon + 1)
    max_recourse = 0
    def visit(pred, color):
        nonlocal max_recourse
        counts[len(pred)] += 1
        assert is_proper(pred, color)
        if len(pred) == horizon:
            return
        for down in extensions(pred):
            child = pred + (down,)
            new = policy(pred, color, down, budget)
            recourse = ((new ^ color) & ((1 << len(pred)) - 1)).bit_count()
            assert recourse <= budget, (pred, color, down, new, recourse)
            assert is_proper(child, new)
            max_recourse = max(max_recourse, recourse)
            visit(child, new)
    visit((), 0)
    return {"horizon": horizon, "budget": budget,
            "naturally_labelled_posets_per_size": counts,
            "max_observed_recourse": max_recourse,
            "status": "all legal incoming ideals and policy outputs checked"}


def main():
    minimax = [solve(n, r) for n, r in ((3, 0), (4, 0), (5, 1), (6, 1), (6, 2))]
    assert [item["online_winning"] for item in minimax] == [True, False, True, False, True]
    checks = [check_policy(5, 1), check_policy(8, 2)]
    print(json.dumps({"status": "all assertions passed", "minimax": minimax,
                      "constructive_policy": checks,
                      "limits": "finite evidence, not arbitrary-size proof; no imported candidate code"},
                     indent=2))


if __name__ == "__main__":
    main()
