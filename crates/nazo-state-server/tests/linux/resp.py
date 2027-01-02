"""Byte-level helpers shared by the standalone Linux service tests."""
import os
import select
import time

if not __debug__:
    raise SystemExit("Acceptance checks require Python assertions. Disable optimization.")


def address(process, timeout=5):
    # Read only the startup line. A readable pipe may contain a partial line.
    deadline = time.monotonic() + timeout
    line = bytearray()
    while not line.endswith(b"\n"):
        left = deadline - time.monotonic()
        if left <= 0 or not select.select([process.stdout], [], [], left)[0]:
            raise TimeoutError("service startup timed out")
        byte = os.read(process.stdout.fileno(), 1)
        if not byte or len(line) >= 256:
            raise RuntimeError(f"incomplete service address: {line!r}")
        line.extend(byte)
    host, port = line.decode().strip().rsplit(":", 1)
    return host, int(port)


def frame(*args):
    return b"*%d\r\n" % len(args) + b"".join(
        b"$%d\r\n" % len(arg) + arg + b"\r\n" for arg in args
    )


def reply(stream):
    line = stream.readline()
    if not line.endswith(b"\r\n"):
        raise EOFError("truncated RESP line")
    if line[:1] not in (b"$", b"*"):
        return line
    n = int(line[1:-2])
    if n == -1:
        return None
    if n < 0:
        raise ValueError("invalid RESP length")
    if line.startswith(b"*"):
        return [reply(stream) for _ in range(n)]
    data = stream.read(n)
    if len(data) != n or stream.read(2) != b"\r\n":
        raise EOFError("truncated or malformed bulk reply")
    return data
