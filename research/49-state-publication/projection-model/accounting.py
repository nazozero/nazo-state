#!/usr/bin/env python3
"""Exhaustive accounting for serial successful collection of immutable objects."""
from dataclasses import dataclass
import json
import struct


# Synthetic format: key ID, key-local revision, byte length (or tombstone
# sentinel), absolute expiry (zero means persistent). Each is a big-endian u32.
CELL_HEADER = struct.Struct(">IIII")


@dataclass(frozen=True)
class Cell:
    key: int
    revision: int
    payload: int | None
    expiry: int = 0

    @property
    def size(self):
        size_tag = 0xffffffff if self.payload is None else self.payload
        return len(CELL_HEADER.pack(self.key, self.revision, size_tag, self.expiry)) + (self.payload or 0)


@dataclass(frozen=True)
class World:
    objects: tuple = ()
    retired: frozenset = frozenset()
    superseded: frozenset = frozenset()
    copied: int = 0
    copied_payload: int = 0
    projections: int = 0
    removals: int = 0
    foreground_bytes: int = 0


def byte_size(cells):
    return sum(c.size for c in cells)


def latest(objects):
    winners = {}
    for obj in objects:
        for c in obj:
            if c.key not in winners or winners[c.key].revision < c.revision:
                winners[c.key] = c
    return winners


def write(world, changes):
    winners = latest(world.objects)
    cells = []
    superseded = set(world.superseded)
    for key, (payload, ttl) in changes.items():
        old = winners.get(key)
        if old:
            assert old not in superseded
            superseded.add(old)
        cells.append(Cell(key, old.revision + 1 if old else 1, payload, ttl))
    return World(world.objects + (tuple(cells),), world.retired, frozenset(superseded),
                 world.copied, world.copied_payload, world.projections, world.removals,
                 world.foreground_bytes + byte_size(cells))


def inspect(world, require_full_sweep):
    # Accounting ghost state (retired/superseded sets) is not an index proposed for production.
    cells = [c for obj in world.objects for c in obj]
    assert len(cells) == len(set(cells))
    winners = set(latest(world.objects).values())
    stale = set(cells) - winners
    assert not (world.retired & stale)
    assert stale | world.retired == world.superseded
    assert world.copied <= byte_size(world.retired) <= byte_size(world.superseded)
    assert byte_size(world.superseded) + byte_size(winners) == world.foreground_bytes
    assert world.foreground_bytes + world.copied <= 2 * world.foreground_bytes
    if require_full_sweep:
        assert byte_size(cells) <= 2 * byte_size(winners)
        for obj in world.objects:
            live = [c for c in obj if c in winners]
            dead = [c for c in obj if c not in winners]
            assert live and byte_size(dead) < byte_size(live)
    return {"retained_component_bytes": byte_size(cells), "winning_component_bytes": byte_size(winners),
            "cumulative_superseded_component_bytes": byte_size(world.superseded),
            "retired_component_bytes": byte_size(world.retired), "copied_component_bytes": world.copied,
            "copied_payload_bytes": world.copied_payload, "projections": world.projections,
            "fully_dead_unlinks": world.removals, "foreground_component_bytes": world.foreground_bytes}


def sweep(world):
    winners = set(latest(world.objects).values())
    objects = []
    retired = set(world.retired)
    copied, copied_payload = world.copied, world.copied_payload
    projections, removals = world.projections, world.removals
    for obj in world.objects:
        live = tuple(c for c in obj if c in winners)
        dead = tuple(c for c in obj if c not in winners)
        if byte_size(dead) < byte_size(live):
            objects.append(obj)
            continue
        assert dead and not retired.intersection(dead)
        retired.update(dead)
        if live:
            objects.append(live)
            copied += byte_size(live)
            copied_payload += sum(c.payload or 0 for c in live)
            projections += 1
        else:
            removals += 1
    return World(tuple(objects), frozenset(retired), world.superseded, copied, copied_payload,
                 projections, removals, world.foreground_bytes)


def dynamic_histories():
    # Object creation, tiny/large overwrites, retained tombstones, TTL-only
    # changes, and independent or overlapping single- and multi-key transactions.
    changes = (
        {0: (1, 0)}, {2: (64, 0)}, {0: (4096, 0), 1: (1, 0)},
        {0: (None, 0)}, {1: (None, 0), 2: (2, 99)}, {1: (1, 123)}
    )
    counts = {"prefix_schedule_visits": 0, "final_sweep_checks": 0, "fully_swept_midrun_checks": 0}

    def walk(world, depth):
        counts["prefix_schedule_visits"] += 1
        inspect(world, False)
        compact = sweep(world)
        inspect(compact, True)
        counts["final_sweep_checks"] += 1
        if depth == 4:
            return
        for change in changes:
            successor = write(world, change)
            compact_successor = sweep(successor)
            inspect(compact_successor, True)
            counts["fully_swept_midrun_checks"] += 1
            # Include arbitrary skip/sweep choices even when equivalent.
            walk(successor, depth + 1)
            walk(compact_successor, depth + 1)

    walk(World(), 0)
    counts["depth_four_action_schedules"] = 12 ** 4
    return counts


def wide():
    world = write(World(), {k: (1, 0) for k in range(64)})
    stages = []
    for i in range(63):
        before = world.projections
        world = sweep(write(world, {i: (1, 0)}))
        if world.projections > before:
            stages.append(i + 1)
    result = inspect(world, True)
    assert stages == [32, 48, 56, 60, 62, 63]
    assert result["copied_payload_bytes"] == 63
    assert world.copied == byte_size(world.superseded)
    return {"projection_at_overwrite": stages, **result}


def hot_cold():
    world = World()
    for i in range(64):
        world = write(world, {0: (4096, 0), i + 1: (1, 0)})
    before = inspect(world, False)
    compact = sweep(world)
    result = inspect(compact, True)
    assert result["projections"] == 63 and result["copied_payload_bytes"] == 63
    return {"pre_sweep_component_bytes": before["retained_component_bytes"], **result}


def limits():
    world = write(World(), {0: (4096, 0), 1: (4096, 0)})
    world = sweep(write(world, {0: (None, 0)}))
    inspect(world, True)
    assert world.copied == 4112
    # All application values can be absent while deletion floors remain.
    churn = World()
    for i in range(64):
        churn = sweep(write(churn, {i: (1, 0)}))
        churn = sweep(write(churn, {i: (None, 0)}))
    s = inspect(churn, True)
    assert all(c.payload is None for c in latest(churn.objects).values())
    return {"small_delete_new_component_bytes": CELL_HEADER.size,
            "projection_bytes_after_small_delete": world.copied,
            "no_live_values_64_retained_tombstones_bytes": s["retained_component_bytes"]}


if __name__ == "__main__":
    print(json.dumps({"cell_header_bytes": CELL_HEADER.size, "dynamic": dynamic_histories(),
                      "wide": wide(), "hot_cold": hot_cold(), "limits": limits()},
                     sort_keys=True, indent=2))
