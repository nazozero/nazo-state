#!/usr/bin/env python3
"""Bounded shadow-object survivor-projection model. Standard library only."""
from collections import Counter
from dataclasses import dataclass
import json


@dataclass(frozen=True)
class Cell:
    key: str
    rev: int
    value: int | None
    ttl: int | None = None  # absolute deadline; None is persistent


@dataclass(frozen=True)
class Obj:
    # Canonical abstract identity = original object's opaque identity + exact kept cells.
    origin: str
    cells: tuple[Cell, ...]


def recovered(files):
    versions, winners = {}, {}
    for obj in files:
        for c in obj.cells:
            k = (c.key, c.rev)
            if k in versions and versions[k] != c:
                raise ValueError("divergent copies at the same revision")
            versions[k] = c
            if c.key not in winners or c.rev > winners[c.key].rev:
                winners[c.key] = c
    return winners


def make(origin, truth, changes):
    return Obj(origin, tuple(Cell(k, truth[k].rev + 1 if k in truth else 1, val, ttl)
                             for k, (val, ttl) in sorted(changes.items())))


OPS = ("set_x", "set_z", "set_xy", "keep_x_to_y", "del_x", "del_y", "ttl_x")


def after(origin, before, action):
    def number(k):
        c = before.get(k)
        return 0 if c is None or c.value is None else c.value

    def absolute_ttl(k):
        return before[k].ttl if k in before else None

    if action == "set_xy":
        new = max(number("x"), number("y")) + 1
        changes = {"x": (new, None), "y": (new, None)}
    elif action == "keep_x_to_y":
        changes = {"y": (number("x") + 1, absolute_ttl("y"))}
    elif action == "ttl_x":
        changes = {"x": (number("x"), 100 + before["x"].rev)} if "x" in before and before["x"].value is not None else {}
    else:
        kind, k = action.split("_")
        if kind == "del":
            changes = {k: (None, None)} if k in before and before[k].value is not None else {}
        else:
            changes = {k: (number(k) + 1, None)}
    obj = make(origin, before, changes)
    return obj, {**before, **{c.key: c for c in obj.cells}}


def candidates(files, known_durable):
    for obj in files:
        live = tuple(c for c in obj.cells if c.rev == known_durable[c.key].rev)
        if len(live) != len(obj.cells):
            yield obj, Obj(obj.origin, live) if live else None


def crash_images(files, source, projection):
    # All input names used as domination witnesses are established durable.
    # A not-yet-synced install can only create an extra equivalent copy.
    if projection is None:
        return {"before_unlink": files, "after_unlink": files - {source}}
    overlap = files | {projection}
    return {"before_install": files, "both_names": overlap, "old_removed": overlap - {source}}


def assert_state(files, truth):
    ordered = sorted(files, key=lambda o: (o.origin, tuple(c.key for c in o.cells)))
    assert recovered(ordered) == truth
    assert recovered(reversed(ordered)) == truth


def histories():
    counts = Counter()
    seed = make("seed", {}, {k: (1, None) for k in "xyz"})
    initial = {c.key: c for c in seed.cells}

    def visit(depth, frontier, truth):
        counts["logical_histories"] += 1
        counts["reachable_file_sets_counted_per_history"] += len(frontier)
        for files in frontier:
            assert_state(files, truth)
        if depth == 3:
            return
        for op in OPS:
            added, wanted = after(f"op{depth}", truth, op)
            next_frontier = set()
            for files in frontier:
                durable = files | ({added} if added.cells else set())
                next_frontier.add(durable)
                for source, dest in candidates(durable, wanted):
                    for image in crash_images(durable, source, dest).values():
                        counts["reclamation_cuts"] += 1
                        assert_state(image, wanted)
                        next_frontier.add(image)
                    # The durable snapshot is deliberately not refreshed after
                    # a successor is installed, so we also test stale decisions.
                    if dest is not None:
                        for later in OPS:
                            extra, expected = after("racing-writer", wanted, later)
                            raced = durable | ({extra} if extra.cells else set())
                            for image in crash_images(raced, source, dest).values():
                                counts["projection_with_successor_cuts"] += 1
                                assert_state(image, expected)
            visit(depth + 1, next_frontier, wanted)

    visit(0, {frozenset((seed,))}, initial)
    return dict(sorted(counts.items()))


