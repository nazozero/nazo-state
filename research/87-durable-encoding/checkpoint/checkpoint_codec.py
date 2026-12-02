"""Linux offline fixture exporter. Reconstruct an exact one-frame NZSTATE1 snapshot."""
import argparse
import ctypes as c
import hashlib
import json
import os
from pathlib import Path
import resource
import struct
import subprocess
import sys
import tempfile
import time
import zlib

WAL = struct.Struct("<8sQQI")
FIELDS = struct.Struct("<4sB3x28sQI")
U32 = struct.Struct("<I")
IDS = {"raw": 0, "lz4": 1, "zstd1": 2}
N, WIDTH, LIMIT = 64, 4096, 1024 * 1024
MASK = (1 << 64) - 1
cpu = time.process_time_ns


def check(flag, detail):
    if not flag:
        raise ValueError(detail)


def read_fixture(path):
    check(path.stat().st_size <= LIMIT, "test fixture bound")
    return path.read_bytes()


def save(path, data):
    with path.open("wb") as out:
        out.write(data)
        out.flush()
        os.fsync(out.fileno())
    directory = os.open(path.parent, os.O_RDONLY | os.O_DIRECTORY)
    try:
        os.fsync(directory)
    finally:
        os.close(directory)


def inspect_v1(head, payload):
    magic, size, inverse, crc = WAL.unpack(head)
    check(magic == b"NZSTATE1" and size ^ inverse == MASK, "V1 frame")
    check(size == len(payload) and crc == zlib.crc32(payload), "V1 CRC or size")


def bind(library, name, result, *parameters):
    function = getattr(library, name)
    function.restype = result
    function.argtypes = parameters
    return function


class Codec:
    def __init__(self, name):
        self.name = name
        if name == "raw":
            self.version = "copy"
        elif name == "lz4":
            lib = c.CDLL("liblz4.so.1")
            self.version = bind(lib, "LZ4_versionString", c.c_char_p)().decode()
            self.bound = bind(lib, "LZ4_compressBound", c.c_int, c.c_int)
            self.encode = bind(lib, "LZ4_compress_default", c.c_int,
                               c.c_void_p, c.c_void_p, c.c_int, c.c_int)
            self.decode = bind(lib, "LZ4_decompress_safe", c.c_int,
                               c.c_void_p, c.c_void_p, c.c_int, c.c_int)
        else:
            lib = c.CDLL("libzstd.so.1")
            self.version = bind(lib, "ZSTD_versionString", c.c_char_p)().decode()
            self.bound = bind(lib, "ZSTD_compressBound", c.c_size_t, c.c_size_t)
            self.encode = bind(lib, "ZSTD_compress", c.c_size_t,
                               c.c_void_p, c.c_size_t, c.c_void_p, c.c_size_t, c.c_int)
            self.decode = bind(lib, "ZSTD_decompress", c.c_size_t,
                               c.c_void_p, c.c_size_t, c.c_void_p, c.c_size_t)
            self.failed = bind(lib, "ZSTD_isError", c.c_uint, c.c_size_t)

    def transform(self, source, expected):
        if self.name == "raw":
            check(expected is None or len(source) == expected, "raw length")
            return source
        capacity = self.bound(len(source)) if expected is None else expected
        check(0 < capacity <= LIMIT, "test capacity")
        destination = c.create_string_buffer(capacity)
        if self.name == "lz4":
            function = self.encode if expected is None else self.decode
            result = function(source, destination, len(source), capacity)
        elif expected is None:
            result = self.encode(destination, capacity, source, len(source), 1)
        else:
            result = self.decode(destination, capacity, source, len(source))
        if self.name == "zstd1":
            check(not self.failed(result), "Zstd error")
        check(0 < result <= capacity and (expected is None or result == expected), "decode size")
        return destination[:result]


def worker(mode, algorithm, source, output):
    wall_start = time.monotonic_ns()
    start = cpu()
    begin = cpu()
    codec = Codec(algorithm)
    init = cpu() - begin
    data = read_fixture(source)
    if mode == "encode":
        head, plain = data[:WAL.size], data[WAL.size:]
        inspect_v1(head, plain)
        t = cpu()
        coded = codec.transform(plain, None)
        transform = cpu() - t
        meta = FIELDS.pack(b"ECP1", IDS[algorithm], head, len(coded), zlib.crc32(coded))
        result = meta + U32.pack(zlib.crc32(meta)) + coded
    else:
        meta = data[:FIELDS.size]
        check(zlib.crc32(meta) == U32.unpack_from(data, FIELDS.size)[0], "archive header CRC")
        magic, alg, head, size, crc = FIELDS.unpack(meta)
        coded = data[FIELDS.size + U32.size:]
        check(magic == b"ECP1" and alg == IDS[algorithm], "archive codec")
        check(size == len(coded) and crc == zlib.crc32(coded), "archive size or coded CRC")
        marker, plain_size, inverse, _ = WAL.unpack(head)
        check(marker == b"NZSTATE1" and 0 < plain_size <= LIMIT and plain_size ^ inverse == MASK,
              "decoded length bound")
        t = cpu()
        plain = codec.transform(coded, plain_size)
        transform = cpu() - t
        inspect_v1(head, plain)
        result = head + plain
    save(output, result)
    print(json.dumps({"wall_ns": time.monotonic_ns() - wall_start, "cpu_ns": cpu() - start,
                      "codec_cpu_ns": transform, "init_cpu_ns": init,
                      "VmHWM_KiB": resource.getrusage(resource.RUSAGE_SELF).ru_maxrss,
                      "codec_version": codec.version, "input_bytes": len(data),
                      "output_bytes": len(result)}))


