#!/usr/bin/env python3
"""Lossless research archive: raw JSONL fragments + histogram varints, inside XZ."""
import argparse
import base64
from contextlib import contextmanager, nullcontext
import gzip
import hashlib
import json
import lzma
from pathlib import Path
import re
import tempfile


HEADER = {"format": "nazo-raw-jsonl-histograms-v1", "gzip_filename": "runs.jsonl"}
MAX_U64 = (1 << 64) - 1
UINT = rb"(?:0|[1-9][0-9]*)"
PAIR = rb"\[" + UINT + rb"," + UINT + rb"\]"
# These bytes occur inside the outer runner record's escaped stdout string.
# Unrecognized formatting, unsorted bins, and other data remain literal bytes.
HIST = re.compile(rb'\\"histogram\\":(\[(?:' + PAIR + rb'(?:,' + PAIR + rb')*)?\])')
PAIRS = re.compile(rb"\[([0-9]+),([0-9]+)\]")


def require(condition, message):
    if not condition:
        raise ValueError(message)


def sha_file(path):
    digest = hashlib.sha256()
    with Path(path).open("rb") as source:
        for block in iter(lambda: source.read(1 << 20), b""):
            digest.update(block)
    return digest.hexdigest()


@contextmanager
def new_output(path):
    path = Path(path)
    disk = path.open("xb")  # Never overwrite a runner archive or prior result.
    try:
        with disk:
            yield disk
    except BaseException:
        path.unlink(missing_ok=True)
        raise


def write_json(output, value):
    output.write((json.dumps(value, separators=(",", ":")) + "\n").encode())


def check_stdout(line):
    record = json.loads(line)
    require(isinstance(record, dict), "runner record must be an object")
    stdout = record.get("stdout", "")
    require(isinstance(stdout, str), "stdout must be a string")
    actual = hashlib.sha256(stdout.encode()).hexdigest()
    require(actual == record.get("stdout_sha256"), "stdout_sha256 mismatch")


def put_varint(output, value):
    while value >= 128:
        output.append((value & 127) | 128)
        value >>= 7
    output.append(value)


def get_varint(data, offset):
    value = shift = 0
    while offset < len(data):
        byte = data[offset]
        offset += 1
        value |= (byte & 127) << shift
        require(value <= MAX_U64, "varint exceeds u64")
        if byte < 128:
            return value, offset
        shift += 7
        require(shift < 64, "overlong varint")
    raise ValueError("truncated varint")


def encode_histogram(text):
    data = bytearray()
    previous = bins = 0
    for match in PAIRS.finditer(text):
        ns_text, count_text = match.groups()
        if max(len(ns_text), len(count_text)) > 20:
            return None
        ns, count = int(ns_text), int(count_text)
        if max(ns, count) > MAX_U64 or ns < previous or (bins and ns == previous):
            return None
        put_varint(data, ns - previous)
        put_varint(data, count)
        previous, bins = ns, bins + 1
    return base64.b64encode(data).decode("ascii"), bins


def decode_histogram(text):
    data = base64.b64decode(text, validate=True)
    offset = previous = 0
    pairs = []
    while offset < len(data):
        delta, offset = get_varint(data, offset)
        count, offset = get_varint(data, offset)
        previous += delta
        require(previous <= MAX_U64 and (not pairs or delta > 0), "invalid histogram order")
        pairs.append(f"[{previous},{count}]".encode())
    return b"[" + b",".join(pairs) + b"]", len(pairs)


def pack_line(line):
    parts, cursor, bins = [], 0, 0
    for match in HIST.finditer(line):
        encoded = encode_histogram(match[1])
        if encoded is None:
            continue
        text, size = encoded
        parts.extend((line[cursor:match.start(1)].decode(), text))
        cursor, bins = match.end(1), bins + size
    parts.append(line[cursor:].decode())
    return parts, bins


def restore_line(parts):
    require(isinstance(parts, list) and len(parts) % 2 == 1, "invalid record fragments")
    require(all(isinstance(part, str) for part in parts), "fragments must be strings")
    chunks, bins = [], 0
    for index, part in enumerate(parts):
        if index % 2:
            text, size = decode_histogram(part)
            chunks.append(text)
            bins += size
        else:
            chunks.append(part.encode())
    return b"".join(chunks), bins


