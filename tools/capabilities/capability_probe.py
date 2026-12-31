#!/usr/bin/env python3
"""New local native-service probes; import is inert and starts no process.

All endpoints are controlled 127.0.0.1 listeners. The outer serial runner owns
the process group and deadline; this module also bounds startup, sockets and
termination, and retains each server's stdout/stderr on success or failure.
"""
from __future__ import annotations

import argparse
import binascii
from contextlib import ExitStack, closing
import json
from pathlib import Path
import re
import socket
import subprocess
import sys
import time

from run_capability_ci import ContractError, clock_source, require, save, sha256, utc


def plain(frame):
    tag, value = frame
    if tag in ("$", "="):
        return bytes.fromhex(value).decode() if value is not None else None
    if tag == ":":
        return int(value)
    if tag == ",":
        return float(value)
    if tag in ("*", "~"):
        return [plain(item) for item in value] if value is not None else None
    if tag == "%":
        return {plain(key): plain(item) for key, item in value}
    return value


class Evidence:
    def __init__(self, directory):
        self.directory, self.rows = directory, []

    def check(self, case, passed, **details):
        row = {"case": case, "passed": bool(passed), **details}
        self.rows.append(row)
        with (self.directory / "checks.jsonl").open("a") as stream:
            stream.write(json.dumps(row, sort_keys=True) + "\n")
        require(passed, case)


class Server:
    def __init__(self, binary, directory, Connection, extra=()):
        self.binary, self.directory, self.Connection = binary, directory, Connection
        self.extra, self.process, self.out, self.err = list(extra), None, None, None

    def __enter__(self):
        self.directory.mkdir(parents=True, exist_ok=False)
        self.out = (self.directory / "stdout.log").open("wb")
        self.err = (self.directory / "stderr.log").open("wb")
        command = [str(self.binary), "127.0.0.1:0", "32", *map(str, self.extra)]
        self.record = {"command": command, "started_utc": utc(), "clock_source": clock_source()}
        try:
            # Inherit the outer runner's session so its timeout owns descendants.
            self.process = subprocess.Popen(command, cwd=self.directory, stdin=subprocess.DEVNULL,
                                            stdout=self.out, stderr=self.err)
            self.record["pid"] = self.process.pid
            until = time.monotonic() + 15
            port = None
            while time.monotonic() < until:
                require(self.process.poll() is None, f"server exited during startup: {self.directory}")
                first = (self.directory / "stdout.log").read_text(errors="replace").splitlines()
                if first:
                    match = re.fullmatch(r"127\.0\.0\.1:([0-9]+)", first[0].strip())
                    require(match is not None, f"unexpected service address: {first[0]!r}")
                    port = int(match.group(1))
                    require(1 <= port <= 65535, "invalid service port")
                    break
                time.sleep(0.02)
            require(port is not None, "server did not report a bound loopback address before deadline")
            self.port = port
            self.record["endpoint"] = f"127.0.0.1:{port}"
            with closing(self.Connection(port)) as client:
                require(client.request("PING") == ["+", "PONG"], "server startup PING failed")
            save(self.directory / "process.json", self.record)
            return self
        except BaseException:
            self.__exit__(*sys.exc_info())
            raise

    def __exit__(self, *_):
        if self.process is not None:
            if self.process.poll() is None:
                self.process.terminate()
            try:
                self.process.wait(timeout=3)
            except subprocess.TimeoutExpired:
                self.process.kill()
                self.process.wait(timeout=3)
            self.record.update({"returncode": self.process.returncode, "finished_utc": utc()})
            save(self.directory / "process.json", self.record)
        if self.out:
            self.out.close()
        if self.err:
            self.err.close()


# Preserve the original catalog spelling on the wire. These two native
# management commands have always used mixed case in the frozen catalog.
CLUSTER_CATALOG_NAMES = {"search.clusterinfo": "search.CLUSTERINFO",
                         "search.clusterrefresh": "search.CLUSTERREFRESH"}


CLUSTER_CONTROLS = (("CLUSTER", "INFO"), ("ASKING",), ("READONLY",), ("READWRITE",),
                    ("SEARCH.CLUSTERINFO",), ("SEARCH.CLUSTERREFRESH",))


