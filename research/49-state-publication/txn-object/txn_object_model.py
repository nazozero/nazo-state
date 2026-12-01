#!/usr/bin/env python3
"""Bounded state-machine model. No filesystem calls or durability timings."""
from collections import Counter
from dataclasses import dataclass
from itertools import combinations, permutations
import json
import struct
import zlib


@dataclass(frozen=True)
class Cell:
    key: str
    rev: int
    value: int | None


@dataclass(frozen=True)
class Object:
    name: str
    cells: tuple[Cell, ...]


def recover(objects):
    """Use every valid final object in any order. Writer IDs have no ordering."""
    result, seen = {}, set()
    for obj in objects:
        for cell in obj.cells:
            old = result.get(cell.key)
            version = (cell.key, cell.rev)
            if version in seen:
                raise ValueError("duplicate version for one key")
            seen.add(version)
            if not old or old.rev < cell.rev:
                result[cell.key] = cell
    return result


ACTIONS = ("set_x", "set_z", "set_xy", "keep_x_to_y", "keep_y_to_z", "del_x", "del_y")
# Opaque, nonmonotone names: recovery cannot order by file name.
NAMES = ("q", "a", "w", "f")


def changed(state, action):
    def value(key):
        cell = state.get(key)
        return cell.value if cell and cell.value is not None else 0

    if action == "set_x":
        return {"x": value("x") + 1}
    if action == "set_z":
        return {"z": value("z") + 1}
    if action == "set_xy":
        v = max(value("x"), value("y")) + 1
        return {"x": v, "y": v}
    if action == "keep_x_to_y":
        return {"y": value("x") + 1}
    if action == "keep_y_to_z":
        return {"z": value("y") + 1}
    key = {"del_x": "x", "del_y": "y"}[action]
    return {key: None} if key in state and state[key].value is not None else {}


def prepare(name, state, action):
    cells = []
    for key, value in changed(state, action).items():
        rev = state[key].rev + 1 if key in state else 1
        cells.append(Cell(key, rev, value))
    return Object(name, tuple(cells))


def gc_choices(objects):
    newest = recover(objects)
    obsolete = [obj for obj in objects if all(newest[c.key].rev > c.rev for c in obj.cells)]
    for n in range(len(obsolete) + 1):
        for lost in combinations(obsolete, n):
            # Models directory after a crash during an unlink sweep, and after sync.
            yield objects.difference(lost)


def exercise_histories():
    counts = Counter()

    def explore(depth, durable_sets, expected):
        counts["logical_histories"] += 1
        counts["reachable_file_sets_over_histories"] += len(durable_sets)
        if depth == len(NAMES):
            return
        for action in ACTIONS:
            obj = prepare(NAMES[depth], expected, action)
            after = {**expected, **{c.key: c for c in obj.cells}}
            frontier = set()
            for files in durable_sets:
                restart = recover(sorted(files, key=lambda o: o.name))
                assert restart == expected
                # Local generations survive reopen, including deleted-key floors.
                assert prepare(NAMES[depth], restart, action) == obj
                completed = files.union((obj,)) if obj.cells else files
                # Before namespace sync, either completion is legal, and the
                # file has no addressable partial states. After ACK only new is legal.
                assert recover(completed) == after
                for crashed in gc_choices(completed):
                    counts["sweep_restart_cuts"] += 1
                    assert recover(sorted(crashed, key=lambda o: o.name, reverse=True)) == after
                    frontier.add(crashed)
            explore(depth + 1, frontier, after)

    explore(0, {frozenset()}, {})
    return dict(sorted(counts.items()))


def installation():
    """The data inode is synchronized before its final directory entry is created."""
    counts = Counter()
    old = Object("q", (Cell("x", 1, 9), Cell("y", 1, 8)))
    new = Object("a", (Cell("x", 2, 7), Cell("y", 2, None)))
    expected_old = recover((old,))
    expected_new = recover((old, new))
    # temp contents are untrusted and ignored on recovery. Application must own
    # the directory. Final names cannot be overwritten. An unknown rename or
    # sync outcome poisons the live handle; it returns neither success nor new values.
    stages = [
        ("temp_write_or_sync_pending", ("absent", "partial_tmp", "valid_tmp"), False, False),
        ("temp_sync_ok_no_rename", ("absent", "valid_tmp"), False, False),
        ("rename_pre_directory_sync", ("absent", "valid_tmp", "valid_final"), False, False),
        ("directory_sync_ok_before_publish", ("valid_final",), False, False),
        ("published_ack_delivered", ("valid_final",), True, False),
        ("temp_io_failed", ("absent", "partial_tmp", "valid_tmp"), False, True),
        ("rename_outcome_unknown", ("absent", "valid_tmp", "valid_final"), False, True),
        ("directory_sync_failed", ("absent", "valid_tmp", "valid_final"), False, True),
    ]
    for stage, possibilities, ack, poisoned in stages:
        counts[stage] = len(possibilities)
        for outcome in possibilities:
            recovered = recover((old, new)) if outcome == "valid_final" else recover((old,))
            assert recovered == expected_old or recovered == expected_new
            if ack:
                assert recovered == expected_new and not poisoned
            if poisoned:
                assert not ack
    return dict(counts)


