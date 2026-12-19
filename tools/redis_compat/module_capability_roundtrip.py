#!/usr/bin/env python3
"""Full -> reduced -> full capability recovery using real servers and native rlibs.

This is a correctness oracle, never a benchmark. Each phase records wire replies,
binary hashes, raw native images, expiry and no-evict state. Missing module codecs
must reject RDB restore, save, startup and replication before publishing success.
"""
import argparse
from contextlib import closing
import json
from pathlib import Path
import subprocess
import time

from matrix import running
from vector_capability_roundtrip import bulk, info_text, native_images, rejected, require, sha256
from wire import Connection, recording


class TimeSeries:
    name = "timeseries"
    @staticmethod
    def kind(key):
        return "TSDB-TYPE"

    @staticmethod
    def read(key):
        return "TS.GET"

    @staticmethod
    def seed(conn, protocol):
        keys = []
        for encoding in ("compressed", "uncompressed"):
            key = "series:" + encoding
            destination = key + ":sum"
            require(conn.request("TS.CREATE", key, "ENCODING", encoding, "RETENTION", 6,
                                 "CHUNK_SIZE", 48, "DUPLICATE_POLICY", "LAST",
                                 "LABELS", "encoding", encoding), ["+", "OK"], "source series")
            require(conn.request("TS.CREATE", destination, "CHUNK_SIZE", 48), ["+", "OK"],
                    "compaction destination")
            require(conn.request("TS.CREATERULE", key, destination, "AGGREGATION", "sum", 10),
                    ["+", "OK"], "retain cross-key compaction context")
            for timestamp, value in ((1, 2), (2, 4), (11, 6), (12, 8), (21, 10)):
                require(conn.request("TS.ADD", key, timestamp, value), [":", str(timestamp)],
                        "samples span retained and expired buckets")
            keys.extend((key, destination))
        return keys

    @staticmethod
    def observe(conn, key):
        return {"get": conn.request("TS.GET", key),
                "range": conn.request("TS.RANGE", key, "-", "+"),
                "latest": conn.request("TS.RANGE", key, "-", "+", "LATEST"),
                "info": conn.request("TS.INFO", key)}

    @staticmethod
    def copied_data(data):
        # A raw COPY preserves references verbatim. TimeSeries reconciles their
        # logical owner at read time, so the new key has no matched source/rules.
        return {name: data[name] for name in ("get", "range")}

    @staticmethod
    def continue_after_recovery(conn, protocol):
        number = "+" if protocol == 2 else ","
        for encoding in ("compressed", "uncompressed"):
            key = "series:" + encoding
            require(conn.request("TS.ADD", key, 31, 12), [":", "31"], "close recovered bucket")
            require(conn.request("TS.RANGE", key + ":sum", "-", "+"),
                    ["*", [["*", [[":", str(timestamp)], [number, str(value)]]]
                           for timestamp, value in ((0, 6), (10, 14), (20, 10))]],
                    "recovered compactor keeps observations beyond source retention")


