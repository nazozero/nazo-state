"""Replay only the delta arm of 22ae4b0e's exact two pairing orders."""

import hashlib
import json
from pathlib import Path
import tempfile

from store import Store


SOURCE = ("https://github.com/nazozero/nazo-state/blob/"
          "22ae4b0ef3a8f327e535082b48f8435775c81d46/research/49-addressed-decisions/")


def encoded_key(key):
    return key.to_bytes(8, "little")


def leaf_index(key):
    # Original leaf_for(key, 64) minus the tree's leaf base of 64.
    h = 0x811C9DC5
    for byte in encoded_key(key):
        h = ((h ^ byte) * 0x01000193) & 0xFFFFFFFF
    return h & 63


def key_sets():
    leaves = [[] for _ in range(64)]
    key = 0
    filled = 0
    while filled < 512:
        bucket = leaves[leaf_index(key)]
        if len(bucket) < 8:
            bucket.append(key)
            filled += 1
        key += 1
    return leaves


def exercise(path, leaves, cross):
    db = Store.create(path)
    files = [path / f"lane-{i}" for i in range(3)]
    lengths = [f.stat().st_size for f in files]
    assert lengths == [0, 0, 0]
    keys_written = set()
    order = hashlib.sha256()
    total = 0
    try:
        for t in range(256):
            if cross:
                a, b = leaves[t % 32][t // 32], leaves[32 + t % 32][t // 32]
            else:
                group = leaves[t % 64]
                index = 2 * (t // 64)
                a, b = group[index], group[index + 1]
            assert a != b and a not in keys_written and b not in keys_written
            keys_written.update((a, b))
            order.update(encoded_key(a) + encoded_key(b))
            lane = t % 3
            db.commit(lane, {a: encoded_key(a) * 4, b: encoded_key(b) * 4})
            now = files[lane].stat().st_size
            size = now - lengths[lane]
            assert size == 108
            total += size
            lengths[lane] = now
    finally:
        db.close()
    assert [f.stat().st_size for f in files] == lengths
    assert sum(lengths) == total
    expected_keys = sorted(key for bucket in leaves for key in bucket)
    assert keys_written == set(expected_keys) and len(keys_written) == 512
    values = hashlib.sha256()
    db = Store.open(path)
    try:
        for key in expected_keys:
            value = db.get(key)
            assert value == encoded_key(key) * 4
            values.update(encoded_key(key) + value)
    finally:
        db.close()
    return {"published_logical_bytes": total, "frame_bytes": 108, "lane_lengths": lengths,
            "strict_reopen_canonical_lane_bytes": sum(lengths), "verified_values": len(expected_keys),
            "order_sha256_two_le_u64_per_tx": order.hexdigest(),
            "reopened_sha256_sorted_key_value": values.hexdigest()}


def main():
    if not __debug__:
        raise RuntimeError("run without -O")
    leaves = key_sets()
    with tempfile.TemporaryDirectory() as tmp:
        path = Path(tmp)
        cross = exercise(path / "cross", leaves, True)
        local = exercise(path / "local", leaves, False)
    assert cross["order_sha256_two_le_u64_per_tx"] != local["order_sha256_two_le_u64_per_tx"]
    assert cross["reopened_sha256_sorted_key_value"] == local["reopened_sha256_sorted_key_value"]
    result = {"pairing_source": SOURCE + "examples/shape.rs", "hash_source": SOURCE + "src/lib.rs",
              "commits_per_case": 256, "changed_keys_per_commit": 2, "key_bytes": 8, "value_bytes": 32,
              "lane_policy": "zero-based transaction ordinal modulo 3, identical in both arms",
              "scope": "delta arm only; logical file lengths, eager recovery; no cold persisted "
                       "key lookup, timing, filesystem allocation or media-write measurement",
              "cross_top_split": cross, "same_leaf_round_robin": local}
    print(json.dumps(result, indent=2, sort_keys=True))


if __name__ == "__main__":
    main()
