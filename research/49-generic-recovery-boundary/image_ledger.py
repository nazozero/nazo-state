"""Read only the saved u64/u64, no-TTL image schema from a44e9bf7."""
import argparse
import hashlib
import json
from pathlib import Path
import struct
import zlib


def varint(data, pos):
    value = 0
    for shift in range(0, 64, 7):
        byte = data[pos]
        pos += 1
        value += (byte & 127) << shift
        if byte < 128:
            return value, pos
    raise ValueError("oversized fixture integer")


def ledger(path):
    data = path.read_bytes()
    assert data[:8] == b"NZSTATE1"
    pos = 8
    frames = []
    state = {}
    while pos < len(data):
        header = pos
        n, inverted, checksum = struct.unpack_from("<QQI", data, pos)
        assert n ^ inverted == (1 << 64) - 1
        pos += 20
        end = pos + n
        assert end <= len(data) and zlib.crc32(data[pos:end]) == checksum
        count, pos = varint(data, pos)
        targets = []
        for _ in range(count):
            start = pos
            assert data[pos] == 0
            k, pos = varint(data, pos + 1)
            v, pos = varint(data, pos)
            assert data[pos] == 0
            pos += 1
            if k == 97:
                targets.append({"op_offset": start, "length": pos-start, "value": v})
            state[k] = v
        assert pos == end
        frames.append({"header_offset": header, "payload_bytes": n, "crc32": f"{checksum:08x}",
                       "operations": count, "target": targets})
    assert len(state) == 128 and state[97] == 1729
    return {"sha256": hashlib.sha256(data).hexdigest(), "length": len(data),
            "final_keys": len(state), "target_key": 97, "frames": frames}


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("images", type=Path)
    args = parser.parse_args()
    report = {name: ledger(args.images / f"{name}.wal") for name in ["old", "new"]}
    assert [f["target"][0]["value"] for f in report["old"]["frames"]] == [97, 1729]
    assert [f["target"][0]["value"] for f in report["new"]["frames"]] == [1729, 1729]
    print(json.dumps(report, indent=2))
