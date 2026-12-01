#!/usr/bin/env python3
"""Finite crash-image checks for strict publication. See model_notes.md for fault assumptions."""
from dataclasses import dataclass
from itertools import permutations, product
import json
import struct
import zlib


BITS = (0, 1)
OLD = (0, 0)
NEW = (1, 1)
LEGAL = {OLD, NEW}


def publication():
    # x,y represent availability of complete fresh immutable pages at new addresses.
    # 'root' is a complete valid new selector. The old root and its pages are protected.
    def recover(x, y, root):
        if not root:
            return OLD
        if not (x and y):
            return "missing referenced page"
        return NEW

    images = list(product(BITS, repeat=3))
    unsafe = [i for i in images if recover(*i) not in LEGAL]
    naive_bad = [s for s in product(BITS, repeat=2) if s not in LEGAL]
    # Before data sync: root cannot be issued. Before root sync returns: data
    # are durable; either selector may be visible after crash. After ACK: new root.
    stages = {
        "data_sync_pending": [(x, y, 0) for x, y in product(BITS, repeat=2)],
        "root_sync_pending": [(1, 1, r) for r in BITS],
        "acknowledged": [(1, 1, 1)],
    }
    for stage, cases in stages.items():
        allowed = {NEW} if stage == "acknowledged" else LEGAL
        assert all(recover(*i) in allowed for i in cases)
    assert len(naive_bad) == 2 and len(unsafe) == 3
    return {
        "independent_latest": {"cuts": 4, "partial_state": len(naive_bad), "example_xy": naive_bad[0]},
        "root_without_data_order": {"cuts": len(images), "invalid": len(unsafe), "example_x_y_root": unsafe[0]},
        "ordered_shadow": {"stage_cuts": {s: len(c) for s, c in stages.items()}, "violations": 0},
    }


def dependency():
    # T1 writes x=1. T2's FnOnce reads x=1, Keeps x, writes y=1. C writes
    # disjoint z=1. Bits denote recovered effects. All initially zero.
    def legal(case):
        a, b, _ = case
        return not b or a

    def enumerate_cuts(wait_for_A):
        events = ("durable_A", "publish_A", "read_A_in_B", "durable_B", "ack_B", "durable_C")
        edges = [("publish_A", "read_A_in_B"), ("read_A_in_B", "durable_B"),
                 ("durable_B", "ack_B")]
        if wait_for_A:
            edges.append(("durable_A", "publish_A"))
        all_cuts, acknowledged = set(), set()
        witnesses = {}
        for order in permutations(events):
            pos = {event: i for i, event in enumerate(order)}
            if any(pos[a] >= pos[b] for a, b in edges):
                continue
            for i in range(len(order) + 1):
                prefix = order[:i]
                image = tuple(int(event in prefix) for event in ("durable_A", "durable_B", "durable_C"))
                all_cuts.add(image)
                if "ack_B" in prefix:
                    acknowledged.add(image)
                    witnesses.setdefault(image, prefix)
        return all_cuts, acknowledged, witnesses

    _, loose_ack, witnesses = enumerate_cuts(False)
    ready, safe_ack, _ = enumerate_cuts(True)
    wrong = sorted(case for case in loose_ack if not legal(case))
    assert len(wrong) == 2 and all(legal(case) for case in ready)
    assert {case[2] for case in safe_ack} == set(BITS)
    return {
        "premature_publish_after_T2_ACK": {"unique_images": len(loose_ack), "illegal": len(wrong),
                                           "example_T1_T2_C": wrong[0], "event_prefix": witnesses[wrong[0]]},
        "enforced_dependency": {"unique_images": len(ready), "unique_images_after_T2_ACK": len(safe_ack),
                                "illegal": 0},
    }


@dataclass(frozen=True)
class Record:
    tx: int
    key: str
    members: tuple[str, ...]
    value: int | None  # None is a committed deletion.


def read_versions(slots, accepted):
    state = {"x": 0, "y": 0}
    for key, records in slots.items():
        eligible = [r for r in records if r.tx in accepted]
        if eligible:
            state[key] = max(eligible, key=lambda r: r.tx).value
    return state