def cluster_catalog_surface(client, evidence, enabled, protocol):
    label = f"RESP{protocol}"
    listing = client.request("COMMAND", "LIST")
    names = plain(listing)
    evidence.check(f"{label} Cluster catalog LIST has a valid shape",
                   listing[0] == "*" and isinstance(names, list)
                   and all(isinstance(name, str) for name in names), reply=listing)
    family = sorted(name for name in names if name.startswith("cluster|"))
    evidence.check(f"{label} Cluster child commands follow service feature",
                   bool(family) == enabled, children=family)
    # The six top-level commands and one named child exercise both generated
    # metadata lookup and the filtered JSON catalog/documentation surfaces.
    for name in [command[0].lower() for command in CLUSTER_CONTROLS] + ["cluster|info"]:
        wire_name = CLUSTER_CATALOG_NAMES.get(name, name)
        present = wire_name in names
        valid = present if enabled else not any(item.lower() == name for item in names)
        evidence.check(f"{label} COMMAND LIST {name} follows service feature",
                       valid, present=present, expected_wire_name=wire_name)
        reply = client.request("COMMAND", "INFO", name)
        if enabled:
            valid = (reply[0] == "*" and isinstance(reply[1], list) and len(reply[1]) == 1
                     and reply[1][0][0] == "*" and isinstance(reply[1][0][1], list)
                     and len(reply[1][0][1]) == 10 and plain(reply[1][0][1][0]) == wire_name)
        else:
            null = ["$", None] if protocol == 2 else ["_", ""]
            valid = reply == ["*", [null]]
        evidence.check(f"{label} COMMAND INFO {name} follows service feature", valid, reply=reply)
        reply = client.request("COMMAND", "DOCS", name)
        tag = "%" if protocol == 3 else "*"
        if not enabled:
            valid = reply == [tag, []]
        elif protocol == 3:
            valid = (reply[0] == tag and isinstance(reply[1], list) and len(reply[1]) == 1
                     and plain(reply[1][0][0]) == wire_name and reply[1][0][1][0] == "%"
                     and bool(reply[1][0][1][1]))
        else:
            valid = (reply[0] == tag and isinstance(reply[1], list) and len(reply[1]) == 2
                     and plain(reply[1][0]) == wire_name and reply[1][1][0] == "*"
                     and bool(reply[1][1][1]))
        evidence.check(f"{label} COMMAND DOCS {name} follows service feature", valid, reply=reply)

    for index, command in enumerate(CLUSTER_CONTROLS):
        name = command[0]
        direct = client.request(*command)
        if enabled:
            evidence.check(f"{label} compiled {name} stays disabled in ordinary data mode",
                           direct == ["-", "ERR This instance has cluster support disabled"], reply=direct)
            continue
        evidence.check(f"{label} absent {name} is an unknown direct command",
                       direct[0] == "-" and direct[1].lower().startswith("err unknown command"), reply=direct)
        key = f"cap-ci-poison:{protocol}:{index}"
        evidence.check(f"{label} {name} transaction starts with a known value",
                       client.request("SET", key, "retained") == ["+", "OK"])
        evidence.check(f"{label} {name} MULTI starts", client.request("MULTI") == ["+", "OK"])
        queued = client.request("SET", key, "must-not-commit")
        evidence.check(f"{label} {name} native write is queued before rejection", queued == ["+", "QUEUED"], reply=queued)
        rejected = client.request(*command)
        evidence.check(f"{label} absent {name} poisons the transaction at queue time",
                       rejected == ["-", "ERR command not supported in MULTI"], reply=rejected)
        aborted = client.request("EXEC")
        evidence.check(f"{label} {name} EXEC aborts",
                       aborted[0] == "-" and aborted[1].startswith("EXECABORT"), reply=aborted)
        retained = client.request("GET", key)
        evidence.check(f"{label} {name} poisoned EXEC does not commit its earlier write",
                       retained == ["$", b"retained".hex()], reply=retained)
        evidence.check(f"{label} {name} connection survives rejection",
                       client.request("DEL", key) == [":", "1"] and client.request("PING") == ["+", "PONG"])


