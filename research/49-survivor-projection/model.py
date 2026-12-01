#!/usr/bin/env python3
"""Finite directory-crash model. No device or filesystem performance claims.

Each lane is a sequence of complete atomic frames. All foreground operations are
quiescent during cleaning. An already synced inode is selected with an atomic
rename. Before one successful directory fsync, per-name old/new choices may
persist independently. Recovery validates every selected file, seals the
chosen namespace and adopted data, and only then admits a write or another
clean. A later crash cannot undo that seal under the ordinary crash contract.
"""
import itertools
import json
import struct
import zlib
from collections import Counter
from functools import lru_cache

# Zero is an explicit deletion. Three is a value with absolute expiry at t=2.
DELETE, VALUE_A, VALUE_B, EXPIRING = range(4)
OPS = (
    ((0, VALUE_A),), ((0, VALUE_B),), ((0, DELETE),), ((0, EXPIRING),),
    ((1, VALUE_A),), ((1, DELETE),), ((0, VALUE_B), (1, VALUE_A)),
    ((0, DELETE), (1, EXPIRING)), ((0, EXPIRING), (1, DELETE)),
)


@lru_cache(maxsize=16384)
def inspect(image):
    """Return per-key (generation, lane, kind) winners and value-source masks."""
    winners = [None, None]
    duplicate = [False, False]
    value_lanes = [0, 0]
    for lane, frames in enumerate(image):
        for generation, members in frames:
            assert generation > 0 and members
            for key, kind in members:
                if kind != DELETE:
                    value_lanes[key] |= 1 << lane
                old = winners[key]
                if old is None or generation > old[0]:
                    winners[key] = (generation, lane, kind)
                    duplicate[key] = False
                elif generation == old[0]:
                    duplicate[key] = True
    if any(duplicate):
        raise ValueError("ambiguous maximum generation")
    return tuple(winners), tuple(value_lanes)


def append(image, lane, changes):
    winners, _ = inspect(image)
    generation = 1 + max((winners[k][0] if winners[k] else 0) for k, _ in changes)
    updated = image[lane] + ((generation, changes),)
    return image[:lane] + (updated,) + image[lane + 1:]


def value_at(winner, clock):
    if winner is None or winner[2] == DELETE:
        return None
    kind = winner[2]
    if kind == EXPIRING and clock >= 2:
        return None
    return kind


@lru_cache(maxsize=16384)
def visible(image):
    winners, _ = inspect(image)
    # Four readings straddle expiry, including a wall-clock rollback.
    return tuple(tuple(value_at(entry, clock) for entry in winners) for clock in (0, 2, 5, 1))


@lru_cache(maxsize=16384)
def candidates(image):
    winners, value_lanes = inspect(image)
    phase_one = [[] for _ in image]
    phase_two = [[] for _ in image]
    for key, winner in enumerate(winners):
        if winner is None:
            continue
        generation, lane, kind = winner
        frame = (generation, ((key, kind),))
        if kind != DELETE:
            phase_one[lane].append(frame)
            phase_two[lane].append(frame)
        elif value_lanes[key] & ~(1 << lane):
            phase_one[lane].append(frame)
    return tuple(map(tuple, phase_one)), tuple(map(tuple, phase_two))


def crash_images(old, new):
    # Identical old/new lanes have only one semantic choice.
    choices = [(a,) if a == b else (a, b) for a, b in zip(old, new)]
    return itertools.product(*choices)


@lru_cache(maxsize=16384)
def cleaning_crashes(image):
    phase_one, phase_two = candidates(image)
    return frozenset(crash_images(image, phase_one)), frozenset(crash_images(phase_one, phase_two))


def next_visible(reference, changes):
    times = (0, 2, 5, 1)
    return tuple(tuple(value_at((1, 0, dict(changes)[k]), clock) if k in dict(changes)
                       else current[k] for k in (0, 1))
                 for clock, current in zip(times, reference))


def check_history(image, counts, validated):
    reference = visible(image)
    one, two = cleaning_crashes(image)
    counts["first_pass_images"] += len(one)
    counts["second_pass_images"] += len(two)
    for recovered in one | two:
        assert visible(recovered) == reference
        # seal(recovered) fixes these chosen inodes. Only this image, never
        # the retired alternatives, is the input to any post-reopen operation.
        if recovered in validated:
            continue
        validated.add(recovered)
        after_one, after_two = cleaning_crashes(recovered)
        for again in after_one | after_two:
            counts["reopen_seal_clean_crash_images"] += 1
            assert visible(again) == reference
        # A newly inserted value may restart its internal rank after complete
        # deletion. Check new writes including readmitted finite transactions.
        for changes in OPS:
            expected = next_visible(reference, changes)
            for lane in range(len(image)):
                counts["post_seal_foreground_transitions"] += 1
                assert visible(append(recovered, lane, changes)) == expected
    final = candidates(image)[1]
    assert all(kind != DELETE for frames in final for _, members in frames for _, kind in members)