def controls():
    old = Obj("old", (Cell("q", 1, 9), Cell("x", 1, 9)))
    src = Obj("src", (Cell("x", 2, None), Cell("y", 1, 5, 1234)))
    latest = Obj("latest", (Cell("y", 2, 6, 4321),))
    files = frozenset((old, src, latest))
    expected = recovered(files)
    dest = Obj("src", (Cell("x", 2, None),))
    assert (src, dest) in candidates(files, expected)
    assert_state((files | {dest}) - {src}, expected)
    # Both reversing the install/unlink durability order and discarding a
    # tombstone leave x=9 in the concrete image with no durable replacement.
    wrong = recovered(files - {src})
    assert wrong["x"].value == 9 and expected["x"].value is None
    overlap = files
    for _ in range(32):
        overlap = crash_images(overlap, src, dest)["both_names"]
    assert len(overlap) == len(files) + 1
    divergent = [Cell("y", 1, 5, 999), Cell("y", 1, 17, 1234), Cell("x", 2, 0)]
    for cell in divergent:
        # y:1 is superseded by y:2, but divergent complete copies still fail closed.
        conflict = Obj("bad", (cell,))
        try:
            recovered(files | {conflict})
        except ValueError:
            pass
        else:
            raise AssertionError("inconsistent copies accepted")
    # For a live value (not just a tombstone) premature unlink loses it entirely.
    a = Obj("a", (Cell("x", 1, 1), Cell("y", 1, 4)))
    b = Obj("b", (Cell("x", 2, 8),))
    assert "y" not in recovered((b,)) and recovered((a, b))["y"].value == 4
    # Unsafe concurrent dedup: each equal file regards the other as its sole
    # witness, and both unlinks persist. A current revision disappears.
    logical_copy = Obj("a", (Cell("y", 1, 4),))
    duplicates = frozenset((a, b, logical_copy))
    assert_state(duplicates, recovered((a, b)))
    assert "y" not in recovered(duplicates - {a, logical_copy})
    return {"reverse_order_loses_live_value": True, "missing_tombstone_resurrects_x": 9,
            "divergent_same_revision_copies_rejected": len(divergent),
            "canonical_destination_retry_count": 32, "extra_names_after_retries": 1,
            "mutual_equal_copy_unlinks_can_destroy_only_winner": True}


def payload_controls():
    n, hot = 64, 4096
    files = frozenset(Obj(str(i), (Cell(f"cold{i}", 1, 1), Cell("hot", i, i)))
                      for i in range(1, n + 1))
    before = files
    winners = recovered(files)
    copied = 0
    for source, dest in list(candidates(files, winners)):
        assert dest and all(c.key != "hot" for c in dest.cells)
        copied += len(dest.cells)
        files = crash_images(files, source, dest)["old_removed"]
    assert_state(files, winners)

    def payload(objects):
        return sum(hot if c.key == "hot" else 1 for obj in objects for c in obj.cells)

    assert payload(files) == n + hot
    # Rewrite a shrinking immutable original after each overwrite, using the
    # exact same selector as above. All modeled cells here have a one-byte value.
    wide = Obj("wide", tuple(Cell(f"k{i:02}", 1, 1) for i in range(n)))
    mixed = frozenset((wide,))
    eager_copied = 0
    for i in range(n - 1):
        k = f"k{i:02}"
        mixed |= {Obj("next" + k, (Cell(k, 2, 2),))}
        for source, dest in list(candidates(mixed, recovered(mixed))):
            assert dest
            eager_copied += len(dest.cells)
            mixed = crash_images(mixed, source, dest)["old_removed"]
    assert eager_copied == n * (n - 1) // 2
    return {"hot_cold_retained_before": payload(before), "hot_cold_retained_after": payload(files),
            "hot_cold_payload_bytes_copied": copied, "wide_eager_reprojection_payload_bytes": eager_copied,
            "wide_original_payload_bytes": n, "wide_successor_payload_bytes": n - 1}


if __name__ == "__main__":
    print(json.dumps({"histories": histories(), "counterexamples": controls(),
                      "payload_accounting": payload_controls()}, indent=2, sort_keys=True))