def catalog_probe(args, Connection, evidence):
    with Server(args.binary, args.output / "standalone", Connection) as server, closing(Connection(server.port)) as client:
        reply = client.request("COMMAND", "INFO", "CLUSTER")
        require(reply[0] == "*" and isinstance(reply[1], list) and len(reply[1]) == 1,
                "unexpected COMMAND INFO CLUSTER shape")
        present = reply[1][0] != ["$", None]
        evidence.check("Cluster catalog follows service feature", present == (args.cluster == "on"), reply=reply)
        direct = client.request("CLUSTER", "INFO")
        if args.cluster == "off":
            evidence.check("Cluster absent direct command rejects", direct[0] == "-" and "unknown command" in direct[1].lower(), reply=direct)
        else:
            evidence.check("compiled Cluster stays disabled in ordinary data mode", direct[0] == "-" and "unknown command" not in direct[1].lower(), reply=direct)
        evidence.check("ordinary data path survives Cluster probe", client.request("SET", "cap-ci", "value") == ["+", "OK"]
                       and client.request("GET", "cap-ci") == ["$", "value".encode().hex()])
        for protocol in (2, 3):
            with closing(Connection(server.port, protocol=protocol)) as endpoint:
                cluster_catalog_surface(endpoint, evidence, args.cluster == "on", protocol)
    if args.cluster == "off":
        directory = args.output / "rejected-startup"
        directory.mkdir()
        durable = directory / "must-not-exist"
        command = [str(args.binary), "127.0.0.1:0", "2", str(durable), "--appendfsync", "no", "--cluster-enabled", "yes"]
        with (directory / "stdout.log").open("wb") as out, (directory / "stderr.log").open("wb") as err:
            process = subprocess.Popen(command, cwd=directory, stdin=subprocess.DEVNULL, stdout=out, stderr=err)
            try:
                returncode = process.wait(timeout=10)
            except subprocess.TimeoutExpired:
                process.kill()
                process.wait(timeout=3)
                raise ContractError("disabled Cluster startup did not reject before deadline")
        stderr = (directory / "stderr.log").read_text(errors="replace")
        stdout = (directory / "stdout.log").read_text(errors="replace")
        save(directory / "process.json", {"command": command, "returncode": returncode})
        evidence.check("Cluster disabled startup rejects before native store creation",
                       returncode != 0 and "cluster capability is disabled" in stderr
                       and not durable.exists() and not stdout.strip(),
                       returncode=returncode, diagnostic=stderr, store_created=durable.exists(), stdout=stdout)
    else:
        with socket.socket() as reservation:
            reservation.bind(("127.0.0.1", 0))
            bus_port = reservation.getsockname()[1]
        directory = args.output / "cluster-enabled"
        extra = ["--cluster-enabled", "yes", "--cluster-port", str(bus_port),
                 "--cluster-bus-port-protected-mode", "no", "--cluster-config-file", str(directory / "nodes.conf")]
        with Server(args.binary, directory, Connection, extra) as server, closing(Connection(server.port)) as client:
            reply = client.request("CLUSTER", "ADDSLOTSRANGE", "0", "16383")
            evidence.check("compiled Cluster can claim all local slots", reply == ["+", "OK"], reply=reply)
            until = time.monotonic() + 5
            info = None
            while time.monotonic() < until:
                response = client.request("CLUSTER", "INFO")
                info = plain(response)
                if response[0] == "$" and "cluster_state:ok" in info:
                    break
                time.sleep(0.02)
            evidence.check("compiled Cluster reaches single-primary health", isinstance(info, str) and "cluster_state:ok" in info, info=info)
            evidence.check("Cluster owner serves native data", client.request("SET", "cap-ci", "value") == ["+", "OK"]
                           and client.request("GET", "cap-ci") == ["$", "value".encode().hex()])
            evidence.check("Cluster topology persisted to its configured file", (directory / "nodes.conf").is_file())
            with closing(Connection(server.port, protocol=3)) as endpoint:
                evidence.check("RESP3 Cluster owner serves native data",
                               endpoint.request("SET", "cap-ci-resp3", "value") == ["+", "OK"]
                               and endpoint.request("GET", "cap-ci-resp3") == ["$", b"value".hex()])


def choose_key(lower, upper, prefix):
    for index in range(65536):
        key = f"{prefix}:{index}"
        slot = binascii.crc_hqx(key.encode(), 0) % 16384
        if lower <= slot <= upper:
            return key, slot
    raise ContractError("could not choose a key within the declared CRC16 range")


def samples(frame, multiple):
    require(frame[0] == "*", f"expected TimeSeries RESP2 array, got {frame}")
    result = {}
    for row in plain(frame):
        require(isinstance(row, list) and len(row) == 3, f"bad TimeSeries row: {row}")
        key, labels, data = row
        require(key not in result and labels == [["suite", "cap-ci"]], f"duplicate key or wrong labels: {row}")
        values = data if multiple else [data]
        result[key] = [[int(stamp), float(value)] for stamp, value in values]
    return result


