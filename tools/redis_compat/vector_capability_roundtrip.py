#!/usr/bin/env python3
"""Exercise full -> no-vector -> full native directories using real server binaries.

This is a correctness oracle, not a performance benchmark. The reduced binary
must preserve opaque native values and deadlines through COPY/RENAME/checkpoint,
while refusing Vector commands and RDB operations it cannot encode or decode.
Raw requests, replies, server logs and the actual binary hashes are retained.
"""
import argparse
from contextlib import closing
import json
from pathlib import Path
import time

from capability_support import (bulk, command, failed_memory_import, info_text, native_images,
                                rejected, require, sha256)
from matrix import running
from wire import Connection, recording


def observe(connection, key):
    return {
        "dump": connection.request("DUMP", key),
        "expiry": connection.request("PEXPIRETIME", key),
        "cardinality": connection.request("VCARD", key),
        "dimensions": connection.request("VDIM", key),
        "attributes": connection.request("VGETATTR", key, "a"),
        "query": connection.request("VSIM", key, "ELE", "a", "WITHSCORES", "WITHATTRIBS"),
    }


def exercise(full, reduced, full_probe, reduced_probe, directory, mode, protocol, result):
    native = directory / "native"
    snapshots = directory / "snapshots"
    snapshots.mkdir()
    rdb = snapshots / "vectors.rdb"
    deadline = time.time_ns() // 1_000_000 + 3_600_000
    expected = {}
    result.update(mode=mode, protocol=protocol, deadline_ms=deadline, stages=[])

    def stage(label, binary):
        path = directory / label
        path.mkdir()
        args = command(binary, native, mode, rdb)
        result["stages"].append({"name": label, "command": args})
        return running(args, path)

    with stage("full-before", full) as port, closing(Connection(port, protocol)) as conn:
        for label, quantization in (("float", ["NOQUANT"]), ("q8", []), ("binary", ["BIN"])):
            key = "vector:" + label
            yes = [":", "1"] if protocol == 2 else ["#", "t"]
            require(conn.request("VADD", key, "VALUES", 3, 1, 0, -1, "a", *quantization,
                                 "SETATTR", '{"rank":7}'), yes, "insert first vector")
            require(conn.request("VADD", key, "VALUES", 3, 0, 1, 0, "b", *quantization),
                    yes, "insert second vector")
            require(conn.request("PEXPIREAT", key, deadline), [":", "1"], "set absolute expiry")
            value = observe(conn, key)
            require(value["expiry"], [":", str(deadline)], "observe absolute expiry")
            require(value["cardinality"], [":", "2"], "observe cardinality")
            require(value["dimensions"], [":", "3"], "observe dimensions")
            require(bulk(value["attributes"]), b'{"rank":7}', "observe attributes")
            bulk(value["dump"])
            expected[key] = value
        require(conn.request("SET", "restore-target", "keep-me"), ["+", "OK"], "create restore target")
        require(conn.request("PEXPIREAT", "restore-target", deadline), [":", "1"], "target expiry")
        require(conn.request("SAVE"), ["+", "OK"], "full RDB snapshot")
        require(conn.request("NZSYNC"), ["+", "OK"], "native barrier before reopen")
    result["full_before"] = expected
    keys = list(expected)
    native_before = native_images(full_probe, native, keys, directory, "full-before-native")
    for value in native_before.values():
        require(value["expires_unix_ms"], deadline, "raw native deadline before reduced recovery")
        if not value["value_hex"]:
            raise AssertionError("native probe returned an empty vector image")
    result["native_before"] = native_before
    original_rdb_hash = sha256(rdb)
    result["original_rdb_sha256"] = original_rdb_hash

    # Confirm that the saved image is valid independently of native recovery.
    memory = directory / "full-memory-import"
    memory.mkdir()
    args = command(full, None, None, rdb)
    result["stages"].append({"name": "full-memory-import", "command": args})
    with running(args, memory) as port, closing(Connection(port, protocol)) as conn:
        for key, value in expected.items():
            require(observe(conn, key), value, "full Memory import of saved Vector RDB")
    require(sha256(rdb), original_rdb_hash, "positive import leaves source RDB intact")

    result["failed_memory_import"] = failed_memory_import(
        command(reduced, None, None, rdb), directory / "no-vector-memory-import",
        b"Unsupported Redis module data type")
    require(sha256(rdb), original_rdb_hash, "rejected import leaves source RDB intact")
    native_reduced_open = native_images(reduced_probe, native, keys, directory, "reduced-open-native")
    require(native_reduced_open, native_before, "no-vector public Native recovery retains exact images")
    result["native_reduced_open"] = native_reduced_open

    with stage("no-vector-native", reduced) as port, closing(Connection(port, protocol)) as conn:
        for key, value in expected.items():
            require(conn.request("TYPE", key), ["+", "vectorset"], "opaque native type survives")
            require(conn.request("PEXPIRETIME", key), value["expiry"], "opaque native expiry survives")
            rejected(conn.request("VCARD", key), "Vector command omitted", "unknown command")
            require(conn.request("COPY", key, key + ":copy"), [":", "1"], "opaque native copy")
            require(conn.request("RENAME", key + ":copy", key + ":moved"), ["+", "OK"],
                    "opaque native rename")
            require(conn.request("TYPE", key + ":moved"), ["+", "vectorset"], "copied native type")
            require(conn.request("PEXPIRETIME", key + ":moved"), value["expiry"], "copied deadline")
            rejected(conn.request("DUMP", key), "unsupported RDB encoding", "vectorset")
            rejected(conn.request("RESTORE", "restore-target", 0, bulk(value["dump"]), "REPLACE"),
                     "unsupported RDB decode must keep the destination")
            require(conn.request("GET", "restore-target"), ["$", b"keep-me".hex()], "restore target kept")
            require(conn.request("PEXPIRETIME", "restore-target"), [":", str(deadline)], "target TTL kept")

        rejected(conn.request("SAVE"), "unsupported snapshot is not acknowledged")
        require(sha256(rdb), original_rdb_hash, "failed SAVE preserves the previous RDB")
        # A fresh PSYNC requires a snapshot. Failure must be the first reply,
        # with neither a FULLRESYNC/CONTINUE header nor a registered replica.
        for request in (("PSYNC", "?", -1), ("SYNC",)):
            with closing(Connection(port)) as replica:
                rejected(replica.request(*request), "failed snapshot cannot be replication success", "vectorset")
                require(replica.request("PING"), ["+", "PONG"], "failed attach retains ordinary connection")
            info = info_text(conn.request("INFO", "REPLICATION"))
            if b"connected_slaves:0\r\n" not in info:
                raise AssertionError(("failed attach registered a replica", info))
        require(conn.request("NZCHECKPOINT"), ["+", "OK"], "checkpoint opaque native bytes")
        require(conn.request("NZSYNC"), ["+", "OK"], "native barrier after opaque checkpoint")
    require(sha256(rdb), original_rdb_hash, "reduced run leaves old RDB intact")
    all_keys = keys + [key + ":moved" for key in keys]
    native_expected = native_before | {key + ":moved": value for key, value in native_before.items()}
    native_reduced_checkpoint = native_images(
        reduced_probe, native, all_keys, directory, "reduced-checkpoint-native")
    require(native_reduced_checkpoint, native_expected,
            "no-vector COPY/RENAME/checkpoint retains each native byte and deadline")
    result["native_reduced_checkpoint"] = native_reduced_checkpoint

    with stage("full-after", full) as port, closing(Connection(port, protocol)) as conn:
        for key, value in expected.items():
            require(observe(conn, key), value, "original native bytes and behavior after reduced checkpoint")
            require(observe(conn, key + ":moved"), value, "copied native bytes and behavior after reopen")
            require(conn.request("EXISTS", key + ":copy"), [":", "0"], "rename removed source")
        require(conn.request("GET", "restore-target"), ["$", b"keep-me".hex()], "failed restore remains harmless")
        require(conn.request("PEXPIRETIME", "restore-target"), [":", str(deadline)], "restore target TTL after reopen")
        require(conn.request("SAVE"), ["+", "OK"], "full snapshot after capability restoration")
        require(conn.request("NZSYNC"), ["+", "OK"], "final native barrier")
    native_after = native_images(full_probe, native, all_keys, directory, "full-after-native")
    require(native_after, native_expected, "full public Native recovery retains every opaque image")
    result["native_after"] = native_after
    result["complete"] = True


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--full", type=Path, required=True)
    parser.add_argument("--without-vector", type=Path, required=True)
    parser.add_argument("--full-native-probe", type=Path, required=True)
    parser.add_argument("--without-vector-native-probe", type=Path, required=True)
    parser.add_argument("--out", type=Path, required=True)
    matrix = [f"{mode}:{protocol}" for mode in ("write", "sync") for protocol in (2, 3)]
    parser.add_argument("--case", action="append", choices=matrix,
                        help="run only this mode:protocol; repeat to select several cases")
    args = parser.parse_args()
    selected = args.case if args.case is not None else matrix
    if len(selected) != len(set(selected)):
        parser.error("--case must not repeat the same matrix entry")
    full, reduced, output = args.full.resolve(), args.without_vector.resolve(), args.out.resolve()
    full_probe, reduced_probe = args.full_native_probe.resolve(), args.without_vector_native_probe.resolve()
    output.mkdir(parents=True, exist_ok=False)
    report = {"complete": False, "selected_cases": selected, "full_matrix": set(selected) == set(matrix),
              "script_sha256": sha256(Path(__file__)),
              "full": {"path": str(full), "sha256": sha256(full)},
              "without_vector": {"path": str(reduced), "sha256": sha256(reduced)},
              "full_native_probe": {"path": str(full_probe), "sha256": sha256(full_probe)},
              "without_vector_native_probe": {"path": str(reduced_probe), "sha256": sha256(reduced_probe)},
              "sources": {name: sha256(Path(__file__).with_name(name)) for name in
                          (Path(__file__).name, "native_observe.rs", "capability_support.py")},
              "probe_source_sha256": sha256(Path(__file__).with_name("native_vector_observe.rs")),
              "cases": []}
    try:
        with recording() as requests:
            report["observations"] = requests
            for name in selected:
                mode, protocol = name.split(":")
                protocol = int(protocol)
                directory = output / f"{mode}-resp{protocol}"
                directory.mkdir()
                case = {"complete": False}
                report["cases"].append(case)
                exercise(full, reduced, full_probe, reduced_probe, directory, mode, protocol, case)
        report["complete"] = True
    except BaseException as error:
        report["failure"] = {"type": type(error).__name__, "message": str(error)}
        raise
    finally:
        (output / "report.json").write_text(json.dumps(report, indent=2) + "\n")


if __name__ == "__main__":
    main()
