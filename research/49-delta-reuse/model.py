"""Bounded model of local ranks, one-frame decisions, and whole-lane/suffix retirement.

The byte format here is deliberately tiny and independent of the syscall prototype.
It represents complete and incomplete appends on stable, independently named files.
Run with python3 model.py, without -O (assertions are part of the verifier).
"""

import argparse
import json
import struct
import zlib
from collections import Counter
from functools import lru_cache


A, B, C = range(3)
DELETED = 0
ABSENT = (0, DELETED)
INITIAL = (ABSENT,) * 3
OPS = (
    ((A, 1),),
    ((B, 2),),
    ((A, DELETED),),
    ((A, 3), (B, 4)),
    ((B, DELETED), (C, 5)),
)
HEADER = struct.Struct(">BBI")
CRC = struct.Struct(">I")
MAGIC = 0xCA


class InvalidImage(ValueError):
    pass


def frame(rank, updates):
    body = bytes([rank] + [byte for pair in updates for byte in pair])
    prefix = bytes([MAGIC, len(body)])
    return prefix + CRC.pack(zlib.crc32(prefix)) + body + CRC.pack(zlib.crc32(body))


@lru_cache(maxsize=32768)
def scan(data):
    """Return whole records and offset of the last full, verified record."""
    records = []
    cursor = 0
    while len(data) - cursor >= HEADER.size:
        start = cursor + HEADER.size
        tag, size, header_crc = HEADER.unpack_from(data, cursor)
        if (tag != MAGIC or size not in (3, 5, 7)
                or header_crc != zlib.crc32(data[cursor:cursor + 2])):
            raise InvalidImage("complete bad header")
        end = start + size
        if len(data) < end + CRC.size:
            break
        body = data[start:end]
        if CRC.unpack_from(data, end)[0] != zlib.crc32(body):
            raise InvalidImage("complete bad body")
        rank = body[0]
        updates = tuple(zip(body[1::2], body[2::2]))
        keys = tuple(key for key, _ in updates)
        if not rank or any(key not in range(3) for key in keys) or len(keys) != len(set(keys)):
            raise InvalidImage("invalid members or rank")
        records.append((rank, updates))
        cursor = end + CRC.size
    return tuple(records), cursor


def recover(lanes):
    # This independent oracle deliberately rejects *all* retained equal-key/rank
    # pairs. The Rust scanner checks ties against its current winning rank; its
    # corruption detector need not flag two old ties already hidden by a winner.
    state = list(INITIAL)
    owners = [-1] * len(state)
    versions = set()
    for lane, data in enumerate(lanes):
        for rank, updates in scan(data)[0]:
            for key, value in updates:
                if (key, rank) in versions:
                    raise InvalidImage("equal key and rank in distinct records")
                versions.add((key, rank))
                if rank > state[key][0]:
                    state[key] = rank, value
                    owners[key] = lane
    return tuple(state), tuple(owners)


def replace(lanes, i, contents):
    return lanes[:i] + (contents,) + lanes[i + 1:]


def transition(state, updates):
    rank = 1 + max(state[key][0] for key, _ in updates)
    result = list(state)
    for key, value in updates:
        result[key] = rank, value
    return tuple(result), frame(rank, updates)


def remember(states, lanes, expected):
    # Distinct paths with identical opaque bytes must admit one oracle state.
    if lanes in states:
        assert states[lanes] == expected
    states[lanes] = expected


@lru_cache(maxsize=8192)
def boundaries(data):
    offsets = [0]
    for rank, updates in scan(data)[0]:
        offsets.append(offsets[-1] + len(frame(rank, updates)))
    assert offsets[-1] == len(data)
    return tuple(offsets)


def suffix_lives(data, mark, state):
    # Mirrors maintenance's member-by-member rank comparison under no contention.
    # A tombstone with equal rank is as live as a present value.
    live = []
    for rank, members in scan(data[mark:])[0]:
        for key, value in members:
            assert state[key][0] >= rank
            if state[key][0] == rank:
                live.append((key, value))
    return live


