"""Two-shard file experiment, not an implementation of a production WAL."""
import json
import os
from pathlib import Path
import struct
import sys
import tempfile
import zlib

sys.path.insert(0, str(Path(__file__).resolve().parent.parent / "publish"))
import publisher

RECORD = struct.Struct(">QQBBqqq")  # epoch, txn, shard, participants, delta A/B, expected A
FRAME = struct.Struct(">II")       # payload length and CRC32 (IEEE)
NO_EXPECTATION = -(2**63)


def encode(epoch, txn, shard, mask, da, db, expected=NO_EXPECTATION):
    payload = RECORD.pack(epoch, txn, shard, mask, da, db, expected)
    return FRAME.pack(len(payload), zlib.crc32(payload)) + payload


def transactions(epoch):
    # Distinct successive cuts expose partial publication in the crash control.
    first, second = (10, 5) if epoch == 1 else (30, 20)
    return [(epoch, 1, 3, -first, first, NO_EXPECTATION),
            (epoch, 2, 3, -second, second, 100 - first)]


def parse(data, epoch, shard):
    records = []
    pos = 0
    while pos < len(data):
        if len(data) - pos < FRAME.size:
            raise ValueError("incomplete frame header")
        length, checksum = FRAME.unpack_from(data, pos)
        pos += FRAME.size
        if length != RECORD.size or len(data) - pos < length:
            raise ValueError("incomplete or invalid frame")
        payload = data[pos:pos + length]
        pos += length
        if zlib.crc32(payload) != checksum:
            raise ValueError("CRC mismatch")
        e, txn, part, mask, da, db, expected = RECORD.unpack(payload)
        if e != epoch or part != shard or mask != 3:
            raise ValueError("wrong epoch, shard or participants")
        records.append((e, txn, mask, da, db, expected))
    return records


def recover(root):
    root = Path(root)
    m = publisher.Store(root).inspect()
    if m["generation"] == 0:
        return (100, 0)
    if len(m["files"]) != 2:
        raise ValueError("expected two shard files")
    lists = []
    for shard, item in enumerate(m["files"]):
        data = (root / item["name"]).read_bytes()
        lists.append(parse(data[publisher.HEADER.size:], m["generation"], shard))
    if lists[0] != lists[1] or [r[1] for r in lists[0]] != [1, 2]:
        raise ValueError("missing, inconsistent or out-of-order transactions")
    a, b = 100, 0
    for _, _, _, da, db, expected in lists[0]:
        if expected != NO_EXPECTATION and a != expected:
            raise ValueError("dependency violation")
        a += da
        b += db
    return a, b


def commit(root, hook=lambda stage: None):
    """Confirm only after both shard fdatasync and durable manifest publication."""
    root = Path(root)
    epoch = publisher.Store(root).inspect()["generation"] + 1
    with tempfile.TemporaryDirectory(prefix="staged-", dir=root) as tmp:
        paths = []
        for shard in (0, 1):
            path = Path(tmp) / str(shard)
            fd = os.open(path, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600)
            try:
                for e, txn, mask, da, db, expected in transactions(epoch):
                    publisher.write_all(fd, encode(e, txn, shard, mask, da, db, expected))
                hook(f"shard{shard}_written")
                os.fdatasync(fd)
                hook(f"shard{shard}_synced")
            finally:
                os.close(fd)
            paths.append(path)
        # The authoritative durable decision is publisher's atomically replaced manifest;
        # it re-copies and fsyncs both inputs before publishing the decision.
        return publisher.Store(root).publish(paths, hook)
