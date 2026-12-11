"""Independent bounded RESP framing and exact fixture oracle for Hot24.

No network access, product imports, benchmark implementation, or float epsilon.
Bulk bytes are kept binary. Every public sample checks the integer timestamp and
the IEEE-754 binary64 representation expected from the frozen fixture generator.
"""
import math
from functools import lru_cache
import re
import struct

from hot_evidence_v1 import need

MASK = (1 << 64) - 1
NORMAL_T = 1_700_000_000_000
LARGE_T = 1_700_000_000_000_000_001
COHORTS = ("regular", "large", "short", "irregular", "source", "rollup")
CASES = {
    "queryindex": ["TS.QUERYINDEX", "kind=regular"],
    "mget": ["TS.MGET", "WITHLABELS", "FILTER", "kind=regular"],
    "mrange-regular": ["TS.MRANGE", "-", "+", "FILTER", "kind=regular"],
    "mrange-aggregate": ["TS.MRANGE", "-", "+", "AGGREGATION", "sum", 64000, "FILTER", "kind=regular"],
    "mrange-latest": ["TS.MRANGE", "-", "+", "LATEST", "FILTER", "kind=rollup"],
    "mrange-large-regular": ["TS.MRANGE", "-", "+", "FILTER", "kind=large"],
    "mrange-short-raw": ["TS.MRANGE", "-", "+", "FILTER", "kind=short"],
    "mrange-large-irregular": ["TS.MRANGE", "-", "+", "FILTER", "kind=irregular"],
}


def wire(words):
    parts = [x if isinstance(x, bytes) else str(x).encode() for x in words]
    return b"*" + str(len(parts)).encode() + b"\r\n" + b"".join(
        b"$" + str(len(x)).encode() + b"\r\n" + x + b"\r\n" for x in parts)


