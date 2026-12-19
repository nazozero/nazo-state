#!/usr/bin/env python3
"""Exercise full -> no-vector -> full native directories using real server binaries.

This is a correctness oracle, not a performance benchmark. The reduced binary
must preserve opaque native values and deadlines through COPY/RENAME/checkpoint,
while refusing Vector commands and RDB operations it cannot encode or decode.
Raw requests, replies, server logs and the actual binary hashes are retained.
"""
import argparse
from contextlib import closing
import hashlib
import json
from pathlib import Path
import subprocess
import time

from matrix import running
from wire import Connection, recording


def sha256(path):
    digest = hashlib.sha256()
    with path.open("rb") as source:
        for block in iter(lambda: source.read(1024 * 1024), b""):
            digest.update(block)
    return digest.hexdigest()


def require(actual, expected, context):
    if actual != expected:
        raise AssertionError((context, "expected", expected, "actual", actual))
    return actual


def rejected(reply, context, text=None):
    if reply[0] != "-" or text is not None and text not in reply[1]:
        raise AssertionError((context, "expected an error", text, reply))
    return reply


def bulk(reply):
    if reply[0] != "$" or reply[1] is None:
        raise AssertionError(("expected bulk bytes", reply))
    return bytes.fromhex(reply[1])


def info_text(reply):
    """INFO is bulk text in RESP2, and txt:-tagged verbatim text in RESP3."""
    if reply[0] == "$":
        return bulk(reply)
    if reply[0] == "=" and reply[1] is not None:
        value = bytes.fromhex(reply[1])
        if value.startswith(b"txt:"):
            return value[4:]
    raise AssertionError(("expected INFO text", reply))


def command(binary, native, mode, snapshots):
    args = [str(binary), "127.0.0.1:0", "8"]
    if native is not None:
        args += [str(native), "--appendfsync", {"write":"no", "sync":"always"}[mode]]
    return args + ["--dir", str(snapshots), "--dbfilename", "vectors.rdb"]


def native_images(probe, native, keys, directory, label):
    args = [str(probe), str(native), *keys]
    receipt = directory / f"{label}.command.json"
    receipt.write_text(json.dumps({"command": args, "complete": False}, indent=2) + "\n")
    run = subprocess.run(args, capture_output=True, timeout=10)
    (directory / f"{label}.stdout.json").write_bytes(run.stdout)
    (directory / f"{label}.stderr.log").write_bytes(run.stderr)
    receipt.write_text(json.dumps({"command": args, "complete": True,
                                   "exit_code": run.returncode}, indent=2) + "\n")
    if run.returncode != 0:
        raise AssertionError(("native image probe failed", args, run.returncode, run.stderr))
    value = json.loads(run.stdout)
    rows = value["rows"]
    require([row["key_hex"] for row in rows], [key.encode().hex() for key in keys],
            "native probe observed every requested key in order")
    return {key: {name: field for name, field in row.items() if name != "key_hex"}
            for key, row in zip(keys, rows)}


def observe(connection, key):
    return {
        "dump": connection.request("DUMP", key),
        "expiry": connection.request("PEXPIRETIME", key),
        "cardinality": connection.request("VCARD", key),
        "dimensions": connection.request("VDIM", key),
        "attributes": connection.request("VGETATTR", key, "a"),
        "query": connection.request("VSIM", key, "ELE", "a", "WITHSCORES", "WITHATTRIBS"),
    }


def failed_memory_import(binary, snapshots, directory):
    """A valid full-build RDB must fail before the reduced server publishes readiness."""
    directory.mkdir()
    args = command(binary, None, None, snapshots)
    process = subprocess.Popen(args, cwd=directory, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
    try:
        stdout, stderr = process.communicate(timeout=10)
    except subprocess.TimeoutExpired:
        process.kill()
        stdout, stderr = process.communicate()
        (directory / "stdout.bin").write_bytes(stdout)
        (directory / "server.log").write_bytes(stderr)
        raise AssertionError("no-vector Memory startup did not reject a Vector RDB")
    (directory / "stdout.bin").write_bytes(stdout)
    (directory / "server.log").write_bytes(stderr)
    if process.returncode == 0 or stdout or b"Unsupported Redis module data type" not in stderr:
        raise AssertionError(("no-vector RDB startup must fail before readiness", process.returncode,
                              stdout, stderr))
    return {"command": args, "exit_code": process.returncode,
            "stdout_hex": stdout.hex(), "stderr_hex": stderr.hex()}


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
        args = command(binary, native, mode, snapshots)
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
    args = command(full, None, None, snapshots)
    result["stages"].append({"name": "full-memory-import", "command": args})
    with running(args, memory) as port, closing(Connection(port, protocol)) as conn:
        for key, value in expected.items():
            require(observe(conn, key), value, "full Memory import of saved Vector RDB")
    require(sha256(rdb), original_rdb_hash, "positive import leaves source RDB intact")

    result["failed_memory_import"] = failed_memory_import(
        reduced, snapshots, directory / "no-vector-memory-import")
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