def history(actions):
    keys = ("x", "y")
    slots = {key: [Record(1, key, keys, 1)] for key in keys}
    expected = {"x": 1, "y": 1}
    # Abstract durable certificates: the full record-set was durable BEFORE
    # this witness. These are explicit additional information and maintenance.
    witnesses = {1}
    for tx, (key, op) in enumerate(actions, start=2):
        value = tx if op == "put" else None
        slots[key].append(Record(tx, key, (key,), value))
        slots[key] = slots[key][-2:]
        expected[key] = value
        witnesses.add(tx)
        # Only fully ACKed histories here. Latest tombstones also pin a witness.
        needed = {records[-1].tx for records in slots.values()}
        witnesses.intersection_update(needed)

    all_records = [r for records in slots.values() for r in records]
    complete = {r.tx for r in all_records if all(
        any(peer.tx == r.tx for peer in slots[key]) for key in r.members
    )}
    assert read_versions(slots, witnesses) == expected
    return read_versions(slots, complete) == expected


def supersession():
    # Post-ACK only: first atomic pair, then up to three ACKed single-key puts/deletes.
    actions = list(product(("x", "y"), ("put", "delete")))
    counts = []
    for n in range(4):
        runs = list(product(actions, repeat=n))
        counts.append({"successors": n, "histories": len(runs),
                       "lost_ACKed_state_with_live_members_only": sum(not history(h) for h in runs)})
    witness = (("x", "put"), ("x", "put"))
    assert not history(witness)
    return {
        "two_slots_per_key": counts,
        "protected_certificate_oracle_violations": 0,
        "counterexample": "TX1 x=y=1 ACK; TX2 x=2 ACK; TX3 x=3 ACK. TX1 no longer verifiable for y. Expected y=1, recovered 0.",
    }


def reclaim_mapped_page():
    # A pre-existing readonly borrow may reference the retired page after publish.
    # "root_new" means the old page is no longer needed by any admissible recovery root.
    events = ("root_new", "reader_done", "reuse_old")
    counts = {}
    for label, gates in {"no_gates": (), "root_only": ("root_new",),
                         "root_and_reader": ("root_new", "reader_done")}.items():
        images = set()
        for order in permutations(events):
            if any(order.index(gate) > order.index("reuse_old") for gate in gates):
                continue
            for end in range(len(order) + 1):
                images.add(tuple(int(event in order[:end]) for event in events))
        crashes = sum(reused and not root for root, done, reused in images)
        invalid_borrows = sum(reused and not done for root, done, reused in images)
        counts[label] = {"unique_images": len(images), "old_recovery_root_points_at_reused_page": crashes,
                         "outstanding_borrow_points_at_reused_page": invalid_borrows}
    assert counts["root_only"]["outstanding_borrow_points_at_reused_page"] == 1
    assert counts["root_and_reader"]["outstanding_borrow_points_at_reused_page"] == 0
    assert counts["root_and_reader"]["old_recovery_root_points_at_reused_page"] == 0
    return counts


def checksum_ambiguity():
    # Three copies below are conceptual histories, not filesystem operations.
    def encode(generation, value):
        body = struct.pack(">II", generation, value)
        return body + struct.pack(">I", zlib.crc32(body))

    def valid(record):
        return zlib.crc32(record[:-4]) == int.from_bytes(record[-4:], "big")

    current_old = encode(1, 1)
    inactive = encode(0, 0)
    complete_new = encode(2, 2)
    # Cut before one stale byte in the inactive slot reaches its new value.
    stale_position = 7
    partial = bytearray(complete_new)
    partial[stale_position] = inactive[stale_position]
    after_unacked_tear = (current_old, bytes(partial))
    # Same one byte lost/altered after an ACK in a different history.
    damaged = bytearray(complete_new)
    damaged[stale_position] = inactive[stale_position]
    after_acked_damage = (current_old, bytes(damaged))
    assert valid(current_old) and valid(complete_new) and not valid(partial)
    assert after_unacked_tear == after_acked_damage
    return {"histories": 2, "distinct_images": 1, "bad_candidate_crc_detected": True,
            "pending_tear_can_recover_old": True, "returning_old_after_acked_damage_satisfies_contract": False}


if __name__ == "__main__":
    print(json.dumps({"publication": publication(), "read_dependency": dependency(),
                      "supersession": supersession(), "mapped_reuse": reclaim_mapped_page(),
                      "checksum_ambiguity": checksum_ambiguity()},
                     indent=2, sort_keys=True))
