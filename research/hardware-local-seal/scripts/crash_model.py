#!/usr/bin/env python3
"""Finite crash-prefix model for sync-before-Local-Seal publication.

Independent Python record parser uses zlib's IEEE CRC32, not the Rust encoder.
Durability means a byte prefix survived; sync success forces the complete
record to survive. No real filesystem or power-failure simulation is claimed.
"""

import argparse
import json
import struct
import zlib
from pathlib import Path


OLD = (0, 0, 0)
NEW = (1, 2, 3)


def record(sequence, values):
    body = struct.pack("<4sQ3H", b"LSR4", sequence, *values)
    return body + struct.pack("<I", zlib.crc32(body))


SIZE = len(record(0, OLD))


def recover(data):
    state = None
    sequence = 0
    valid = 0
    for offset in range(0, len(data) - SIZE + 1, SIZE):
        chunk = data[offset:offset + SIZE]
        magic, seq, *values = struct.unpack("<4sQ3H", chunk[:-4])
        crc, = struct.unpack("<I", chunk[-4:])
        if magic != b"LSR4" or seq != sequence or crc != zlib.crc32(chunk[:-4]):
            break
        state = tuple(values)
        sequence += 1
        valid = offset + SIZE
    return state, valid


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--output", type=Path)
    args = parser.parse_args()
    checkpoint = record(0, OLD)
    intent = record(1, NEW)
    counts = {}
    outcomes = {"old": 0, "new": 0}

    def cut(phase, persisted, visible, acknowledged, stopped=False):
        state, valid = recover(checkpoint + intent[:persisted])
        assert state in (OLD, NEW)
        if acknowledged or visible == NEW:
            assert state == NEW, (phase, persisted, "published or acknowledged state lost")
        if stopped:
            assert visible == OLD
        counts[phase] = counts.get(phase, 0) + 1
        outcomes["old" if state == OLD else "new"] += 1
        return valid

    cut("prepared", 0, OLD, False)
    for appended in range(SIZE + 1):
        for persisted in range(appended + 1):
            cut("append_in_progress", persisted, OLD, False)
            cut("append_error_fail_stop", persisted, OLD, False, stopped=True)
    for persisted in range(SIZE + 1):
        cut("sync_error_fail_stop", persisted, OLD, False, stopped=True)
    for phase in ("sync_success", "first_correction", "second_correction"):
        cut(phase, SIZE, OLD, False)
    cut("sealed", SIZE, NEW, False)
    cut("acknowledged", SIZE, NEW, True)

    # Verify every truncated intent recovers the checkpoint, and a fully
    # persisted unacknowledged intent may recover NEW under irrevocable replay.
    for length in range(SIZE):
        assert recover(checkpoint + intent[:length]) == (OLD, SIZE)
    assert recover(checkpoint + intent) == (NEW, 2 * SIZE)

    # Negative 1: making a Repair before a failing sync is not private staging:
    # its destructor completes the final seal and can expose non-durable NEW.
    failed_sync_drop = {"events": ["begin_group", "first_install", "sync_error", "drop_commits", "crash"],
                        "visible_before_crash": NEW,
                        "recovered": recover(checkpoint)[0],
                        "violation": "visible publication was not durable"}
    assert tuple(failed_sync_drop["visible_before_crash"]) != tuple(failed_sync_drop["recovered"])

    # Negative 2: treating error as rollback does not erase a complete log intent.
    rollback_claim = {"events": ["append_complete", "sync_error", "claim_rolled_back", "crash"],
                      "visible_before_crash": OLD, "recovered": recover(checkpoint + intent)[0],
                      "violation": "no-effect-on-error contract contradicted by complete durable intent"}
    assert tuple(rollback_claim["recovered"]) == NEW

    # Negative 3: appending after a damaged tail does not restore the prefix.
    broken_then_later = checkpoint + intent[:7] + record(2, (4, 5, 6))
    reuse_after_error = {"events": ["append_prefix_7", "append_error", "append_seq2", "sync_ok", "ack_seq2", "crash"],
                         "acknowledged": [4, 5, 6], "recovered": recover(broken_then_later)[0],
                         "violation": "acknowledged successor lies beyond invalid log prefix"}
    assert tuple(reuse_after_error["acknowledged"]) != tuple(reuse_after_error["recovered"])

    # CRC check is an error-detection control, not a proof against adversarial
    # corruption. All single-bit flips of this finite record are rejected.
    crc_rejections = 0
    for bit in range(8 * SIZE):
        changed = bytearray(intent)
        changed[bit // 8] ^= 1 << (bit % 8)
        assert recover(checkpoint + changed) == (OLD, SIZE)
        crc_rejections += 1

    result = {
        "scope": "Abstract persisted-byte-prefix crash model; not hardware durability evidence",
        "contract": "complete unacknowledged intent may replay; publication and acknowledgement require prior successful sync",
        "record_bytes": SIZE,
        "positive_crash_cases": sum(counts.values()),
        "phase_counts": counts,
        "recovery_outcomes": outcomes,
        "truncated_intent_cases": SIZE,
        "single_bit_corruption_controls": crc_rejections,
        "negative_controls": [failed_sync_drop, rollback_claim, reuse_after_error],
        "generation_restart": "rebuild generation-zero representation from recovered logical values; no old process readers survive",
        "not_claimed": ["power-loss persistence", "directory-entry durability", "native payload recovery", "live-generation reuse", "crash-safe compaction"],
    }
    encoded = json.dumps(result, indent=2) + "\n"
    if args.output:
        args.output.write_text(encoded)
    else:
        print(encoded, end="")


if __name__ == "__main__":
    main()