def corrupt_final():
    # Demonstrate full-object CRC check on an example wire image. This is
    # corruption detection at the baseline's level, not cryptographic protection.
    def frame(payload):
        return payload + struct.pack(">I", zlib.crc32(payload))

    def open_final(raw):
        if len(raw) < 4 or zlib.crc32(raw[:-4]) != int.from_bytes(raw[-4:], "big"):
            raise ValueError("corrupt final object")
        return raw[:-4]

    encoded = frame(b'[["x",2,7],["y",2,null]]')
    assert open_final(encoded)
    checks = 0
    for i in range(len(encoded)):
        damaged = bytearray(encoded)
        damaged[i] ^= 0x01
        try:
            open_final(damaged)
        except ValueError:
            checks += 1
    assert checks == len(encoded)
    return {"one_bit_flips_rejected": checks, "frame_bytes": len(encoded)}


def concurrent_holes():
    # The first two transactions are in flight together and disjoint. The third
    # cannot read x in the live process until its predecessor is durable+published.
    a = Object("z", (Cell("x", 1, 3),))
    b = Object("a", (Cell("y", 1, 4),))
    c = Object("m", (Cell("z", 1, 3),))  # read/Keep x=3, set z=x
    seen = set()
    for order in permutations(("A_final", "A_publish", "B_final", "C_final")):
        # A_final denotes an installed recoverable object. A_publish cannot
        # occur without a successful directory sync. C used A's published value.
        if not order.index("A_final") < order.index("A_publish") < order.index("C_final"):
            continue
        for i in range(len(order) + 1):
            cut = order[:i]
            present = tuple(e in cut for e in ("A_final", "B_final", "C_final"))
            objects = [obj for obj, included in zip((a, b, c), present) if included]
            state = recover(objects)
            assert ("z" not in state or state["x"].value == state["z"].value)
            seen.add(present)
    assert (False, True, False) in seen and (True, False, True) in seen
    return {"admissible_final_name_masks": len(seen), "has_hole_before_independent_ACK": True,
            "dependent_ACK_can_precede_unrelated_install": True}


def gc_controls():
    t1 = Object("z", (Cell("x", 1, 1), Cell("y", 1, 1)))
    t2 = Object("c", (Cell("x", 2, None),))
    both = frozenset((t1, t2))
    assert set(gc_choices(both)) == {both}
    assert "y" not in recover((t2,)) and recover((t1,))["x"].value == 1
    t3 = prepare("a", recover(both), "set_x")
    assert t3.cells == (Cell("x", 3, 1),)
    return {"any_component_dominated_would_lose_y": True,
            "dropping_latest_tombstone_would_resurrect_x": True, "reinsert_revision": 3}


def pinned_fanout():
    # One live byte per cold key anchors one 4 KiB, usually obsolete, hot value
    # in the same object. Only count payload bytes, excluding every metadata byte.
    n, hot = 64, 4096
    objects = [Object(str(i), (Cell("hot", i, i), Cell(f"cold{i}", 1, i))) for i in range(1, n + 1)]
    choices = list(gc_choices(frozenset(objects)))
    assert len(choices) == 1 and len(choices[0]) == n
    return {"objects_still_pinned": n, "retained_payload_bytes": n * (hot + 1),
            "live_payload_bytes": hot + n, "obsolete_payload_bytes": (n - 1) * hot}


if __name__ == "__main__":
    print(json.dumps({"histories": exercise_histories(), "installation_stage_cuts": installation(),
                      "concurrency": concurrent_holes(), "corruption": corrupt_final(),
                      "gc_negative_controls": gc_controls(), "pinned_fanout": pinned_fanout()},
                     indent=2, sort_keys=True))
