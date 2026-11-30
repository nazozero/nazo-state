#!/usr/bin/env python3
"""Independently replay retained START/ACK ledgers and typed recovery snapshots.

Consumes the helper's raw bytes rather than trusting its passed flag. Snapshot
format: NSSTATE1, little-endian u64 record count, then repeated u64 key, u64 byte
length and complete value bytes. An optional .xz is only a storage wrapper.
"""
import argparse
import hashlib
import json
import lzma
from pathlib import Path
import struct


BASE = 1_000_000


def check(condition, message):
    if not condition:
        raise AssertionError(message)


def payload(identity, key, size):
    return (struct.pack("<QQ", identity, key) +
            bytes(((identity * 37) ^ (key * 19) ^ index) & 255 for index in range(16, max(size, 24))))


def snapshot(path):
    raw = lzma.decompress(path.read_bytes()) if path.suffix == ".xz" else path.read_bytes()
    check(raw[:8] == b"NSSTATE1" and len(raw) >= 16, "invalid snapshot header")
    count, = struct.unpack_from("<Q", raw, 8)
    offset, records = 16, {}
    for _ in range(count):
        check(offset + 16 <= len(raw), "short snapshot record header")
        key, length = struct.unpack_from("<QQ", raw, offset)
        offset += 16
        check(offset + length <= len(raw), "short snapshot value")
        check(key not in records, "duplicate snapshot key")
        records[key] = raw[offset:offset + length]
        offset += length
    check(offset == len(raw), "trailing snapshot bytes")
    return raw, records


def verify(directory):
    config = json.loads((directory / "input.json").read_text())
    workers, per_worker = config["workers"], config["per_worker"]
    total, key_count = workers * per_worker, workers * 2
    check(config["signal"] == 9, "writer was not killed with SIGKILL")
    started, acknowledged, checkpoints = set(), set(), 0
    for line in (directory / "writer.stdout").read_text().splitlines(keepends=True):
        if not line.endswith("\n") or "NS_EVENT " not in line:
            continue
        event = line.split("NS_EVENT ", 1)[1].strip().split()
        if event[0] in ("START", "ACK"):
            check(len(event) == 2, "malformed ledger event")
            identity = int(event[1])
            check(1 <= identity <= total, "out-of-range ledger identity")
            target = started if event[0] == "START" else acknowledged
            check(identity not in target, "duplicate ledger event")
            if event[0] == "ACK":
                check(identity in started, "ACK precedes START")
            target.add(identity)
        elif event == ["CHECKPOINT"]:
            checkpoints += 1
        else:
            raise AssertionError(f"unexpected ledger event: {event}")
    check(len(acknowledged) >= config["kill_after"], "kill trigger not reached")
    check(len(started) == config["started"] and len(acknowledged) == config["acknowledged"], "ledger count mismatch")
    check(checkpoints == config["checkpoints"], "checkpoint count mismatch")
    check(not config["checkpoint"] or checkpoints > 0, "checkpoint race was not exercised")
    for worker in range(workers):
        first, last = worker * per_worker + 1, (worker + 1) * per_worker
        invoked = sorted(identity for identity in started if first <= identity <= last)
        acked = sorted(identity for identity in acknowledged if first <= identity <= last)
        check(invoked == list(range(first, first + len(invoked))), "per-worker invocation gap")
        check(acked == list(range(first, first + len(acked))), "per-worker ACK gap")
        check(len(invoked) <= len(acked) + 1, "more than one in-flight call per worker")
    path = directory / "recovered-state.bin"
    if not path.exists():
        path = path.with_suffix(".bin.xz")
    raw, records = snapshot(path)
    check(int((directory / "resident-count.txt").read_text()) == len(records), "unexported unexpected resident key")
    witnesses, expected, successors = {}, {}, {}
    for identity in range(1, total + 1):
        left = records.get(BASE + identity * 2)
        right = records.get(BASE + identity * 2 + 1)
        if left is None and right is None:
            check(identity not in acknowledged, "ACKed transaction lost")
            continue
        check(left is not None and right is not None, "only one atomic witness survived")
        check(identity in started, "uninvoked transaction recovered")
        check(len(left) == max(config["value_bytes"], 64), "wrong witness length")
        stored_id, key_a, key_b, predecessor_a, predecessor_b = struct.unpack_from("<5Q", left)
        check(stored_id == identity and key_a != key_b and max(key_a, key_b) < key_count, "invalid witness identity/keys")
        body = struct.pack("<5Q", stored_id, key_a, key_b, predecessor_a, predecessor_b)
        body += payload(identity, BASE, config["value_bytes"])[40:]
        check(left == body, "witness full payload mismatch")
        other = bytes(byte ^ 0xa7 for byte in reversed(body))
        check(right == other, "companion full payload mismatch")
        expected[BASE + identity * 2] = body
        expected[BASE + identity * 2 + 1] = other
        witnesses[identity] = ((key_a, key_b), (predecessor_a, predecessor_b))
    check(acknowledged <= witnesses.keys(), "ACK set not contained in recovered set")
    for identity, (keys, predecessors) in witnesses.items():
        for key, predecessor in zip(keys, predecessors):
            if predecessor:
                check(predecessor in witnesses and key in witnesses[predecessor][0], "missing recovered dependency")
            check((key, predecessor) not in successors, "forked per-key dependency")
            successors[key, predecessor] = identity
    # Independent topological replay derives the complete mutable state. No
    # source-side numeric ID order, completion watermark or Rust oracle is used.
    remaining, completed = set(witnesses), {0}
    while remaining:
        ready = sorted(identity for identity in remaining if set(witnesses[identity][1]) <= completed)
        check(bool(ready), "cycle in recovered transaction dependency graph")
        for identity in ready:
            keys, _ = witnesses[identity]
            for key in keys:
                expected[key] = payload(identity, key, config["value_bytes"])
            completed.add(identity)
            remaining.remove(identity)
    check(records == expected, "complete recovered state differs from dependency replay")
    return {"cohort": directory.name, "passed": True, "started": len(started),
            "acknowledged": len(acknowledged), "recovered_transactions": len(witnesses),
            "unacknowledged_recovered": len(witnesses.keys() - acknowledged),
            "checkpoints": checkpoints, "records": len(records), "state_bytes": len(raw),
            "state_sha256": hashlib.sha256(raw).hexdigest(),
            "ledger_sha256": hashlib.sha256((directory / "writer.stdout").read_bytes()).hexdigest()}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path)
    args = parser.parse_args()
    results = []
    for directory in sorted(args.directory.iterdir()):
        if not directory.is_dir():
            continue
        try:
            result = verify(directory)
        except Exception as error:
            result = {"cohort": directory.name, "passed": False, "error": str(error)}
        results.append(result)
    passed = len(results) == 5 and all(result["passed"] for result in results)
    receipt = {"passed": passed, "expected_cohorts": 5, "results": results,
               "verifier_sha256": hashlib.sha256(Path(__file__).read_bytes()).hexdigest()}
    (args.directory / "independent-review.json").write_text(json.dumps(receipt, indent=2) + "\n")
    print(json.dumps(receipt, indent=2))
    return 0 if passed else 1


if __name__ == "__main__":
    raise SystemExit(main())