class Probabilistic:
    name = "probabilistic"
    types = {"bloom": "MBbloom--", "cuckoo": "MBbloomCF", "countmin": "CMSk-TYPE",
             "topk": "TopK-TYPE", "digest": "TDIS-TYPE"}
    readers = {"bloom": "BF.INFO", "cuckoo": "CF.INFO", "countmin": "CMS.INFO",
               "topk": "TOPK.INFO", "digest": "TDIGEST.INFO"}

    @staticmethod
    def kind(key):
        return Probabilistic.types[key.split(":")[1]]

    @staticmethod
    def read(key):
        return Probabilistic.readers[key.split(":")[1]]

    @staticmethod
    def seed(conn, protocol):
        yes = [":", "1"] if protocol == 2 else ["#", "t"]
        no = [":", "0"] if protocol == 2 else ["#", "f"]
        require(conn.request("BF.RESERVE", "prob:bloom", 0.01, 4), ["+", "OK"], "Bloom creation")
        added = conn.request("BF.MADD", "prob:bloom", b"a\x00", b"b\xff", b"a\x00")
        if added[0] != "*" or len(added[1]) != 3 or any(value not in (yes, no) for value in added[1]):
            raise AssertionError(("Bloom insertion replies", added))
        require(added[1][0], yes, "first Bloom insertion")
        require(added[1][2], no, "duplicate Bloom insertion")
        require(conn.request("BF.MEXISTS", "prob:bloom", b"a\x00", b"b\xff"),
                ["*", [yes, yes]], "Bloom keeps both binary members")
        require(conn.request("CF.RESERVE", "prob:cuckoo", 64), ["+", "OK"], "Cuckoo creation")
        for member in (b"a\x00", b"a\x00", b"b\xff"):
            require(conn.request("CF.ADD", "prob:cuckoo", member), yes, "Cuckoo counts duplicates")
        require(conn.request("CMS.INITBYDIM", "prob:countmin", 16, 3, "CELL_SIZE", 4),
                ["+", "OK"], "CountMin cell width")
        require(conn.request("CMS.INCRBY", "prob:countmin", "alpha", 5, "beta", 7),
                ["*", [[":", "5"], [":", "7"]]], "CountMin counts")
        require(conn.request("TOPK.RESERVE", "prob:topk", 3, 64, 4, 1), ["+", "OK"], "TopK creation")
        added = conn.request("TOPK.INCRBY", "prob:topk", "alpha", 9, "beta", 7, "gamma", 5, "delta", 2)
        if added[0] != "*" or len(added[1]) != 4 or any(value[0] == "-" for value in added[1]):
            raise AssertionError(("TopK insertions failed", added))
        require(conn.request("TDIGEST.CREATE", "prob:digest", "COMPRESSION", 20), ["+", "OK"], "TDigest creation")
        require(conn.request("TDIGEST.ADD", "prob:digest", 1, 2, 3, 4, 10), ["+", "OK"], "unmerged digest observations")
        return ["prob:" + kind for kind in Probabilistic.types]

    @staticmethod
    def observe(conn, key):
        kind = key.split(":")[1]
        commands = {
            "bloom": [("BF.INFO",), ("BF.MEXISTS", b"a\x00", b"b\xff", "absent")],
            "cuckoo": [("CF.INFO",), ("CF.MEXISTS", b"a\x00", b"b\xff", "absent"), ("CF.COUNT", b"a\x00")],
            "countmin": [("CMS.INFO",), ("CMS.QUERY", "alpha", "beta", "absent")],
            "topk": [("TOPK.INFO",), ("TOPK.LIST", "WITHCOUNT"),
                     ("TOPK.QUERY", "alpha", "beta", "gamma", "delta"),
                     ("TOPK.COUNT", "alpha", "beta", "gamma", "delta")],
            # DUMP ran before this observation, so the observable compression
            # counters are sampled after that existing representation update.
            "digest": [("TDIGEST.INFO",), ("TDIGEST.QUANTILE", 0, 0.5, 1),
                       ("TDIGEST.MIN",), ("TDIGEST.MAX",)],
        }[kind]
        return {command[0]: conn.request(command[0], key, *command[1:]) for command in commands}

    @staticmethod
    def copied_data(data):
        return data

    @staticmethod
    def continue_after_recovery(conn, protocol):
        yes = [":", "1"] if protocol == 2 else ["#", "t"]
        added = conn.request("BF.ADD", "prob:bloom", "continued")
        no = [":", "0"] if protocol == 2 else ["#", "f"]
        if added not in (yes, no):
            raise AssertionError(("recovered Bloom insertion failed", added))
        require(conn.request("BF.EXISTS", "prob:bloom", "continued"), yes, "recovered Bloom membership")
        require(conn.request("CF.ADD", "prob:cuckoo", "continued"), yes, "recovered Cuckoo update")
        require(conn.request("CMS.INCRBY", "prob:countmin", "alpha", 1), ["*", [[":", "6"]]], "recovered CountMin update")
        added = conn.request("TOPK.INCRBY", "prob:topk", "alpha", 1)
        if added[0] != "*" or any(value[0] == "-" for value in added[1]):
            raise AssertionError(("recovered TopK update failed", added))
        require(conn.request("TOPK.COUNT", "prob:topk", "alpha"), ["*", [[":", "10"]]], "recovered TopK count")
        require(conn.request("TDIGEST.ADD", "prob:digest", 42), ["+", "OK"], "recovered TDigest update")
        require(conn.request("TDIGEST.MAX", "prob:digest"),
                ["$", b"42".hex()] if protocol == 2 else [",", "42"], "recovered TDigest extremum")