def timeseries_explicit(args, Connection, evidence):
    require(args.cluster == "off", "Explicit proof must run with service Cluster absent")
    with ExitStack() as stack:
        servers = [stack.enter_context(Server(args.binary, args.output / f"node-{index}", Connection)) for index in range(2)]
        clients = [stack.enter_context(closing(Connection(server.port))) for server in servers]
        keys = [choose_key(0, 8191, "cap-ci-a"), choose_key(8192, 16383, "cap-ci-b")]
        expected = {key: [[index + 1, float((index + 1) * 11)]] for index, (key, _) in enumerate(keys)}
        for index, client in enumerate(clients):
            evidence.check(f"node {index} has no Cluster command", client.request("COMMAND", "INFO", "CLUSTER") == ["*", [["$", None]]])
            reply = client.request("TS.ADD", keys[index][0], index + 1, (index + 1) * 11, "LABELS", "suite", "cap-ci")
            evidence.check(f"node {index} contains its own native sample", reply == [":", str(index + 1)], reply=reply, key=keys[index][0], slot=keys[index][1])
            local = samples(client.request("TS.MGET", "WITHLABELS", "FILTER", "suite=cap-ci"), False)
            evidence.check(f"node {index} starts with only its local sample", local == {keys[index][0]: expected[keys[index][0]]}, samples=local)
        for index, client in enumerate(clients):
            command = ["TIMESERIES.CLUSTERSET", "HASHFUNC", "CRC16", "NUMSLOTS", "16384",
                       "MYID", "a" if index == 0 else "b", "RANGES", "2"]
            for name, lower, upper, server in (("a", 0, 8191, servers[0]), ("b", 8192, 16383, servers[1])):
                command += ["SHARD", name, "SLOTRANGE", str(lower), str(upper), "ADDR", f"@127.0.0.1:{server.port}", "MASTER"]
            reply = client.request(*command)
            evidence.check(f"node {index} accepts Explicit topology without Cluster", reply == ["+", "OK"], reply=reply, command=command)
        for index, client in enumerate(clients):
            for command, multiple in ((["TS.MGET", "WITHLABELS", "FILTER", "suite=cap-ci"], False),
                                      (["TS.MRANGE", "-", "+", "WITHLABELS", "FILTER", "suite=cap-ci"], True)):
                result = samples(client.request(*command), multiple)
                evidence.check(f"node {index} {command[0]} merges both real native nodes", result == expected, expected=expected, samples=result)
            evidence.check(f"node {index} stays usable after Explicit RPC", client.request("PING") == ["+", "PONG"])
        for index, client in enumerate(clients):
            evidence.check(f"node {index} selects a second logical database",
                           client.request("SELECT", 1) == ["+", "OK"])
            for command in (["TS.MGET", "FILTER", "suite=cap-ci"],
                            ["TS.QUERYINDEX", "suite=cap-ci"],
                            ["TS.MRANGE", "-", "+", "FILTER", "suite=cap-ci"]):
                reply = client.request(*command)
                evidence.check(f"node {index} {command[0]} excludes remote DB 0",
                               reply == ["*", []], reply=reply)
        save(args.output / "topology.json", {"source": "Explicit", "cluster_feature": False,
                                           "nodes": [server.record for server in servers],
                                           "keys": [{"key": key, "slot": slot} for key, slot in keys], "expected": expected})


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--repo", type=Path, required=True)
    parser.add_argument("--binary", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--mode", choices=("cluster-catalog", "timeseries-explicit"), required=True)
    parser.add_argument("--cluster", choices=("on", "off"), required=True)
    args = parser.parse_args(argv)
    args.repo, args.binary, args.output = (path.resolve() for path in (args.repo, args.binary, args.output))
    args.output.mkdir(parents=True, exist_ok=True)
    require(not (args.output / "results.json").exists(), "probe output already contains a receipt")
    sys.path.insert(0, str(args.repo / "tools/redis_compat"))
    from wire import Connection, recording
    evidence = Evidence(args.output)
    report = {"schema": "nazo-capability-probe/v1", "state": "running", "mode": args.mode,
              "started_utc": utc(), "clock_source": clock_source(), "binary": str(args.binary),
              "binary_sha256": sha256(args.binary), "cluster_feature": args.cluster == "on"}
    with recording() as observations:
        try:
            if args.mode == "cluster-catalog":
                catalog_probe(args, Connection, evidence)
            else:
                timeseries_explicit(args, Connection, evidence)
            report["state"] = "passed"
        except BaseException as error:
            report["state"] = "failed"
            report["error"] = f"{type(error).__name__}: {error}"
            raise
        finally:
            report["finished_utc"] = utc()
            report["checks"] = len(evidence.rows)
            save(args.output / "wire-observations.json", observations)
            save(args.output / "results.json", report)
    print(json.dumps(report, sort_keys=True))


if __name__ == "__main__":
    main()
