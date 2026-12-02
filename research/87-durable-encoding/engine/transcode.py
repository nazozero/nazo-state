"""Offline export of a stable, closed WAL to a fresh file. Linux/POSIX research tool."""
import argparse
import os
import struct
import tempfile
import zlib
from pathlib import Path

MAGIC = {"v1": b"NZSTATE1", "f12": b"NZE87F12"}
MAX = (1 << 32) - 1
U64 = (1 << 64) - 1

def header(form, n, crc):
    if form == "v1":
        return struct.pack("<QQI", n, U64 ^ n, crc)
    tag = min(MAX,n)
    base = struct.pack("<III", tag, crc, MAX ^ tag)
    return base if tag < MAX else base + struct.pack("<QQ", n, U64 ^ n)

def frames(src, form, end):
    while src.tell() < end:
        size = 20 if form == "v1" else 12
        if end-src.tell() < size:
            return
        buf = src.read(size)
        if form == "v1":
            n, inv, crc = struct.unpack("<QQI",buf)
            if n ^ inv != U64: raise ValueError("length complement")
        else:
            tag, crc, inv = struct.unpack("<III",buf)
            if tag ^ inv != MAX: raise ValueError("tag complement")
            n = tag
            if tag == MAX:
                if end-src.tell() < 16: return
                n, inv = struct.unpack("<QQ", src.read(16))
                if n < MAX or n ^ inv != U64: raise ValueError("invalid extension")
        if n > end-src.tell(): return
        yield n, crc

def convert(source, destination, form):
    # Caller provides an immutable export or an offline source and private staging directory.
    destination = Path(destination)
    with open(source, "rb") as src, tempfile.NamedTemporaryFile(dir=destination.parent) as out:
        end = os.fstat(src.fileno()).st_size
        magic = src.read(8)
        old = next((k for k,v in MAGIC.items() if v == magic), None)
        if old is None: raise ValueError("unsupported or incomplete magic")
        out.write(MAGIC[form])
        good = 8
        count = 0
        for n,crc in frames(src,old,end):
            out.write(header(form,n,crc))
            left, actual = n,0
            while left:
                data = src.read(min(left,65536))
                if not data: raise ValueError("source changed during export")
                out.write(data); left -= len(data); actual = zlib.crc32(data,actual)
            if actual != crc: raise ValueError("payload CRC")
            good = src.tell(); count += 1
        out.flush(); os.fsync(out.fileno())
        # An existing destination is never replaced. Its name is durable after directory fsync.
        os.link(out.name, destination)
        d = os.open(destination.parent, os.O_DIRECTORY | os.O_RDONLY)
        try: os.fsync(d)
        finally: os.close(d)
    return count, end-good

if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("source"); p.add_argument("fresh_destination"); p.add_argument("format",choices=MAGIC)
    o = p.parse_args()
    count,tail = convert(o.source,o.fresh_destination,o.format)
    print(f"complete_frames={count} incomplete_tail_bytes={tail}")