def check_receipt(actual, receipt_path):
    if receipt_path is not None:
        expected = json.loads(Path(receipt_path).read_text())
        for key in ("raw_sha256", "archive_sha256"):
            require(actual[key] == expected[key], f"receipt {key} mismatch")


def pack(source, destination, receipt, preset=6):
    # A finalized receipt is required; incomplete/failed runs are still retained.
    expected = json.loads(Path(receipt).read_text())
    digest = hashlib.sha256()
    totals = dict(records=0, histograms=0, bins=0, raw_bytes=0)
    with new_output(destination) as disk, lzma.LZMAFile(disk, "w", preset=preset) as output:
        write_json(output, HEADER)
        with gzip.open(source, "rb") as original:
            for line in original:
                check_stdout(line)
                digest.update(line)
                parts, bins = pack_line(line)
                write_json(output, parts)
                totals["records"] += 1
                totals["histograms"] += len(parts) // 2
                totals["bins"] += bins
                totals["raw_bytes"] += len(line)
        totals["raw_sha256"] = digest.hexdigest()
        require(totals["raw_sha256"] == expected["raw_sha256"], "receipt raw_sha256 mismatch")
        totals["archive_sha256"] = sha_file(source)
        check_receipt(totals, receipt)
        totals["receipt_sha256"] = sha_file(receipt)
        write_json(output, {"end": totals})
    return dict(totals, packed_bytes=Path(destination).stat().st_size,
                packed_sha256=sha_file(destination))


def consume(source, output=None, flush_each_record=False, receipt=None):
    digest = hashlib.sha256()
    totals = dict(records=0, histograms=0, bins=0, raw_bytes=0)
    with lzma.open(source, "rb") as packed:
        require(json.loads(packed.readline()) == HEADER, "unsupported archive format")
        for item in packed:
            packet = json.loads(item)
            if isinstance(packet, dict):
                require(set(packet) == {"end"}, "invalid archive footer")
                footer = packet["end"]
                require(not packed.read(1), "data after archive footer")
                break
            line, bins = restore_line(packet)
            check_stdout(line)
            digest.update(line)
            totals["records"] += 1
            totals["histograms"] += len(packet) // 2
            totals["bins"] += bins
            totals["raw_bytes"] += len(line)
            if output is not None:
                output.write(line)
                if flush_each_record:
                    output.flush()
        else:
            raise ValueError("missing archive footer")
    totals["raw_sha256"] = digest.hexdigest()
    for key, value in totals.items():
        require(footer[key] == value, f"restored {key} mismatch")
    check_receipt(footer, receipt)
    return footer


def restore(source, destination=None, receipt=None):
    if destination is None:
        return dict(consume(source, receipt=receipt), verified=True)
    compressed = Path(destination).suffix == ".gz"
    with new_output(destination) as disk:
        writer = (gzip.GzipFile(filename="runs.jsonl", fileobj=disk, mode="wb",
                                mtime=0, compresslevel=9) if compressed else nullcontext(disk))
        with writer as output:
            result = consume(source, output, compressed, receipt)
        disk.flush()
        if compressed:
            require(sha_file(destination) == result["archive_sha256"],
                    "gzip bytes differ; restore .jsonl for exact raw bytes, or use the original Python/zlib")
    return dict(result, verified=True, gzip_bit_identical=compressed)