class Decoder:
    def __init__(self, raw):
        self.raw, self.offset, self.nodes = raw, 0, 0

    def take(self, count):
        need(type(count) is int and count >= 0 and self.offset + count <= len(self.raw), "complete RESP bytes")
        answer = self.raw[self.offset:self.offset + count]
        self.offset += count
        return answer

    def node(self, depth=0):
        self.nodes += 1
        need(depth < 128 and self.nodes <= len(self.raw) + 1, "bounded RESP nesting/node count")
        marker = self.take(1)
        end = self.raw.find(b"\r\n", self.offset)
        need(end >= self.offset, "complete RESP header")
        data = self.raw[self.offset:end]
        self.offset = end + 2
        if marker in (b"$", b"!", b"=", b"*", b"~", b">", b"%", b"|"):
            need(re.fullmatch(rb"-?(0|[1-9][0-9]*)", data) is not None, "canonical RESP length")
            count = int(data)
            need(count >= -1, "nonnegative RESP length or exact null")
            if count == -1:
                return (marker, None)
            if marker in (b"$", b"!", b"="):
                value = self.take(count)
                need(self.take(2) == b"\r\n", "bulk terminator")
                return (marker, value)
            multiplier = 2 if marker in (b"%", b"|") else 1
            need(count * multiplier <= (len(self.raw) - self.offset) // 3, "aggregate count bounded by remaining wire bytes")
            return (marker, tuple(self.node(depth + 1) for _ in range(count * multiplier)))
        need(marker in (b"+", b"-", b":", b",", b"(", b"_", b"#"), "known RESP scalar marker")
        return (marker, data)


def frames(raw):
    decoder, answer = Decoder(raw), []
    while decoder.offset < len(raw):
        start = decoder.offset
        node = decoder.node()
        answer.append((start, decoder.offset, node))
    return answer


def one(raw):
    rows = frames(raw)
    need(len(rows) == 1, "exactly one complete RESP value")
    return rows[0][2]


def words(node):
    need(node[0] == b"*" and isinstance(node[1], tuple), "request array")
    need(all(x[0] == b"$" and isinstance(x[1], bytes) for x in node[1]), "binary-safe request words")
    return [x[1] for x in node[1]]


def successful(node):
    need(node[0] not in (b"-", b"!"), "actual response is not an error")
    if isinstance(node[1], tuple):
        for child in node[1]:
            successful(child)
    return node


def recorded(node):
    """Compare a decoded raw value with the original binary-safe JSON receipt."""
    marker, value = node
    tag = marker.decode("ascii")
    if marker in (b"$", b"!", b"="):
        return [tag, None if value is None else value.hex()]
    if marker in (b"%", b"|"):
        return [tag, None if value is None else sorted(
            [[recorded(value[i]), recorded(value[i + 1])] for i in range(0, len(value), 2)], key=repr)]
    if marker in (b"*", b"~", b">"):
        values = None if value is None else [recorded(x) for x in value]
        return [tag, sorted(values, key=repr) if marker == b"~" and values is not None else values]
    return [tag, value.decode("utf8", errors="backslashreplace")]


def bits(value):
    return struct.pack("<d", value)


@lru_cache(maxsize=16)
def point_rows(cohort, index, points=1024):
    need(cohort in COHORTS[:4] and type(index) is int and 0 <= index < 4
         and points == 1024, "frozen four-cohort fixture")
    if cohort != "irregular":
        base, step, count = ((NORMAL_T, 1000, points) if cohort == "regular" else
                             (LARGE_T, 1_000_000, min(points, 2) if cohort == "short" else points))
        return [(base + p * step, (index + 1) * 1.25) for p in range(count)]
    state, stamp, answer = 0x39D10245ACEF7789 ^ index, LARGE_T, []
    for _ in range(points):
        state = (state ^ (state << 13)) & MASK
        state ^= state >> 7
        state = (state ^ (state << 17)) & MASK
        stamp += 1 + (state >> 40)
        encoded = (state & 0x800FFFFFFFFFFFFF) | ((1 + ((state >> 52) % 2045)) << 52)
        value = struct.unpack("<d", struct.pack("<Q", encoded))[0]
        need(math.isfinite(value) and stamp < 1 << 63, "finite exact fixture sample")
        answer.append((stamp, value))
    return answer


def sample_bytes(rows):
    return b"".join(struct.pack("<Qd", stamp, value) for stamp, value in rows)


def sample_range(node, expected, check):
    check(node[0] == b"*" and isinstance(node[1], tuple) and len(node[1]) == len(expected), "exact sample row count")
    for row, (stamp, value) in zip(node[1], expected, strict=True):
        check(row[0] == b"*" and isinstance(row[1], tuple) and len(row[1]) == 2, "sample timestamp/value pair")
        timestamp, observed = row[1]
        check(timestamp == (b":", str(stamp).encode()), "exact u64 timestamp, no float conversion")
        check(observed[0] in (b"$", b"=", b",", b":", b"+") and isinstance(observed[1], bytes), "sample numeric reply")
        actual = float(observed[1])
        check(math.isfinite(actual) and bits(actual) == bits(value), "exact finite f64 bits")


def public_query(node, workload, check):
    """Nonempty standalone oracle, including all four public result series."""
    check(workload in CASES and node[0] == b"*" and isinstance(node[1], tuple)
          and len(node[1]) == 4, "four genuine selected public series")
    if workload == "queryindex":
        check(set(node[1]) == {(b"$", f"g:regular:{i}".encode()) for i in range(4)},
              "queryindex contains exactly all four seeded regular series")
        return
    cohort = {"mget": "regular", "mrange-regular": "regular", "mrange-aggregate": "regular",
              "mrange-latest": "rollup", "mrange-large-regular": "large", "mrange-short-raw": "short",
              "mrange-large-irregular": "irregular"}[workload]
    seen = set()
    for row in node[1]:
        check(row[0] == b"*" and isinstance(row[1], tuple) and len(row[1]) == 3, "complete public key/labels/data result")
        key, labels, data = row[1]
        check(key[0] == b"$" and isinstance(key[1], bytes), "actual binary-safe series key")
        candidates = [i for i in range(4) if key[1] == f"g:{cohort}:{i}".encode()]
        check(len(candidates) == 1 and candidates[0] not in seen, "each actual public series exactly once")
        index = candidates[0]; seen.add(index)
        if workload == "mget":
            check(labels[0] == b"*" and isinstance(labels[1], tuple) and len(labels[1]) == 2,
                  "MGET WITHLABELS includes both complete fixture labels")
            actual = set()
            for label in labels[1]:
                check(label[0] == b"*" and isinstance(label[1], tuple) and len(label[1]) == 2,
                      "label name/value pair")
                actual.add(label[1])
            check(actual == {((b"$", b"kind"), (b"$", b"regular")),
                             ((b"$", b"rack"), (b"$", str(index).encode()))}, "exact complete public labels")
            sample_range((b"*", (data,)), point_rows("regular", index)[-1:], check)
        else:
            check(labels == (b"*", ()), "no unrequested label payload")
            if workload == "mrange-aggregate":
                # All 16 bins contain 64 exactly representable equal values;
                # the fixture's initial timestamp is aligned to 64,000 ms.
                expected = [(NORMAL_T + i * 64000, 80.0 * (index + 1)) for i in range(16)]
            elif workload == "mrange-latest":
                expected = [(NORMAL_T, 36.0)]
            else:
                expected = point_rows(cohort, index)
            sample_range(data, expected, check)
    check(seen == set(range(4)), "complete independent public oracle cohort")


def mix(left, right):
    return ((left ^ right) * 0x100000001B3) & MASK


def kv_checksum():
    answer = 0xCBF29CE484222325
    for value in b"x" * 32:
        answer = mix(answer, value)
    return answer


def native17_checksum():
    state, stamp, result = 0x6A09E667F3BCC909, 1, 0xCBF29CE484222325
    for i in range(17):
        state = (state ^ (state << 13)) & MASK
        state ^= state >> 7
        state = (state ^ (state << 17)) & MASK
        stamp += 1 + state % 91
        encoded = (state & (1 << 63)) | ((1013 + i % 21) << 52) | (state & ((1 << 52) - 1))
        result = mix(mix(result, stamp), encoded)
    return result