CAPABILITIES = {TimeSeries.name: TimeSeries, Probabilistic.name: Probabilistic}


def command(binary, native, mode, snapshots):
    args = [str(binary), "127.0.0.1:0", "8"]
    if native is not None:
        args += [str(native), "--appendfsync", {"write":"no", "sync":"always"}[mode]]
    return args + ["--dir", str(snapshots), "--dbfilename", "modules.rdb"]


def failed_memory_import(binary, snapshots, directory):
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
        raise AssertionError("reduced Memory startup did not reject an unsupported module RDB")
    (directory / "stdout.bin").write_bytes(stdout)
    (directory / "server.log").write_bytes(stderr)
    if process.returncode == 0 or stdout or b"Unsupported Redis module data type" not in stderr:
        raise AssertionError(("RDB startup must fail before readiness", process.returncode, stdout, stderr))
    return {"command": args, "exit_code": process.returncode,
            "stdout_hex": stdout.hex(), "stderr_hex": stderr.hex()}


def observe(conn, capability, key):
    return {"kind": conn.request("TYPE", key), "expiry": conn.request("PEXPIRETIME", key),
            "dump": conn.request("DUMP", key), "data": capability.observe(conn, key)}


def rdb_observation(capability, value):
    """Compare RDB semantics; native recovery still requires every byte and field.

    TimeSeries RDB reconstructs the open aggregate from the source rule, without
    the destination's redundant native latest-value cache. memoryUsage reports
    that native image's length, so it can differ even with identical semantics.
    Keep the complete original reply in the report and remove only this field.
    """
    if capability is not TimeSeries:
        return value
    info = value["data"]["info"]
    if info[0] == "*" and isinstance(info[1], list) and len(info[1]) % 2 == 0:
        pairs = list(zip(info[1][::2], info[1][1::2]))
    elif info[0] == "%" and isinstance(info[1], list):
        if any(not isinstance(pair, list) or len(pair) != 2 for pair in info[1]):
            raise AssertionError(("malformed TS.INFO map", info))
        pairs = info[1]
    else:
        raise AssertionError(("expected TS.INFO array or map", info))
    memory = [field for name, field in pairs if name == ["+", "memoryUsage"]]
    if len(memory) != 1 or memory[0][0] != ":" or int(memory[0][1]) < 0:
        raise AssertionError(("expected one integer TS.INFO memoryUsage", info))
    remaining = [[name, field] for name, field in pairs if name != ["+", "memoryUsage"]]
    payload = remaining if info[0] == "%" else [field for pair in remaining for field in pair]
    return {**value, "data": {**value["data"], "info": [info[0], payload]}}