def varint(source, pos):
    value = 0
    for i in range(10):
        byte = source[pos]
        pos += 1
        value |= (byte & 127) << (7 * i)
        if byte < 128:
            return value, pos
    raise ValueError("invalid varint")


def analyze_order(wal, values):
    head, payload = wal[:WAL.size], wal[WAL.size:]
    inspect_v1(head, payload)
    count, pos = varint(payload, 0)
    check(count == N, "one production snapshot")
    seen, seen_keys, distances = {}, set(), []
    for _ in range(count):
        variant, pos = varint(payload, pos)
        key, pos = varint(payload, pos)
        size, pos = varint(payload, pos)
        check(variant == 0 and size == WIDTH, "Put schema")
        value = payload[pos:pos + size]
        check(key not in seen_keys and values[key] == value, "typed Put key, payload")
        seen_keys.add(key)
        if value in seen:
            distances.append(pos - seen[value])
        seen[value] = pos
        pos += size
        check(payload[pos] == 0, "no TTL")
        pos += 1
    check(pos == len(payload) and len(seen_keys) == N, "full parse")
    return {"distinct_values": len(seen), "nearest_repeat_count": len(distances),
            "nearest_repeat_within_65535": sum(d <= 65535 for d in distances),
            "nearest_repeat_min_B": min(distances, default=None),
            "nearest_repeat_max_B": max(distances, default=None)}


def fixtures():
    for name, pool_size in [("independent", 64), ("same", 1), ("pool8", 8), ("pool32", 32)]:
        pool = [os.urandom(WIDTH) for _ in range(pool_size)]
        yield name, [pool[i % pool_size] for i in range(N)]
    rows = []
    for i in range(N):
        unit = (f'{{"tenant":{i % 7},"key":{i},"active":true,"type":"account"}}\n').encode()
        rows.append((unit * (WIDTH // len(unit) + 1))[:WIDTH])
    yield "structured", rows


def suite(probe, directory, trials):
    def child(*args, success=True):
        p = subprocess.run([sys.executable, __file__, "worker", *map(str, args)],
                           capture_output=True, text=True)
        if not success:
            check(p.returncode != 0, "damaged archive accepted")
            return
        p.check_returncode()
        return json.loads(p.stdout)

    def native(method, state, corpus):
        out = subprocess.check_output([probe, method, "seq", state, corpus, str(WIDTH), str(N), "1"],
                                      text=True)
        return out.strip().split("\t")

    for name, values in fixtures():
        corpus = directory / "input"
        corpus.write_bytes(b"".join(values))
        base = directory / ("v1-" + name)
        native("write", base, corpus)
        checkpoint = native("checkpoint", base, corpus)
        wal = base / "state.wal"
        raw = wal.read_bytes()
        order = analyze_order(raw, values)
        archive = directory / "archive"
        restored = directory / ("restore-" + name)
        restored.mkdir()
        dest = restored / "state.wal"
        for algorithm in IDS:
            runs = []
            for _ in range(trials):
                encoded = child("encode", algorithm, wal, archive)
                decoded = child("decode", algorithm, archive, dest)
                check(dest.read_bytes() == raw, "byte identity")
                opened = native("recover", restored, corpus)
                runs.append({"export": encoded, "restore": decoded, "open_ns": int(opened[1]),
                             "open_cpu_ns": int(opened[2]), "open_HWM_KiB": int(opened[4]),
                             "full_verify_ns": int(opened[6])})
            art = archive.read_bytes()
            def change_plain_header(over_limit):
                marker, ident, head, coded_length, stored_crc = FIELDS.unpack_from(art)
                mg, size, inverse, crc = WAL.unpack(head)
                if over_limit:
                    size = LIMIT + 1
                    inverse = MASK ^ size
                else:
                    crc ^= 1
                changed = WAL.pack(mg, size, inverse, crc)
                fields = FIELDS.pack(marker, ident, changed, coded_length, stored_crc)
                return fields + U32.pack(zlib.crc32(fields)) + art[FIELDS.size + U32.size:]

            for damaged in (art[:-1], art[:4] + bytes([art[4] ^ 1]) + art[5:],
                            art[:-1] + bytes([art[-1] ^ 1]), change_plain_header(False),
                            change_plain_header(True)):
                archive.write_bytes(damaged)
                child("decode", algorithm, archive, dest, success=False)
            print(json.dumps({"case": name, "algorithm": algorithm, "trials": runs,
                              "order": order, "raw_sha256": hashlib.sha256(raw).hexdigest(),
                              "input_sha256": hashlib.sha256(corpus.read_bytes()).hexdigest(),
                              "checkpoint_wall_ns": int(checkpoint[1]),
                              "checkpoint_cpu_ns": int(checkpoint[2]), "checkpoint_HWM_KiB": int(checkpoint[4]),
                              "damage_rejected": ["cut1", "header_bit", "coded_bit", "rechecksummed_wrong_plain_crc", "bounded_inflate"]}), flush=True)


if __name__ == "__main__":
    if len(sys.argv) > 1 and sys.argv[1] == "worker":
        worker(sys.argv[2], sys.argv[3], Path(sys.argv[4]), Path(sys.argv[5]))
    else:
        parser = argparse.ArgumentParser()
        parser.add_argument("probe")
        parser.add_argument("--workdir", required=True)
        parser.add_argument("--trials", type=int, default=3)
        args = parser.parse_args()
        with tempfile.TemporaryDirectory(dir=args.workdir) as temp:
            suite(str(Path(args.probe).resolve()), Path(temp), args.trials)