def check_marks(states):
    counts = Counter()
    for lanes, expected in states.items():
        _, owners = recover(lanes)
        for lane, data in enumerate(lanes):
            for mark in boundaries(data):
                counts["candidate_marks"] += 1
                if mark == len(data):
                    counts["at_eof_noop"] += 1
                    continue
                live = suffix_lives(data, mark, expected)
                after = recover(replace(lanes, lane, data[:mark]))
                # Independent check: compare full recovery before/after deletion
                # with the eligibility decision made by parsing only the suffix.
                assert (not live) == (after == (expected, owners))
                if live:
                    counts["blocked_nonempty_suffixes"] += 1
                    if len(live) == 1 and live[0][1] == DELETED:
                        counts["blocked_sole_live_tombstone"] += 1
                    continue
                counts["eligible_nonempty_suffixes"] += 1
                if mark and lane in owners:
                    counts["eligible_while_lane_still_owns_prefix"] += 1
                for length in range(mark, len(data) + 1):
                    image = replace(lanes, lane, data[:length])
                    assert recover(image) == (expected, owners)
                    counts["eligible_prefix_cuts_including_both_ends"] += 1
    assert counts["candidate_marks"] == sum(counts[name] for name in (
        "at_eof_noop", "blocked_nonempty_suffixes", "eligible_nonempty_suffixes"))
    return {"distinct_final_depth_images": len(states), **counts}


def explore(lane_count, depth):
    states = {(b"",) * lane_count: INITIAL}
    seen = set(states)
    counts = Counter()
    layers = [1]
    for _ in range(depth):
        next_states = {}
        for lanes, expected in states.items():
            actual, owners = recover(lanes)
            assert actual == expected
            for lane, data in enumerate(lanes):
                for updates in OPS:
                    successor, encoded = transition(expected, updates)
                    counts["append_transitions"] += 1
                    for length in range(len(encoded) + 1):
                        image = replace(lanes, lane, data + encoded[:length])
                        got, _ = recover(image)
                        if length < len(encoded):
                            assert got == expected and scan(image[lane])[1] == len(data)
                            counts["incomplete_append_cuts"] += 1
                        else:
                            assert got == successor
                            counts["complete_append_cuts"] += 1
                            remember(next_states, image, successor)
                if not data or lane in owners:
                    continue
                # The worst prefix can retain older versions or a partial obsolete
                # frame. Other sealed owners must still dominate every member.
                for length in range(len(data) + 1):
                    image = replace(lanes, lane, data[:length])
                    assert recover(image)[0] == expected
                    counts["obsolete_lane_prefix_cuts"] += 1
                counts["whole_lane_retirements"] += 1
                # Only the sealed, fully empty state is eligible for new appends.
                remember(next_states, replace(lanes, lane, b""), expected)
        states = next_states
        seen.update(states)
        layers.append(len(states))
    assert counts["whole_lane_retirements"]
    return {"lanes": lane_count, "depth": depth, "distinct_durable_images": len(seen),
            "distinct_images_at_each_depth": layers, **counts,
            "quiescent_suffix_marks_final_depth_only": check_marks(states)}


def rejected(lanes, reason):
    try:
        recover(lanes)
    except InvalidImage as err:
        assert str(err) == reason
        return
    raise AssertionError("unexpected successful recovery")


