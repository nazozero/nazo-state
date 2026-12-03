"""Upper bound on data copied by a snapshot-only dedup variant on F3's recorded traces.

Run with Python 3 and pass the frozen research/global-cut directory.
The bound excludes file-system metadata, verifies no timing or stable-media performance, and
compares this file layout with F3 on the *same* admitted events and rotation traces.
"""
import argparse
import hashlib
import json
from pathlib import Path

F3 = '580dcb8f8f8501691c8f93a19f308598486e5686'
SOURCES = {
    'bench/bench.rs': 'f61c3ae30a6209eee93bd145ae22a77ff16a03b184471383560e5d2aa4db7b88',
    'engine/src/worker.rs': '89e83ba75c3c250e8f728937109624e575d77b6c295afef152d4877142673f0e',
    'engine/src/disk.rs': '0295ffbc52067bd8ae2264ce89efd5bb8b49762452b41a30128844c844264359',
    'engine/src/lib.rs': 'fe5f8c4dcdda5df4bc287cf8d6c70a6230427e2b61f0288473493d2c388dd206',
    'bench/final/0js/raw.jsonl': '1ec488c09aa58e69b0b159624c16170388fbd6c58e1f2a26e4559ac785a2f617',
    'bench/final/78t/raw.jsonl': '0302a590a7b0029ce4afeec3ca0c960b5f4e251d628af6ee7d52c0a2e9d98036',
    'bench/final/bad/raw.jsonl': 'e1578f1e221d388f212bb92576eaa34c94e7b161cb7ad707f71bdb4374f36bea',
}

MASK = 2**64 - 1
SHARDS = 8
KEYS = 4096
VALUE_BYTES = 4096
KEY_BYTES = 8
SNAP_HEADER_BYTES = 36
WAL_HEADER_BYTES = 36
WAL_FRAME_OVERHEAD = 21


def disk_key(number):
    number ^= number >> 30
    number = (number * 0xbf58476d1ce4e5b9) & MASK
    number ^= number >> 27
    number = (number * 0x94d049bb133111eb) & MASK
    number ^= number >> 31
    return number.to_bytes(8, 'little')


def shard_of(key):
    hash64 = 0xcbf29ce484222325
    for byte in key:
        hash64 = ((hash64 ^ byte) * 0x100000001b3) & MASK
    return (hash64 ^ (hash64 >> 32)) & (SHARDS - 1)


def ledger(source):
    for path, expected in SOURCES.items():
        if hashlib.sha256((source / path).read_bytes()).hexdigest() != expected:
            raise ValueError(f"wrong F3 source or receipt: {path}")
    counts = [0] * SHARDS
    for index in range(KEYS):
        counts[shard_of(disk_key(index))] += 1
    snap = [SNAP_HEADER_BYTES + n * (2 * 4 + KEY_BYTES + VALUE_BYTES) for n in counts]
    items = []
    for path in sorted(source.glob('bench/final/*/raw.jsonl')):
        for line_number, line in enumerate(path.read_text().splitlines(), 1):
            row = json.loads(line)
            if row['workload'] != 'sparse' or row['arm'] != 'combined' or row['timed']:
                continue
            m = row['metrics']
            assert (m['keys'], m['shards'], m['value_bytes']) == (KEYS, SHARDS, VALUE_BYTES)
            runs = m['rounds'] + 1
            rotations = [m[f'shard_{i}_closed_generation'] - m[f'shard_{i}_initial_generation'] for i in range(SHARDS)]
            assert sum(rotations) == m['physical_rotations']
            new_wal = m['operations'] * (KEY_BYTES + VALUE_BYTES + WAL_FRAME_OVERHEAD)
            # A clean close (before the measured interval) leaves each suffix strictly below threshold.
            # Charge the entire original suffix and even all future updates at *each* save to obtain an upper bound.
            every_wal = runs * (SHARDS * (WAL_HEADER_BYTES + row['threshold']) + new_wal)
            new_snap = sum(n * sz for n, sz in zip(rotations, snap))
            # First selected generation can already be in the prior point. Charging all of it is conservative.
            once_per_snap = sum(snap) + new_snap
            # All KEYS distinct keys exist before the first measured cut. Only overwrites follow.
            # For every such key the selected snapshot either contains its full value or replay must
            # obtain it from at least one Put in the suffix. Both formats store *all* VALUE_BYTES.
            # Each row/frame describes one key. Duplicates and bytes other than values only add cost.
            prior_full = runs * KEYS * VALUE_BYTES
            items.append({
                'source_row': f'{path.relative_to(source)}#L{line_number}',
                'post_seed_close_live_plus_archive_logical_bytes': m['initial_file_bytes'],
                'host': row['host'], 'seed': row['seed'], 'archived_cuts': runs,
                'observed_per_shard_rotations': rotations, 'observed_window_kernel_write_bytes': m['kernel_write_bytes'],
                'F3_min_archived_value_bytes': prior_full,
                'snapshot_once_upper_bytes': once_per_snap,
                'wal_prefix_copies_upper_bytes': every_wal,
                'saved_logical_payload_lower_bytes': prior_full - once_per_snap - every_wal,
            })
    assert len(items) == 3
    return {'frozen_f3': F3, 'unit': 'bytes', 'initial_full_snapshot_upper_bytes': sum(snap), 'keys_per_shard': counts, 'rows': items}


if __name__ == '__main__':
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('f3_root', type=Path)
    print(json.dumps(ledger(p.parse_args().f3_root), indent=2))
