"""Independent wire writer for ordinary WAL byte keys; exercise error and cut precedence."""
import os
import struct
import subprocess
import sys
import tempfile
import zlib
from pathlib import Path

ORIGINAL, CANDIDATE = sys.argv[1:3]
PRODUCTION = "--production" in sys.argv[3:]
MAGIC = b"NZSTATE1"
MASK = 2**64 - 1

def uint(n):
    a = bytearray()
    while n >= 128:
        a.append(128 | (n & 127))
        n >>= 7
    return bytes(a) + bytes([n])

def byte_string(s):
    return uint(len(s)) + s

def key(i):
    return byte_string(i.to_bytes(8, "little"))

def put(i, value):
    return b"\0" + key(i) + byte_string(value) + b"\0"

def delete(i):
    return b"\1" + key(i)

def edit(i, start, value):
    return b"\3" + key(i) + uint(start) + byte_string(value)

def raw(body):
    return struct.pack("<QQI", len(body), len(body) ^ MASK, zlib.crc32(body)) + body

def frame(*ops):
    return raw(uint(len(ops)) + b"".join(ops))

def checksum(state):
    h = 0xcbf29ce484222325
    for i in range(32):
        v = state.get(i)
        h = ((h ^ (MASK if v is None else len(v))) * 0x100000001b3) & MASK
        for b in v or b"":
            h = ((h ^ b) * 0x100000001b3) & MASK
    return str(h)

def call(binary, mode, path, data):
    filename = path / "state.wal"
    filename.write_bytes(data)
    result = subprocess.run([binary, "open", path, "adjacent"], env={**os.environ, "NAZO_WAL_ABLATION":mode}, capture_output=True, text=True)
    observation = result.stdout.strip().split(",")[-1] if result.returncode == 0 else result.stderr.strip()
    return result.returncode, observation, filename.stat().st_size

def main():
    segments = [
        (frame(put(0, b"abc"),put(1,b"d")), {0:b"abc",1:b"d"}),
        (frame(put(0,b"zzz")), {0:b"zzz",1:b"d"}),
        (frame(edit(0,1,b"k")), {0:b"zkz",1:b"d"}),
        (frame(delete(0),put(0,b"f")), {0:b"f",1:b"d"}),
        (frame(delete(1)), {0:b"f"}),
    ]
    data = MAGIC + b"".join(f for f,_ in segments)
    checks = 0
    with tempfile.TemporaryDirectory() as tmp:
        directory = Path(tmp)
        oracle = call(ORIGINAL, "assert-active", directory, MAGIC)
        active = call(CANDIDATE, "assert-active", directory, MAGIC)
        if PRODUCTION:
            assert oracle == active and Path(ORIGINAL).read_bytes()!=Path(CANDIDATE).read_bytes()
        else:
            assert oracle[0] == 0 and active[0] != 0 and "physical mechanism study marker" in active[1], (oracle,active)
        def cross(wire, expected=None, error=False):
            nonlocal checks
            ref = call(ORIGINAL, "", directory, wire)
            if expected is not None:
                assert ref == expected, (ref, expected)
            if error:
                assert ref[0] != 0, ref
            for mode in (("production",) if PRODUCTION else ("capacity", "scalar8", "scalar", "run", "fold")):
                result = call(CANDIDATE, mode, directory, wire)
                assert result == ref, (mode, result, ref)
            checks += 1
        for n in range(len(data)+1):
            if n < len(MAGIC):
                cross(data[:n], error=True)
                continue
            end, state = len(MAGIC), {}
            for f,s in segments:
                if end + len(f) <= n:
                    end += len(f)
                    state = s
                else:
                    break
            cross(data[:n], (0, checksum(state), end))
        # An invalid field dependency remains an error even with a later overwrite.
        bad_edit = frame(edit(3,999,b"x"))
        good = frame(put(3,b"abc"))
        bad_syntax = raw(b"\1\xff\xff\xff\xff\xff\xff")
        bad_crc = bytearray(good)
        bad_crc[16] ^= 1
        bad_header = bytearray(good)
        bad_header[8] ^= 1
        for first in (bad_edit, bad_syntax, bytes(bad_crc), bytes(bad_header)):
            for later in (good, bad_edit, bytes(bad_header), bytes(bad_crc)):
                cross(MAGIC + good + first + later + good, error=True)
        for val in (bytes(256*1024-50), bytes(256*1024), bytes(512*1024)):
            end = frame(put(3,val)) + good
            cross(MAGIC + end, (0, checksum({3:b"abc"}), len(MAGIC)+len(end)))
        expired = put(3,b"abc")[:-1] + bytes([1]) + uint(1) + uint(0)
        renew = bytes([5]) + key(3) + uint(3) + bytes([0])
        pad = frame(put(7,b"t")) * 257
        for suffix,last in [(b"",b"abc"),(frame(edit(3,1,b"q")),b"aqc"),(good,b"abc"),(frame(delete(3)),None)]:
            wire = MAGIC + frame(expired) + pad + frame(renew) + pad + suffix
            state = {7:b"t"}
            if last is not None: state[3] = last
            cross(wire, (0, checksum(state), len(wire)))
        # Buffered and streamed decoders must preserve diagnostic precedence at both limits.
        for size in (65535,65536,65537,70000,262143,262144,262145):
            def padded(prefix, trailer):
                n = size
                while True:
                    data = uint(prefix) + put(0, bytes(n)) + trailer
                    if len(data) == size: return data
                    n += size - len(data)
            for payload in (padded(1,b"0"),padded(2,b"")):
                cross(MAGIC + raw(payload), error=True)
        prime = frame(put(0,bytes(300000)))
        long = put(0,bytes(110000))
        for payload in (uint(1)+long+b"X", uint(2)+long, uint(2)+edit(9,999,b"x")+long, uint(2)+edit(9,999,b"x")+long+b"X"):
            cross(MAGIC+prime+raw(payload),error=True)
        # Large streamed frames, a dependent edit and a torn suffix exercise the ordinary fallback.
        large = [bytes([i])*70000 for i in range(32)]
        full = b"".join(frame(put(i,v)) for i,v in enumerate(large))
        for tail, state in [(b"",dict(enumerate(large))), (frame(edit(3,0,b"X")),{**dict(enumerate(large)),3:b"X"+large[3][1:]}), (frame(delete(3)),{i:v for i,v in enumerate(large) if i!=3})]:
            wire = MAGIC + full + tail
            cross(wire+b"partial", (0,checksum(state),len(wire)))
        for prefix in (255,256,257):
            wire = MAGIC + good*prefix + frame(edit(3,1,b"Q"))
            cross(wire, (0, checksum({3:b"aQc"}), len(wire)))
    print(f"{checks} inputs, each checked against original and selected treatment(s)")

if __name__ == "__main__":
    main()