def exercise(full, reduced, full_probe, reduced_probe, capability, directory, mode, protocol, result):
    native, snapshots = directory / "native", directory / "snapshots"
    snapshots.mkdir()
    rdb = snapshots / "modules.rdb"
    deadline = time.time_ns() // 1_000_000 + 3_600_000
    result.update(mode=mode, protocol=protocol, deadline_ms=deadline, stages=[])

    def stage(label, binary, persisted=True):
        folder = directory / label
        folder.mkdir()
        args = command(binary, native if persisted else None, mode, snapshots)
        result["stages"].append({"name": label, "command": args})
        return running(args, folder)

    with stage("full-before", full) as port, closing(Connection(port, protocol)) as conn:
        keys = capability.seed(conn, protocol)
        expected = {}
        for index, key in enumerate(keys):
            require(conn.request("PEXPIREAT", key, deadline), [":", "1"], "absolute expiry")
            if index % 2 == 0:
                require(conn.request("BLESS", "SET", key, "NO-EVICT"), [":", "1"], "native no-evict metadata")
            value = observe(conn, capability, key)
            require(value["kind"], ["+", capability.kind(key)], "full native type")
            bulk(value["dump"])
            expected[key] = value
        require(conn.request("SET", "restore-target", "keep-me"), ["+", "OK"], "restore target")
        require(conn.request("PEXPIREAT", "restore-target", deadline), [":", "1"], "target expiry")
        require(conn.request("SAVE"), ["+", "OK"], "full snapshot")
        require(conn.request("NZSYNC"), ["+", "OK"], "native barrier")
    result["full_before"] = expected
    before = native_images(full_probe, native, keys, directory, "full-before-native")
    for index, (key, value) in enumerate(before.items()):
        require(value["native_type"], capability.kind(key), "raw format type")
        require(value["expires_unix_ms"], deadline, "raw native deadline")
        require(value["no_evict"], index % 2 == 0, "raw no-evict metadata")
        if not value["value_hex"]:
            raise AssertionError("empty native image")
    result["native_before"] = before
    original_hash = sha256(rdb)
    result["original_rdb_sha256"] = original_hash
    result["full_memory_import"] = {}
    with stage("full-memory-import", full, False) as port, closing(Connection(port, protocol)) as conn:
        for key, value in expected.items():
            actual = observe(conn, capability, key)
            result["full_memory_import"][key] = actual
            require(rdb_observation(capability, actual), rdb_observation(capability, value),
                    "valid full RDB import")
    result["failed_memory_import"] = failed_memory_import(
        reduced, snapshots, directory / "reduced-memory-import")
    require(sha256(rdb), original_hash, "RDB import leaves source intact")
    opened = native_images(reduced_probe, native, keys, directory, "reduced-open-native")
    require(opened, before, "reduced public Native recovery keeps each byte and deadline")
    result["native_reduced_open"] = opened

    with stage("reduced-native", reduced) as port, closing(Connection(port, protocol)) as conn:
        for key, value in expected.items():
            require(conn.request("TYPE", key), value["kind"], "opaque type")
            require(conn.request("PEXPIRETIME", key), value["expiry"], "opaque expiry")
            rejected(conn.request(capability.read(key), key), "command omitted", "unknown command")
            rejected(conn.request("GET", key), "opaque value must never alias a string", "WRONGTYPE")
            require(conn.request("COPY", key, key + ":copy"), [":", "1"], "opaque native copy")
            require(conn.request("RENAME", key + ":copy", key + ":moved"), ["+", "OK"], "opaque rename")
            require(conn.request("TYPE", key + ":moved"), value["kind"], "copied type")
            require(conn.request("PEXPIRETIME", key + ":moved"), value["expiry"], "copied expiry")
            rejected(conn.request("DUMP", key), "unsupported encoding", capability.kind(key))
            rejected(conn.request("RESTORE", "restore-target", 0, bulk(value["dump"]), "REPLACE"),
                     "unsupported decode must preserve target")
            require(conn.request("GET", "restore-target"), ["$", b"keep-me".hex()], "target unchanged")
            require(conn.request("PEXPIRETIME", "restore-target"), [":", str(deadline)], "target TTL unchanged")
        rejected(conn.request("SAVE"), "unsupported snapshot is not acknowledged")
        require(sha256(rdb), original_hash, "failed SAVE retains prior snapshot")
        for request in (("PSYNC", "?", -1), ("SYNC",)):
            with closing(Connection(port)) as replica:
                failure = rejected(replica.request(*request), "failed snapshot must not publish success", "RDB encoding of")
                if not any(capability.kind(key) in failure[1] for key in keys):
                    raise AssertionError(("snapshot failure did not identify an unavailable module", failure))
                require(replica.request("PING"), ["+", "PONG"], "failed attach keeps ordinary connection")
            if b"connected_slaves:0\r\n" not in info_text(conn.request("INFO", "REPLICATION")):
                raise AssertionError("failed snapshot registered a replica")
        require(conn.request("NZCHECKPOINT"), ["+", "OK"], "opaque native checkpoint")
        require(conn.request("NZSYNC"), ["+", "OK"], "checkpoint barrier")
    require(sha256(rdb), original_hash, "reduced run retains prior RDB")
    all_keys = keys + [key + ":moved" for key in keys]
    raw_expected = before | {key + ":moved": value for key, value in before.items()}
    checkpoint = native_images(reduced_probe, native, all_keys, directory, "reduced-checkpoint-native")
    require(checkpoint, raw_expected, "COPY/RENAME/checkpoint keeps native representation exactly")
    result["native_reduced_checkpoint"] = checkpoint
    with stage("full-after", full) as port, closing(Connection(port, protocol)) as conn:
        for key, value in expected.items():
            require(observe(conn, capability, key), value, "full semantics after reduced checkpoint")
            copied = observe(conn, capability, key + ":moved")
            # Some RDB module payloads contain the logical key; their byte image
            # legitimately changes when encoding a copied key. Native bytes do not.
            require(copied["kind"], value["kind"], "copied type after full reopen")
            require(copied["expiry"], value["expiry"], "copied expiry after full reopen")
            require(capability.copied_data(copied["data"]), capability.copied_data(value["data"]),
                    "copied opaque semantics")
            require(conn.request("EXISTS", key + ":copy"), [":", "0"], "rename removed source")
        require(conn.request("GET", "restore-target"), ["$", b"keep-me".hex()], "rejected restore survives reopen")
        require(conn.request("PEXPIRETIME", "restore-target"), [":", str(deadline)], "target TTL after reopen")
        require(conn.request("SAVE"), ["+", "OK"], "full snapshot capability restored")
        require(conn.request("NZSYNC"), ["+", "OK"], "final observation barrier")
    after = native_images(full_probe, native, all_keys, directory, "full-after-native")
    require(after, raw_expected, "full public Native recovery keeps every opaque image")
    result["native_after"] = after
    with stage("full-continued", full) as port, closing(Connection(port, protocol)) as conn:
        capability.continue_after_recovery(conn, protocol)
        require(conn.request("NZSYNC"), ["+", "OK"], "continued mutation barrier")
    result["complete"] = True


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--capability", choices=CAPABILITIES, required=True)
    parser.add_argument("--full", type=Path, required=True)
    parser.add_argument("--reduced", type=Path, required=True)
    parser.add_argument("--full-native-probe", type=Path, required=True)
    parser.add_argument("--reduced-native-probe", type=Path, required=True)
    parser.add_argument("--out", type=Path, required=True)
    matrix = [f"{mode}:{protocol}" for mode in ("write", "sync") for protocol in (2, 3)]
    parser.add_argument("--case", action="append", choices=matrix,
                        help="run this mode:protocol only; repeat to select several cases")
    args = parser.parse_args()
    selected = args.case if args.case is not None else matrix
    if len(selected) != len(set(selected)):
        parser.error("--case must not repeat the same matrix entry")
    output = args.out.resolve()
    output.mkdir(parents=True, exist_ok=False)
    binaries = {name: getattr(args, name).resolve()
                for name in ("full", "reduced", "full_native_probe", "reduced_native_probe")}
    report = {"complete": False, "capability": args.capability, "cases": [],
              "selected_cases": selected, "full_matrix": set(selected) == set(matrix),
              "sources": {name: sha256(Path(__file__).with_name(name)) for name in
                          (Path(__file__).name, "native_module_observe.rs", "vector_capability_roundtrip.py")},
              "binaries": {name: {"path": str(path), "sha256": sha256(path)}
                           for name, path in binaries.items()}}
    try:
        with recording() as requests:
            report["observations"] = requests
            for name in selected:
                mode, protocol = name.split(":")
                directory = output / f"{mode}-resp{protocol}"
                directory.mkdir()
                case = {"complete": False}
                report["cases"].append(case)
                exercise(binaries["full"], binaries["reduced"], binaries["full_native_probe"],
                         binaries["reduced_native_probe"], CAPABILITIES[args.capability],
                         directory, mode, int(protocol), case)
        report["complete"] = True
    except BaseException as error:
        report["failure"] = {"type": type(error).__name__, "message": str(error)}
        raise
    finally:
        (output / "report.json").write_text(json.dumps(report, indent=2) + "\n")


if __name__ == "__main__":
    main()