def self_test():
    with tempfile.TemporaryDirectory(prefix="nazo-pack-selftest-") as directory:
        d = Path(directory)
        histogram = [[i * i, i % 7 + 1] for i in range(300)] + [[MAX_U64, MAX_U64]]
        text = json.dumps(histogram, separators=(",", ":"))
        outputs = ['{"histogram":' + text + ',"nested":{"histogram":[]},'
                   '"float":1.23000e+03,"tiny":1e-300,"negative_zero":-0.0,"text":"汉字"}\n',
                   'partial stdout: {"histogram":[[9,1],[3,2]]}\n未完成',
                   '{"histogram":[[7,0]],"leading_zero_literal":[[001,02]]}\n']
        lines = []
        for index, stdout in enumerate(outputs):
            record = dict(job=index, exit_code=0 if index == 0 else 1, stdout=stdout,
                          stderr='quotes: " / slash: \\ / newline: \n',
                          runner_wall_seconds=0.125, stdout_sha256=hashlib.sha256(stdout.encode()).hexdigest())
            line = (json.dumps(record, separators=(",", ":")) + "\n").encode()
            # Prove that even noncanonical outer floating-point spelling is kept.
            lines.append(line.replace(b'"runner_wall_seconds":0.125',
                                      b'"runner_wall_seconds":1.250000e-01'))
        original, packed, receipt = d / "runs.jsonl.gz", d / "packed.xz", d / "receipt.json"
        with original.open("wb") as disk, gzip.GzipFile(fileobj=disk, mode="wb", mtime=0, compresslevel=9) as output:
            for line in lines:
                output.write(line)
                output.flush()
        raw = b"".join(lines)
        receipt.write_text(json.dumps(dict(raw_sha256=hashlib.sha256(raw).hexdigest(),
                                           archive_sha256=sha_file(original), complete=False)))
        result = pack(original, packed, receipt, preset=0)
        require(result["histograms"] == 3 and result["bins"] == 302, "fixture codec coverage")
        restore(packed, d / "restored.jsonl", receipt)
        restore(packed, d / "restored.jsonl.gz", receipt)
        restore(packed, receipt=receipt)
        require((d / "restored.jsonl").read_bytes() == raw, "raw roundtrip")
        require((d / "restored.jsonl.gz").read_bytes() == original.read_bytes(), "gzip roundtrip")
        # A concatenated gzip has member boundaries that this small format omits.
        union, union_receipt = d / "union.gz", d / "union-receipt.json"
        union.write_bytes(original.read_bytes() * 2)
        union_receipt.write_text(json.dumps(dict(raw_sha256=hashlib.sha256(raw * 2).hexdigest(),
                                                archive_sha256=sha_file(union))))
        pack(union, d / "union.xz", union_receipt, preset=0)
        restore(d / "union.xz", d / "union.jsonl", union_receipt)
        require((d / "union.jsonl").read_bytes() == raw * 2, "multimember raw roundtrip")
        try:
            restore(d / "union.xz", d / "union-restored.gz", union_receipt)
        except ValueError as error:
            require("gzip bytes differ" in str(error) and not (d / "union-restored.gz").exists(),
                    "multimember gzip mismatch must fail cleanly")
        else:
            raise ValueError("multimember gzip identity incorrectly claimed")
        for bad in (b"\x80", b"\x01", b"\x01\x01\x00\x01"):
            try:
                decode_histogram(base64.b64encode(bad).decode())
            except ValueError:
                pass
            else:
                raise ValueError("malformed codec data accepted")
        packets = lzma.decompress(packed.read_bytes()).splitlines()
        end = json.loads(packets[-1])
        end["end"]["raw_sha256"] = "0" * 64
        packets[-1] = json.dumps(end).encode()
        tampered = d / "tampered.xz"
        tampered.write_bytes(lzma.compress(b"\n".join(packets) + b"\n", preset=0))
        try:
            restore(tampered, d / "rejected.jsonl", receipt)
        except ValueError:
            require(not (d / "rejected.jsonl").exists(), "failed output retained")
        else:
            raise ValueError("bad raw hash accepted")
        try:
            restore(packed, original, receipt)
        except FileExistsError:
            pass
        else:
            raise ValueError("existing archive overwritten")
        return dict(self_test="passed", records=len(lines), bins=result["bins"],
                    raw_bytes=len(raw), synthetic_packed_bytes=result["packed_bytes"])


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    p = commands.add_parser("pack", help="pack a finalized runs.jsonl.gz; never overwrite")
    p.add_argument("source")
    p.add_argument("destination")
    p.add_argument("--receipt", required=True)
    p.add_argument("--preset", type=int, choices=range(10), default=6)
    for name in ("restore", "verify"):
        p = commands.add_parser(name)
        p.add_argument("source")
        if name == "restore":
            p.add_argument("destination", help=".gz recreates original runner gzip; otherwise raw JSONL")
        p.add_argument("--receipt")
    commands.add_parser("self-test", help="small synthetic fixtures only; no campaign reads")
    args = parser.parse_args()
    if args.command == "pack":
        result = pack(args.source, args.destination, args.receipt, args.preset)
    elif args.command == "self-test":
        result = self_test()
    else:
        result = restore(args.source, getattr(args, "destination", None), args.receipt)
    print(json.dumps(result, separators=(",", ":")))


if __name__ == "__main__":
    main()
