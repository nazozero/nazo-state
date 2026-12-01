"""Reconstruct #73 fixed-work input identities. Python 3 and NumPy, no engine."""

import csv
import sys

import numpy as np


KEY_COUNT = 65_536
CALLERS = 4
PREFIXES = (131_072, 1_048_576, 6_400_000)
FIRST_SEED = 0xA7317700
CALLER_SALT = 0xF109E8ACD84B780A
STEP = 0x9E3779B97F4A7C15
MUL1 = 0xBF58476D1CE4E5B9
MUL2 = 0x94D049BB133111EB
MASK64 = (1 << 64) - 1
CHUNK = 65_536


def scalar_draws(initial, count):
    """Straight-line scalar translation of iface.rs::Rng::next (oracle)."""
    for _ in range(count):
        initial = (initial + STEP) & MASK64
        z = initial
        z = ((z ^ (z >> 30)) * MUL1) & MASK64
        z = ((z ^ (z >> 27)) * MUL2) & MASK64
        yield z ^ (z >> 31)


def draws(initial, first_index, stop_index):
    """Zero-based half-open draw indices; uint64 arithmetic wraps like Rust."""
    indices = np.arange(first_index + 1, stop_index + 1, dtype=np.uint64)
    z = np.uint64(initial) + indices * np.uint64(STEP)
    z = (z ^ (z >> 30)) * np.uint64(MUL1)
    z = (z ^ (z >> 27)) * np.uint64(MUL2)
    return z ^ (z >> 31)


def replay(seed, mixed):
    touched = np.zeros((CALLERS, KEY_COUNT), dtype=np.bool_)
    written = np.zeros((CALLERS, KEY_COUNT), dtype=np.bool_)
    initials = [seed ^ (((i + 1) * CALLER_SALT) & MASK64) for i in range(CALLERS)]
    stride = 2 if mixed else 1
    previous = 0
    write_count = 0
    for operations in PREFIXES:
        end = operations // CALLERS
        for i, initial in enumerate(initials):
            for start in range(previous, end, CHUNK):
                raw = draws(initial, start * stride, min(start + CHUNK, end) * stride)
                keys = (raw[::stride] % KEY_COUNT).astype(np.intp)
                touched[i, keys] = True
                if mixed:
                    write_keys = keys[raw[1::stride] % 5 == 0]
                    written[i, write_keys] = True
                    write_count += len(write_keys)
        global_touched = np.any(touched, axis=0).sum().item()
        changed = np.any(written, axis=0).sum().item()
        assert 0 <= changed <= min(write_count, global_touched) <= operations
        yield (
            seed - FIRST_SEED, hex(seed), "mix20" if mixed else "read", operations,
            operations - write_count, write_count, global_touched,
            int(touched.sum()), changed, write_count - changed,
        )
        previous = end


def main():
    for initial in (0, FIRST_SEED ^ CALLER_SALT, MASK64):
        ref = list(scalar_draws(initial, 403))
        assert draws(initial, 0, 403).tolist() == ref
        assert draws(initial, 270, 403).tolist() == ref[270:]
    writer = csv.writer(sys.stdout, lineterminator="\n")
    writer.writerow([
        "rep", "seed", "work", "operations", "reads", "writes", "unique_request_keys",
        "sum_worker_unique_request_keys", "value_changing_sets", "same_bytes_sets",
    ])
    for seed in range(FIRST_SEED, FIRST_SEED + 6):
        for mixed in (False, True):
            writer.writerows(replay(seed, mixed))


if __name__ == "__main__":
    main()