def controls():
    a1 = frame(1, ((A, 1),))
    a2 = frame(2, ((A, 2),))
    b1 = frame(1, ((B, 7),))
    c1 = frame(1, ((C, 9),))
    two = frame(1, ((A, 1), (B, 2)))

    # Receipt issued while lane 0 was obsolete. A later append makes it live.
    obsolete = (a1, a2)
    assert 0 not in recover(obsolete)[1]
    reused = (a1 + b1, a2)
    assert 0 in recover(reused)[1]
    assert recover((b"", a2))[0][B] != recover(reused)[0][B]

    # The count of latest keys on the marked lane stays at one, but who owns
    # that one key changes. Truncating only by a saved owner count would lose B.
    marked = (a1, b"")
    mark = len(a1)
    assert recover(marked)[1].count(0) == recover(reused)[1].count(0) == 1
    assert suffix_lives(reused[0], mark, recover(reused)[0]) == [(B, 7)]
    assert recover(replace(reused, 0, reused[0][:mark]))[0][B] == ABSENT

    # A cold prefix survives, but its only suffix member is the live deletion
    # that protects against the original A on another lane.
    sole_tomb = (a1, b1 + frame(2, ((A, DELETED),)))
    assert suffix_lives(sole_tomb[1], len(b1), recover(sole_tomb)[0]) == [(A, DELETED)]
    assert recover(replace(sole_tomb, 1, b1))[0][A] == (1, 1)

    # The still-live tombstone dominates an older value on another lane.
    deleted = (a1, frame(2, ((A, DELETED),)))
    assert recover(deleted)[0][A] == (2, DELETED)
    assert recover((a1, b""))[0][A] == (1, 1)

    # Complete valid history after losing A's latest witness and an unrelated
    # history that wrote C directly have the same bytes, including lengths.
    dependent = (a1 + a2, c1)  # callback reads A=2 and produces C=9
    only_a_rolled_back = replace(dependent, 0, a1)
    direct = (a1, frame(1, ((C, 9),)))
    assert only_a_rolled_back == direct
    assert recover(dependent)[0] != recover(only_a_rolled_back)[0]

    # SIGKILL leaves A visible in page cache. Adopting it without a barrier
    # lets a durable dependent C survive subsequent loss of unsealed A.
    prior = (a1, b"")
    cached = (a1 + a2, b"")
    visible = recover(cached)[0]
    assert visible[A] == (2, 2)
    after_bad_reopen = (prior[0], c1)
    assert after_bad_reopen == direct
    assert recover(after_bad_reopen)[0][A] != visible[A]

    bad = two[:-1] + bytes([two[-1] ^ 1])
    rejected((bad,), "complete bad body")
    assert recover((bad[:-1],))[0] == INITIAL
    bad_size = bytes([two[0], two[1] + 2]) + two[2:]
    rejected((bad_size,), "complete bad header")
    rejected((a1, a1), "equal key and rank in distinct records")
    rejected((a1, frame(1, ((A, DELETED),))), "equal key and rank in distinct records")

    # Beginning a new write before an obsolete range has durably reached EOF=0
    # permits a new prefix attaching to an old suffix with a bogus complete CRC.
    # This demonstrates a fail-closed availability cost in the mixed-byte model.
    mixed = b1[:HEADER.size + 2] + a1[HEADER.size + 2:]
    rejected((mixed, a2), "complete bad body")
    assert recover((b1[:HEADER.size + 2], a2))[0] == recover(obsolete)[0]

    # Two disjoint in-flight appends in different lanes may leave independent
    # prefixes. Four combinations of old/new are allowed; no partial member.
    disjoint_cuts = 0
    for i in range(len(two) + 1):
        for j in range(len(c1) + 1):
            state, _ = recover((two[:i], c1[:j]))
            expected = ((1, 1), (1, 2)) if i == len(two) else (ABSENT, ABSENT)
            assert state[:2] == expected
            assert state[C] == ((1, 9) if j == len(c1) else ABSENT)
            disjoint_cuts += 1
    return {"stale_receipt_loses_new_owner": True, "lost_tombstone_resurrects_key": True,
            "equal_lane_owner_count_at_mark_and_trim_still_loses_live_suffix": True,
            "sole_live_suffix_tombstone_blocks_trim_to_nonempty_prefix": True,
            "valid_rollback_vs_direct_history_identical": True,
            "adopted_dirty_tail_dependency_lost_without_seal": True,
            "bad_full_crc_vs_short_eof": True, "corrupt_complete_size_rejected": True,
            "equal_rank_even_identical_copy_rejected": True,
            "unsealed_reset_mixed_bytes_rejected": True,
            "independent_inflight_prefix_pairs": disjoint_cuts}


def main():
    if not __debug__:
        raise RuntimeError("run without -O")
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--depth", type=int, default=4, choices=(3, 4))
    args = parser.parse_args()
    result = {"model": "three keys; five finite operations; true EOF; one writer per lane",
              "tie_scope": "oracle rejects all duplicate key/rank pairs, including obsolete ones; Rust rejects ties at the final maximum for a key",
              "limits": "bounded abstract image exploration; no physical crash or performance claim",
              "exploration": [explore(n, args.depth) for n in (2, 3)],
              "controls": controls()}
    print(json.dumps(result, indent=2, sort_keys=True))


if __name__ == "__main__":
    main()
