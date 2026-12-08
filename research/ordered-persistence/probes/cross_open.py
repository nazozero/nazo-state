from pathlib import Path
from contextlib import contextmanager
import argparse, socket, subprocess, tempfile, time, struct, zlib, csv, sys


def wire(*a):
    a = [x if isinstance(x, bytes) else str(x).encode() for x in a]
    return b"*%d\r\n" % len(a) + b"".join(b"$%d\r\n" % len(x) + x + b"\r\n" for x in a)


def receive(f):
    line = f.readline()
    assert line.endswith(b"\r\n"), line
    head, tail = line[:1], line[1:-2]
    if head == b"$":
        n = int(tail)
        if n == -1:
            return None
        value = f.read(n)
        assert len(value) == n and f.read(2) == b"\r\n"
        return value
    if head == b"*":
        return [receive(f) for _ in range(int(tail))]
    return (head, tail)


@contextmanager
def serve(exe, d, mode):
    with socket.socket() as probe:
        probe.bind(("127.0.0.1", 0))
        port = probe.getsockname()[1]
    p = subprocess.Popen(
        [exe, f"127.0.0.1:{port}", "8", str(d), mode],
        stdout=subprocess.DEVNULL,
        stderr=subprocess.PIPE,
    )
    try:
        for _ in range(300):
            try:
                s = socket.create_connection(("127.0.0.1", port), 1)
                break
            except OSError:
                assert p.poll() is None, p.stderr.read()
                time.sleep(0.01)
        else:
            raise TimeoutError
        with s, s.makefile("rb") as f:

            def send(commands):
                s.sendall(b"".join(wire(*q) for q, e in commands))
                for q, e in commands:
                    reply = receive(f)
                    assert reply == e, (
                        q[0],
                        len(reply) if isinstance(reply, bytes) else reply,
                        e if not isinstance(e, bytes) else len(e),
                    )

            yield send
    finally:
        p.kill()
        p.wait()


def frames(d):
    data = (d / "state.wal").read_bytes()
    assert data.startswith(b"NZSTATE1")
    at, n = 8, 0
    while at < len(data):
        size, inv, crc = struct.unpack_from("<QQI", data, at)
        payload = data[at + 20 : at + 20 + size]
        assert (
            size == len(payload)
            and inv == 2**64 - 1 - size
            and zlib.crc32(payload) == crc
        )
        n += 1
        at += 20 + size
    return n, len(data)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("base")
    parser.add_argument("candidate")
    parser.add_argument("disk")
    args = parser.parse_args()
    OK = (b"+", b"OK")
    i = lambda n: (b":", str(n).encode())
    blob = bytes(range(256)) * 2048
    w = csv.writer(sys.stdout)
    w.writerow(
        [
            "mode",
            "checkpoint",
            "seed_frames",
            "new_frames",
            "pre_checkpoint_bytes",
            "after_frames",
            "after_bytes",
            "old_write_read_back_by_new",
        ]
    )
    for mode in [
        "write",
        "sync",
        "write-group",
        "sync-group",
        "write-published",
        "sync-published",
    ]:
        for cp in (False, True):
            with tempfile.TemporaryDirectory(dir=args.disk) as tmp:
                d = Path(tmp)
                with serve(
                    args.base, d, "sync" if mode.startswith("sync") else "write"
                ) as send:
                    send(
                        [
                            (
                                (
                                    "MSET",
                                    "n",
                                    "1",
                                    "bad",
                                    "x",
                                    "past",
                                    blob,
                                    "deadline",
                                    blob,
                                    "delete",
                                    "yes",
                                ),
                                OK,
                            ),
                            (("EXPIRE", "deadline", 3600), i(1)),
                            (("SET", "stale", "v", "PX", 100), OK),
                        ]
                    )
                nseed, seed_bytes = frames(d)
                time.sleep(0.12)
                with serve(args.candidate, d, mode) as send:
                    send(
                        [
                            (("INCR", "n"), i(2)),
                            (("SET", "n", "99", "NX"), None),
                            (("SET", "n", "3", "GET", "XX"), b"2"),
                            (("GETEX", "deadline", "PERSIST"), blob),
                            (("PERSIST", "deadline"), i(0)),
                            (("GETEX", "past", "PXAT", 1), blob),
                            (("GETDEL", "past"), None),
                            (("GETEX", "stale", "PERSIST"), None),
                            (
                                (
                                    "MSET",
                                    "multi",
                                    "first",
                                    "multi",
                                    "last",
                                    "other",
                                    "intact",
                                ),
                                OK,
                            ),
                            (
                                ("INCR", "bad"),
                                (b"-", b"ERR value is not an integer or out of range"),
                            ),
                            (("DEL", "delete", "delete", "missing"), i(1)),
                            (("GETDEL", "delete"), None),
                            (("SET", "other", "rejected", "NX"), None),
                            (
                                (
                                    "MGET",
                                    "n",
                                    "multi",
                                    "past",
                                    "stale",
                                    "other",
                                    "delete",
                                ),
                                [b"3", b"last", None, None, b"intact", None],
                            ),
                        ]
                    )
                    n, sz = frames(d)
                    if cp:
                        send([(("NZCHECKPOINT",), OK)])
                na, sa = frames(d)
                with serve(
                    args.base, d, "sync" if mode.startswith("sync") else "write"
                ) as send:
                    send(
                        [
                            (
                                (
                                    "MGET",
                                    "n",
                                    "multi",
                                    "past",
                                    "stale",
                                    "other",
                                    "delete",
                                    "deadline",
                                ),
                                [b"3", b"last", None, None, b"intact", None, blob],
                            ),
                            (("PTTL", "deadline"), i(-1)),
                            (("PTTL", "past"), i(-2)),
                            (("INCR", "n"), i(4)),
                            (("NZSYNC",), OK),
                        ]
                    )
                with serve(args.candidate, d, mode) as send:
                    send(
                        [
                            (("GET", "n"), b"4"),
                            (("GET", "bad"), b"x"),
                            (("GET", "other"), b"intact"),
                        ]
                    )
                w.writerow([mode, cp, nseed, n - nseed, sz, na, sa, True])
                sys.stdout.flush()


if __name__ == "__main__":
    main()
