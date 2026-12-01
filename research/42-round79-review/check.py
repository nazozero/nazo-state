"""Round 79 functional delta. Run with a fixed source root and two release binaries."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time

args = argparse.ArgumentParser()
for name in ("source", "service", "fixture"):
    args.add_argument("--" + name, type=Path, required=True)
options = args.parse_args()
sys.path.insert(0, str(options.source.resolve() / "research/75-service/round79"))
from regress79 import batch, command, peer, server

core = min(os.sched_getaffinity(0))
ok = b"+OK\r\n"

def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()

def records(directory, sync):
    return server("nazo", options.service.resolve(), core, limit=8, directory=directory, sync=sync)

def fixture(mode, directory, deadline):
    subprocess.run([options.fixture.resolve(), mode, directory, str(deadline)],
                   check=True, stdout=subprocess.DEVNULL)

def keys_and_counts(connection):
    # Presence is known independently; byte-equal keys include an empty key and NUL.
    keys = [b""] + [b"ab\x00\xff" + bytes([i]) for i in range(1, 63)]
    present = set(keys[::2])
    assert batch(connection, [(b"SET", k, b"v") for k in keys[::2]]) == [ok] * len(present)
    rows, expected = [], []
    for n in range(1, 64):
        distinct = keys[:n]
        remaining = 63 - n
        items = distinct + [distinct[(j * 5 + 1) % n] for j in range(remaining)]
        rows.append((b"EXISTS", *items))
        expected.append(sum(k in present for k in items))
    return rows, expected

out = {}
for sync in (False, True):
    with tempfile.TemporaryDirectory() as tmp:
        directory = Path(tmp)
        secs = int(time.time()) + 3600
        seconds, millis = str(secs).encode(), str(secs * 1000).encode()
        with records(directory, sync) as (address, _), peer(address) as c:
            assert command(c, b"SET", b"epoch", b"v", b"EXAT", seconds) == ok
            rows, expected = keys_and_counts(c)
            before = digest(directory / "state.wal") if sync else None
            assert batch(c, rows) == expected
            assert batch(c, [(b"PEXPIREAT", b"epoch", millis, flag) for flag in (b"GT", b"LT")]) == [0, 0]
            if sync:
                assert digest(directory / "state.wal") == before
            value = bytes(range(256)) * 2048
            assert command(c, b"SET", b"exact-limit", value) == ok
            assert command(c, b"GETDEL", b"exact-limit") == value
            assert command(c, b"GETDEL", b"exact-limit") is None
        if sync:
            with records(directory, True) as (address, _), peer(address) as c:
                assert command(c, b"GET", b"epoch") == b"v"
                assert batch(c, [(b"PEXPIREAT", b"epoch", millis, flag) for flag in (b"GT", b"LT")]) == [0, 0]
                plus = str(secs * 1000 + 1).encode()
                assert command(c, b"PEXPIREAT", b"epoch", plus, b"GT") == 1
                assert command(c, b"EXPIREAT", b"epoch", seconds, b"LT") == 1
        out["sync" if sync else "memory"] = {
            "exists_multiplicities_checked": len(rows),
            "distinct_key_counts": [1, 63], "arguments_per_exists": 63,
            "cross_unit_equal_gt_lt": [0, 0], "getdel_roundtrip_bytes": len(value),
        }
        if sync:
            out["sync"]["wal_sha256_before_and_after_read_only_commands"] = before
            out["sync"]["reopen_equal_and_adjacent"] = [0, 0, 1, 1]

with tempfile.TemporaryDirectory() as tmp:
    directory = Path(tmp)
    target = (int(time.time()) + 3600) * 1000
    fixture("seed", directory, target)
    before = digest(directory / "state.wal")
    with records(directory, True) as (address, _), peer(address) as c:
        replies = batch(c, [(b"SET", b"large", b"v", b"NX", b"GET"),
                            (b"GETDEL", b"large"), (b"STRLEN", b"large")])
        assert replies == [b"-ERR value exceeds service limit\r\n"] * 2 + [524289]
    assert digest(directory / "state.wal") == before
    fixture("verify", directory, target)
    with records(directory, True) as (address, _), peer(address) as c:
        assert batch(c, [(b"SET", b"large", b"replacement"),
                         (b"PTTL", b"large"), (b"GET", b"large")]) == [ok, -1, b"replacement"]
    with records(directory, True) as (address, _), peer(address) as c:
        assert command(c, b"GETDEL", b"large") == b"replacement"

out["native"] = {"rejected_old_bytes": 524289, "nx_get_and_getdel_preserved_value_and_exact_deadline": True,
                 "wal_sha256_before_and_after_refusal": before,
                 "plain_set_replacement_survived_reopen": True}
out["release_service_sha256"] = digest(options.service)
print(json.dumps(out, indent=2, sort_keys=True))
