"""Exercise old/new executables against the same ordinary WAL, including a crossed deadline."""
from contextlib import contextmanager
from hashlib import sha256
from pathlib import Path
import socket
import struct
import subprocess
import sys
import tempfile
import time


@contextmanager
def opened(exe, directory, compact=False):
    args = [exe, "127.0.0.1:0", "2", str(directory), "write"]
    with subprocess.Popen(args + (["--compact-wal"] if compact else []),
                          stdout=subprocess.PIPE, stderr=subprocess.PIPE) as p:
        try:
            line = p.stdout.readline()
            if not line:
                raise RuntimeError(p.stderr.read().decode())
            with socket.create_connection(("127.0.0.1", int(line.strip().split(b":")[-1])), 5) as s, s.makefile("rb") as f:
                def command(*args):
                    parts = [str(a).encode() if not isinstance(a, bytes) else a for a in args]
                    s.sendall(b"*%d\r\n" % len(parts) + b"".join(b"$%d\r\n" % len(x)+x+b"\r\n" for x in parts))
                    line = f.readline().rstrip(b"\r\n")
                    if line == b"$-1":
                        return None
                    if line.startswith(b"$"):
                        data = f.read(int(line[1:]))
                        assert f.read(2) == b"\r\n"
                        return data
                    return line
                yield command
        finally:
            p.kill()
            p.wait()


def rejected(exe, d):
    path = d / "state.wal"
    before = path.read_bytes()
    r = subprocess.run([exe, "127.0.0.1:0", "1", str(d), "write"], capture_output=True, timeout=5)
    assert r.returncode and not r.stdout and path.read_bytes() == before, r
    return sha256(before).hexdigest()


old, candidate = sys.argv[1:]
# Isolate tag 5 as the first unknown record; no preceding tag 2 can mask its behavior.
with tempfile.TemporaryDirectory() as root:
    d = Path(root)
    with opened(old, d) as cmd:
        assert cmd("SET", "k", bytes(256), "PX", 86400000) == b"+OK"
    with opened(candidate, d, compact=True) as cmd:
        assert cmd("PERSIST", "k") == b":1"
        assert cmd("NZSYNC") == b"+OK"
    wal = (d / "state.wal").read_bytes()
    first_length = struct.unpack_from("<Q", wal, 8)[0]
    # One op, tag 5, one-byte key, actual body length 256, permanent deadline.
    assert wal[8 + 20 + first_length + 20:] == bytes([1, 5, 1, ord("k"), 0x80, 0x02, 0])
    assert rejected(old, d) == sha256(wal).hexdigest()

with tempfile.TemporaryDirectory() as root:
    d = Path(root)
    wal = d / "state.wal"
    body = bytes(range(256)) * 300
    with opened(old, d) as cmd:
        for key in ("expired", "persistent", "extended"):
            assert cmd("SET", key, body) == b"+OK"
        assert cmd("NZSYNC") == b"+OK"
    early = time.time_ns() // 1_000_000 + 1500
    later = early + 86400000
    with opened(candidate, d, compact=True) as cmd:
        for key in ("expired", "persistent", "extended"):
            assert cmd("PEXPIREAT", key, early) == b":1"
        assert cmd("PERSIST", "persistent") == b":1"
        assert cmd("PEXPIREAT", "extended", later) == b":1"
        assert cmd("NZSYNC") == b"+OK"
    image = wal.read_bytes()
    pos, tags, fields = 8, [], []
    while pos != len(image):
        n = struct.unpack_from("<Q", image, pos)[0]
        fields.append(pos)
        tags.append(image[pos+21])
        pos += 20+n
    assert tags == [0, 0, 0, 2, 2, 2, 5, 5], tags
    assert rejected(old, d) == sha256(image).hexdigest()

    # A torn compact frame must leave the fully written prior prefix readable by both versions.
    with tempfile.TemporaryDirectory() as tmp:
        scratch = Path(tmp)
        other = scratch / "state.wal"
        other.write_bytes(image[:fields[4]-1])
        with opened(candidate, scratch) as cmd:
            assert cmd("GET", "expired") == body and cmd("PTTL", "expired") == b":-1"
        assert other.read_bytes() == image[:fields[3]]
        with opened(old, scratch) as cmd:
            assert cmd("GET", "persistent") == body
        # A corrupted checksum on a complete compact record may never turn into a truncation.
        corrupt = bytearray(image[:fields[4]])
        corrupt[fields[3]+16] ^= 0x80
        other.write_bytes(corrupt)
        rejected(candidate, scratch)

    time.sleep(max(0, (early+10)/1000-time.time()))
    with opened(candidate, d) as cmd:
        assert cmd("GET", "expired") is None
        assert cmd("GET", "persistent") == body and cmd("PTTL", "persistent") == b":-1"
        assert cmd("GET", "extended") == body and int(cmd("PTTL", "extended")[1:]) > 0
        assert cmd("NZCHECKPOINT") == b"+OK"
    with opened(old, d) as cmd:
        assert cmd("GET", "expired") is None
        assert cmd("GET", "persistent") == body and cmd("PTTL", "persistent") == b":-1"
        assert cmd("GET", "extended") == body and int(cmd("PTTL", "extended")[1:]) > 0
    print("complete unknown frame rejected without change; torn prefix, checksum failure, expiry crossing and checkpoint downgrade verified")
