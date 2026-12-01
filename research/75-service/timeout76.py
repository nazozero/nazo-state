#!/usr/bin/env python3
"""Run deadline and overload checks without interfering with timed panels."""
import argparse
import contextlib
import fcntl
import json
from pathlib import Path
import socket
import time

from check76 import client, rss_pss
from panel75 import LOCK
from server_harness import frame, server


def main():
    p = argparse.ArgumentParser()
    p.add_argument("--nazo", type=Path, required=True)
    p.add_argument("--core", type=int, required=True)
    args = p.parse_args()
    with open(LOCK, "a") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        with server("nazo", args.nazo, args.core, 20) as (addr, proc), client(addr) as cl, contextlib.ExitStack() as stack:
            blob = b"b" * 524288
            assert cl.set(b"many", blob)
            base = rss_pss(proc.pid)
            readers = []
            for i in range(8):
                s = stack.enter_context(socket.socket())
                s.settimeout(2)
                s.setsockopt(socket.SOL_SOCKET, socket.SO_RCVBUF, 8192)
                s.connect(addr)
                s.sendall(frame(b"GET", b"many") * 32 + frame(b"SET", f"sentinel-{i}".encode(), b"bad"))
                readers.append(s)
            stalled = stack.enter_context(socket.create_connection(addr, 2))
            stalled.sendall(b"*2\r\n$3\r\nGET\r\n$16\r\nhi")
            time.sleep(0.35)
            peak = rss_pss(proc.pid)
            assert peak["Pss"] - base["Pss"] <= 9000, (base, peak)
            for i in range(8):
                assert cl.get(f"sentinel-{i}".encode()) is None
            assert cl.ping()
            time.sleep(10.35)
            assert stalled.recv(1) == b""
            assert cl.ping()
            for i, s in enumerate(readers):
                assert cl.get(f"sentinel-{i}".encode()) is None
                # Receive what already reached TCP, then EOF without the SET ACK.
                stream = bytearray()
                while part := s.recv(65536):
                    stream.extend(part)
                    assert len(stream) < 16 * 1024 * 1024
                assert stream and not stream.endswith(b"+OK\r\n")
            reclaimed = rss_pss(proc.pid)
    print(json.dumps({"slow_readers": 8, "attempted_reply_bytes": 8 * 32 * len(blob),
                      "partial_request_timed_out": True, "stalled_output_timed_out": True,
                      "unexecuted_sentinels": 8, "healthy_connection": True,
                      "base_kib": base, "slow_kib": peak, "post_kib": reclaimed}, sort_keys=True))


if __name__ == "__main__":
    main()