def enumerate_histories(lanes, depth):
    image = ((),) * lanes
    frontier, visited, validated = {image}, {image}, set()
    counts = Counter()
    for level in range(depth + 1):
        for current in frontier:
            check_history(current, counts, validated)
        if level < depth:
            frontier = {append(i, lane, op) for i in frontier for lane in range(lanes)
                        for op in OPS} - visited
            visited.update(frontier)
    return {"lanes": lanes, "depth": depth, "separate_sealed_images": len(validated),
            "legal_distinct_histories_as_images": len(visited), **dict(sorted(counts.items()))}


def controls():
    empty = ((), ())
    with_value = append(empty, 0, ((0, VALUE_A),))
    deleted = append(with_value, 1, ((0, DELETE),))
    intermediate, final = candidates(deleted)
    # Without the barrier before dropping the last deletion, a stale value
    # and the empty replacement of the tombstone owner may survive together.
    unsafe = (deleted[0], final[1])
    assert unsafe not in cleaning_crashes(deleted)[0] | cleaning_crashes(deleted)[1]
    assert visible(unsafe) != visible(deleted)
    assert intermediate[1] and not final[1]
    # Observe the first pass after SIGKILL but omit recovery seal; the same
    # unsafe pair is possible if pass two starts while old value name is mutable.
    assert unsafe in set(crash_images(deleted, final))
    # Arbitrary loss of the sole ACKed current witness (outside crash contract)
    # yields exact file equality with the never-deleted history.
    arbitrary_rollback = (deleted[0], with_value[1])
    assert arbitrary_rollback == with_value and visible(arbitrary_rollback) != visible(deleted)
    # After the first barrier the deletion can be safely represented either
    # way until foreground writes resume. Omitting the second seal AND resetting
    # the key generation can hide a later ACK on the other lane.
    reinserted = append(final, 0, ((0, VALUE_B),))
    stale_tombstone = (reinserted[0], intermediate[1])
    assert visible(reinserted) != visible(stale_tombstone)
    assert inspect(stale_tombstone)[0][0][2] == DELETE
    # A second cleanup may instead be deferred to another ordinary sealed
    # maintenance window. Each pass can use phase one only.
    assert candidates(intermediate)[0] == final
    # Copies within one generation in different lanes must be refused.
    try:
        inspect((with_value[0], with_value[0]))
    except ValueError:
        pass
    else:
        raise AssertionError("duplicated maximum accepted")
    return {"no_interpass_barrier_resurrects": True, "unsealed_adoption_reuses_counterexample": True,
            "legal_old_witness_rollback_is_byte_identical_under_encoding": True,
            "unsealed_tombstone_rollback_hides_later_ack_after_rank_reset": True,
            "deferred_next_sealed_pass_retires_crossover_tombstone": True,
            "duplicate_max_refused": True}


def wire_lane(data):
    """27456852-shaped one-member frame, used only for strict-tail controls."""
    body = struct.pack("<QQI", 1, 0, len(data)) + data
    length = struct.pack("<I", len(body))
    return length + struct.pack("<II", zlib.crc32(length), zlib.crc32(body)) + body


def valid_prefix(raw):
    offset = 0
    while len(raw) - offset >= 12:
        size, size_crc, body_crc = struct.unpack_from("<III", raw, offset)
        if zlib.crc32(raw[offset:offset + 4]) != size_crc or not 20 <= size <= (16 << 20):
            raise ValueError("complete invalid header")
        end = offset + 12 + size
        if end > len(raw):
            break
        if zlib.crc32(raw[offset + 12:end]) != body_crc:
            raise ValueError("complete invalid body")
        offset = end
    return offset


def fault_controls():
    one = wire_lane(b"v")
    assert all(valid_prefix(one[:i]) == 0 for i in range(len(one)))
    assert valid_prefix(one + one[:13]) == len(one)
    for bit in range(len(one) * 8):
        bad = bytearray(one)
        bad[bit // 8] ^= 1 << (bit % 8)
        files = (one + one[:13], bytes(bad))
        snapshot = files
        try:
            ends = tuple(valid_prefix(raw) for raw in files)
            files = tuple(raw[:end] for raw, end in zip(files, ends))
        except ValueError:
            pass
        else:
            raise AssertionError("complete damaged frame accepted")
        assert files == snapshot  # first short tail and second corrupt file preserved
    return {"single_bit_corruptions_refused_before_trimming": len(one) * 8,
            "short_prefixes_checked": len(one)}


if __name__ == "__main__":
    print(json.dumps({"model": "per-lane immutable replacement; two ordered directory barriers",
                      "operation_kinds": len(OPS), "controls": controls() | fault_controls(),
                      "panels": [enumerate_histories(2, 3), enumerate_histories(3, 3)]},
                     indent=2, sort_keys=True))
