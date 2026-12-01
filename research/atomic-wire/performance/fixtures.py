#!/usr/bin/env python3
"""Independent RESP2 state oracle and the fixed durability workload."""
import argparse
import json
import socket
import sys
import tempfile
from pathlib import Path

sys.path.insert(0, "/work/legacy/research/75-service")
from server_harness import frame, server

ROOT = Path("/work/atomic82")
BINARIES = {
    "baseline": ROOT / "build-baseline/release/nazo-state-server",
    "candidate": ROOT / "build-candidate/release/nazo-state-server",
    "redis": Path("/work/multi81/refs/redis-source/src/redis-server"),
    "valkey": Path("/work/multi81/refs/valkey-source/src/valkey-server"),
}


class Peer:
    def __init__(self, address):
        self.sock = socket.create_connection(address, timeout=12)
        self.sock.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
        self.stream = self.sock.makefile("rb")

    def close(self):
        self.stream.close()
        self.sock.close()

    def __enter__(self):
        return self

    def __exit__(self, *exc):
        self.close()

    def receive(self):
        header = self.stream.readline()
        assert header.endswith(b"\r\n"), header
        kind, body = header[:1], header[1:-2]
        if kind in (b"+", b"-"):
            return kind, body
        n = int(body)
        if kind == b":":
            return n
        if kind == b"*":
            return [self.receive() for _ in range(n)]
        assert kind == b"$", kind
        if n == -1:
            return None
        data = self.stream.read(n + 2)
        assert len(data) == n + 2 and data.endswith(b"\r\n")
        return data[:-2]

    def call(self, *args):
        self.sock.sendall(frame(*args))
        return self.receive()


OK = (b"+", b"OK")


def value(key, next_value=False):
    return (b"changed\x00\xff" if next_value else b"old\x00\xfe") + key.rjust(52, b"_")


def keys_for(index):
    return tuple(f"{role}-{index:04d}".encode() + b"\x00\xff" for role in "ab")


def prefill(peer, groups):
    for pair in groups:
        for key in pair:
            assert peer.call(b"SET", key, value(key)) == OK


def check_state(peer, groups, state):
    for pair in groups:
        for key in pair:
            expected = None if state == "deleted" else value(key, state == "changed")
            assert peer.call(b"GET", key) == expected, (key, state)


def apply(peer, groups, cell):
    acknowledgments = 0
    for a, b in groups:
        if cell == "mset2":
            assert peer.call(b"MSET", a, value(a, True), b, value(b, True)) == OK
            acknowledgments += 1
        elif cell == "set2_split":
            for key in (a, b):
                assert peer.call(b"SET", key, value(key, True)) == OK
                acknowledgments += 1
        elif cell == "del2":
            assert peer.call(b"DEL", a, b) == 2
            acknowledgments += 1
        else:
            assert cell == "del2_split"
            for key in (a, b):
                assert peer.call(b"DEL", key) == 1
                acknowledgments += 1
    return acknowledgments


def smoke(arm):
    groups = [keys_for(i) for i in range(7)]
    kind = "nazo" if arm in ("baseline", "candidate") else arm
    with server(kind, str(BINARIES[arm]), 4) as (addr, process), Peer(addr) as peer:
        prefill(peer, groups)
        check_state(peer, groups, "initial")
        a, b = groups[0]
        if arm == "baseline":
            no_mset = peer.call(b"MSET", a, value(a, True), b, value(b, True))
            assert no_mset[0] == b"-"
            check_state(peer, groups, "initial")
            no_multidel = peer.call(b"DEL", a, b)
            assert no_multidel[0] == b"-"
            check_state(peer, groups, "initial")
            assert peer.call(b"DEL", a) == 1
            assert peer.call(b"GET", a) is None
            return {"arm": arm, "backend": "memory", "mset": no_mset[1].decode(),
                    "multidel": no_multidel[1].decode(), "single_del": 1, "preserved_after_errors": 14}
        assert apply(peer, groups, "mset2") == 7
        check_state(peer, groups, "changed")
        assert apply(peer, groups, "del2") == 7
        check_state(peer, groups, "deleted")
        assert peer.call(b"DEL", a, b) == 0
        return {"arm": arm, "backend": "memory", "mset_ack": 7, "multidel_ack": 7,
                "changed_values": 14, "nil_values": 14, "missing_del": 0}


def main():
    cli = argparse.ArgumentParser()
    cli.add_argument("arms", nargs="+", choices=BINARIES)
    args = cli.parse_args()
    for arm in args.arms:
        print(json.dumps(smoke(arm), sort_keys=True), flush=True)


if __name__ == "__main__":
    main()

