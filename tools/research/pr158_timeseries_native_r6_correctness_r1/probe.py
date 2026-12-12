#!/usr/bin/env python3
"""Two real native peers, identical commands, retained failures; no new endpoint."""
from __future__ import annotations

import argparse
import binascii
from contextlib import ExitStack, closing
import hashlib
import json
from pathlib import Path
import re
import signal
import subprocess
import sys
import time

from owned import require, save
from wire import Connection, recording


TRANSPORT_PASSWORD = "timeseries-diagnostic-transport"
VIEWER_PASSWORD = "timeseries-diagnostic-viewer"
CONTEXT_ERROR = "Can not run multi sharded command inside a multi exec, lua, or when blocking is not allowed"
REMOTE_PERMISSION = "NOPERM Multi-keys command failed. TSDB: current user doesn't have read permission to one or more keys that match the specified filter"


def digest(path):
    h = hashlib.sha256()
    with Path(path).open("rb") as stream:
        for block in iter(lambda: stream.read(1024 * 1024), b""):
            h.update(block)
    return h.hexdigest()


def choose_key(lower, upper, prefix):
    for index in range(65536):
        key = f"{prefix}:{index}"
        slot = binascii.crc_hqx(key.encode(), 0) % 16384
        if lower <= slot <= upper:
            return key, slot
    raise ValueError("could not choose the declared CRC16 range")


class Evidence:
    def __init__(self, output):
        self.output, self.rows = output, []

    def record(self, name, category, condition, **details):
        row = dict(name=name, category=category, passed=bool(condition), **details)
        self.rows.append(row)
        with (self.output / "checks.jsonl").open("a") as stream:
            stream.write(json.dumps(row, sort_keys=True) + "\n")
        return row

    def setup(self, name, condition, **details):
        self.record(name, "fixture", condition, **details)
        require(condition, name)

    def request(self, client, *words):
        return client.request(*words)


class Server:
    """Own only this direct child; the outer runner owns the inherited group."""
    def __init__(self, binary, directory):
        self.binary, self.directory = binary, directory
        self.child = self.out = self.err = None
        self.record = dict(spawn_attempted=False, pid=None, signals=[], reaped=False,
                           returncode=None, complete=False)

    def checkpoint(self):
        save(self.directory / "process.json", self.record)

    def __enter__(self):
        self.directory.mkdir(exist_ok=False)
        self.record.update(argv=[str(self.binary), "127.0.0.1:0", "32"],
                           started_unix=time.time())
        self.checkpoint()
        try:
            self.out = (self.directory / "stdout.log").open("xb")
            self.err = (self.directory / "stderr.log").open("xb")
            self.record["spawn_attempted"] = True
            self.checkpoint()
            self.child = subprocess.Popen(self.record["argv"], cwd=self.directory,
                                          stdin=subprocess.DEVNULL, stdout=self.out, stderr=self.err)
            self.record["pid"] = self.child.pid
            self.checkpoint()
            until = time.monotonic() + 15
            while time.monotonic() < until:
                require(self.child.poll() is None, "service exited before readiness")
                lines = (self.directory / "stdout.log").read_text(errors="replace").splitlines()
                if lines:
                    match = re.fullmatch(r"127\.0\.0\.1:([0-9]+)", lines[0].strip())
                    require(match is not None, "service did not report a loopback address")
                    self.port = int(match.group(1))
                    require(1 <= self.port <= 65535, "invalid port")
                    with closing(Connection(self.port)) as client:
                        require(client.request("PING") == ["+", "PONG"], "readiness PING failed")
                    self.record["endpoint"] = f"127.0.0.1:{self.port}"
                    self.checkpoint()
                    return self
                time.sleep(0.02)
            raise TimeoutError("service startup exceeded 15 seconds")
        except BaseException:
            self.__exit__(*sys.exc_info())
            raise

    def __exit__(self, *_):
        try:
            if self.child is not None:
                self.record["alive_before_stop"] = self.child.poll() is None
                for sig, seconds in ((signal.SIGTERM, 3), (signal.SIGKILL, 3)):
                    if self.child.poll() is not None:
                        break
                    self.record["signals"].append(sig.name)
                    self.child.send_signal(sig)
                    try:
                        self.child.wait(timeout=seconds)
                    except subprocess.TimeoutExpired:
                        continue
                if self.child.poll() is not None:
                    self.child.wait()
                    self.record["reaped"] = True
                self.record["returncode"] = self.child.returncode
                require(self.record["reaped"], "owned service cleanup remains unproven")
                require(self.record["alive_before_stop"] and self.record["signals"] == ["SIGTERM"]
                        and self.record["returncode"] in (0, -signal.SIGTERM),
                        "service exited unexpectedly or required teardown escalation")
            self.record["complete"] = self.child is None or self.record["reaped"]
        finally:
            self.record["finished_unix"] = time.time()
            self.checkpoint()
            if self.out is not None:
                self.out.close()
            if self.err is not None:
                self.err.close()


def canonical(command, frame):
    # Only outer shard completion order is normalized. RESP tags, labels,
    # sample order, integer timestamp strings and values remain exact.
    require(frame[0] == "*" and isinstance(frame[1], list), "expected RESP2 array")
    if command[0] == "TS.QUERYINDEX":
        require(all(row[0] == "$" and row[1] is not None for row in frame[1]), "invalid index row")
        keys = [row[1] for row in frame[1]]
    else:
        require(all(row[0] == "*" and len(row[1]) == 3 and row[1][0][0] == "$"
                    for row in frame[1]), "invalid multi-series row")
        keys = [row[1][0][1] for row in frame[1]]
    require(len(keys) == len(set(keys)), "duplicate key in a complete multi-series reply")
    return ["*", sorted(frame[1], key=repr)]


def configure(client, own, servers):
    command = ["TIMESERIES.CLUSTERSET", "HASHFUNC", "CRC16", "NUMSLOTS", "16384",
               "MYID", "a" if own == 0 else "b", "RANGES", "2"]
    for name, lower, upper, server in (("a", 0, 8191, servers[0]), ("b", 8192, 16383, servers[1])):
        command += ["SHARD", name, "SLOTRANGE", lower, upper,
                    "ADDR", f"{TRANSPORT_PASSWORD}@127.0.0.1:{server.port}", "MASTER"]
    return client.request(*command)


def lua_rejection(command, reply):
    if reply[0] != "-":
        return False
    if command[0] == "TS.QUERYINDEX":
        return (reply[1].startswith("Multi-keys command failed. ERR unknown command '")
                and "eval_ro" in reply[1].lower())
    return reply[1] == "Multi-keys command failed. ERR command not supported in MULTI"


def scenario(binary, kind, output, evidence):
    with ExitStack() as stack:
        servers = [stack.enter_context(Server(binary, output / f"node-{index}")) for index in range(2)]
        clients = [stack.enter_context(closing(Connection(server.port))) for server in servers]
        for client in clients:
            client.sock.settimeout(8)
        keys = [choose_key(0, 8191, "cap-ci-a"), choose_key(8192, 16383, "cap-ci-b")]
        exact = choose_key(8192, 16383, "cap-exact")[0]
        source, rollup = "cap-rollup-source", "cap-rollup-destination"
        stamps = [9007199254740991, 9007199254740993, 9007199254740997]
        for i, client in enumerate(clients):
            lua = client.request("COMMAND", "INFO", "EVAL_RO")
            cluster = client.request("COMMAND", "INFO", "CLUSTER")
            expected_lua = kind == "full"
            evidence.setup(f"node{i}/Lua actual command inventory", lua[0] == "*" and len(lua[1]) == 1
                           and (lua[1][0][0] == "*" if expected_lua else lua[1][0] == ["$", None]), reply=lua)
            evidence.setup(f"node{i}/Cluster inventory", cluster[0] == "*" and len(cluster[1]) == 1
                           and (cluster[1][0][0] == "*" if expected_lua else cluster[1][0] == ["$", None]), reply=cluster)
            reply = client.request("TS.ADD", keys[i][0], i + 1, (i + 1) * 11, "LABELS", "suite", "cap-ci")
            evidence.setup(f"node{i}/native sample", reply == [":", str(i + 1)], reply=reply, key=keys[i][0], slot=keys[i][1])
            evidence.setup(f"node{i}/SELECT7", client.request("SELECT", 7) == ["+", "OK"])
            evidence.setup(f"node{i}/DB7 native sample", client.request("TS.ADD", keys[i][0], i + 1,
                           (i + 1) * 111, "LABELS", "suite", "cap-ci") == [":", str(i + 1)])
            evidence.setup(f"node{i}/SELECT0", client.request("SELECT", 0) == ["+", "OK"])
        for stamp, value in zip(stamps, (42, 84, 126), strict=True):
            reply = clients[1].request("TS.ADD", exact, stamp, value, "LABELS", "kind", "exact")
            evidence.setup("exact integer native insert", reply == [":", str(stamp)], reply=reply)
        local_exact = clients[1].request("TS.RANGE", exact, "-", "+")
        expected_exact = ["*", [["*", [[":", str(stamp)], ["+", str(value)]]]
                                for stamp, value in zip(stamps, (42, 84, 126), strict=True)]]
        evidence.setup("local timestamps retain exact RESP integers", local_exact == expected_exact, reply=local_exact)
        for command in (("TS.CREATE", source), ("TS.CREATE", rollup, "LABELS", "kind", "rollup"),
                        ("TS.CREATERULE", source, rollup, "AGGREGATION", "SUM", 10), ("MULTI",)):
            evidence.setup("local compaction setup", clients[1].request(*command) == ["+", "OK"], command=command)
        for stamp, value in ((1, 2), (2, 4), (11, 6)):
            evidence.setup("local MULTI queues compaction", clients[1].request("TS.ADD", source, stamp, value)
                           == ["+", "QUEUED"], timestamp=stamp)
        committed = clients[1].request("EXEC")
        evidence.setup("local MULTI commits one ordered sample view", committed == ["*", [[":", "1"], [":", "2"], [":", "11"]]], reply=committed)
        latest = clients[1].request("TS.GET", rollup, "LATEST")
        evidence.setup("local LATEST previews open bucket", latest == ["*", [[":", "10"], ["+", "6"]]], reply=latest)
        evidence.setup("live LATEST source deadline", clients[1].request("PEXPIRE", source, 600000) == [":", "1"])
        queries = [
            ["TS.QUERYINDEX", "suite=cap-ci"],
            ["TS.MGET", "WITHLABELS", "FILTER", "suite=cap-ci"],
            ["TS.MRANGE", "-", "+", "WITHLABELS", "FILTER", "suite=cap-ci"],
            ["TS.MGET", "LATEST", "WITHLABELS", "FILTER", "kind=rollup"],
            ["TS.MRANGE", "-", "+", "LATEST", "WITHLABELS", "FILTER", "kind=rollup"],
            ["TS.MRANGE", stamps[0], stamps[-1], "WITHLABELS", "FILTER", "kind=exact"],
            ["TS.MREVRANGE", "-", "+", "COUNT", 2, "WITHLABELS", "FILTER", "kind=exact"],
        ]
        expected = []
        for n, command in enumerate(queries):
            parts = [canonical(command, client.request(*command))[1] for client in clients]
            merged = canonical(command, ["*", parts[0] + parts[1]])
            evidence.setup(f"local baseline query{n}", bool(merged[1]), command=command, expected=merged)
            expected.append(merged)
        db7 = []
        for client in clients:
            evidence.setup("DB7 baseline select", client.request("SELECT", 7) == ["+", "OK"])
            db7.extend(canonical(queries[1], client.request(*queries[1]))[1])
            evidence.setup("DB7 baseline restore", client.request("SELECT", 0) == ["+", "OK"])
        expected_db7 = canonical(queries[1], ["*", db7])
        protected = [(0, keys[0][0]), (1, keys[1][0]), (1, exact), (1, source), (1, rollup)]
        dumps = {(i, key): clients[i].request("DUMP", key) for i, key in protected}
        evidence.setup("protected source rows have actual binary DUMPs",
                       all(reply[0] == "$" and reply[1] is not None for reply in dumps.values()))
        for i, client in enumerate(clients):
            evidence.setup(f"node{i}/enable transport password", client.request("CONFIG", "SET", "requirepass", TRANSPORT_PASSWORD) == ["+", "OK"])
            evidence.setup(f"node{i}/authenticate existing control", client.request("AUTH", TRANSPORT_PASSWORD) == ["+", "OK"])
            with closing(Connection(servers[i].port)) as auth:
                denied = auth.request("PING")
                evidence.setup(f"node{i}/unauthenticated denied", denied[0] == "-" and denied[1].startswith("NOAUTH"), reply=denied)
                bad = auth.request("AUTH", "wrong-diagnostic-password")
                evidence.setup(f"node{i}/incorrect password denied", bad[0] == "-" and bad[1].startswith("WRONGPASS"), reply=bad)
                evidence.setup(f"node{i}/fresh transport authentication", auth.request("AUTH", TRANSPORT_PASSWORD) == ["+", "OK"])
            reply = configure(client, i, servers)
            evidence.setup(f"node{i}/Explicit topology", reply == ["+", "OK"], reply=reply)
        for i, client in enumerate(clients):
            for n, (command, wanted) in enumerate(zip(queries, expected, strict=True)):
                actual = client.request(*command)
                observed = canonical(command, actual) if actual[0] == "*" else actual
                evidence.record(f"node{i}/distributed query{n}", "remote-contract", observed == wanted,
                                command=command, expected=wanted, actual=actual,
                                lua_dependency_rejection=lua_rejection(command, actual))
                evidence.setup(f"node{i}/query{n} same connection PING", client.request("PING") == ["+", "PONG"])
        evidence.setup("distributed MULTI", clients[0].request("MULTI") == ["+", "OK"])
        evidence.setup("distributed query queued", clients[0].request(*queries[1]) == ["+", "QUEUED"])
        reply = clients[0].request("EXEC")
        evidence.record("distributed EXEC retains staged-context rejection", "context-contract",
                        reply == ["*", [["-", CONTEXT_ERROR]]], actual=reply)
        for client in clients:
            reply = client.request("ACL", "SETUSER", "viewer", "reset", "on", ">" + VIEWER_PASSWORD,
                                   "-@all", "%R~" + keys[0][0], "+ts.mget", "+ping")
            evidence.setup("named caller ACL installed on each peer", reply == ["+", "OK"], reply=reply)
        with closing(Connection(servers[0].port)) as viewer:
            viewer.sock.settimeout(8)
            evidence.setup("named caller authentication", viewer.request("AUTH", "viewer", VIEWER_PASSWORD) == ["+", "OK"])
            command = ["TS.MGET", "WITHLABELS", "FILTER", "suite=cap-ci"]
            reply = viewer.request(*command)
            evidence.record("transport credential does not grant named caller remote rows", "acl-contract",
                            reply == ["-", REMOTE_PERMISSION], expected=["-", REMOTE_PERMISSION], actual=reply,
                            lua_dependency_rejection=lua_rejection(command, reply))
            evidence.setup("named caller framing after error", viewer.request("PING") == ["+", "PONG"])
        for i, client in enumerate(clients):
            evidence.setup(f"node{i}/characterize SELECT7", client.request("SELECT", 7) == ["+", "OK"])
            actual = client.request(*queries[1])
            observed = canonical(queries[1], actual) if actual[0] == "*" else actual
            evidence.record(f"node{i}/selected DB7 remote namespace", "select-characterization",
                            observed == expected_db7, expected=expected_db7, actual=actual,
                            interpretation="Independent namespace characterization; not a Lua-dependency control.")
            evidence.setup(f"node{i}/restore SELECT0", client.request("SELECT", 0) == ["+", "OK"])
        for i, key in protected:
            after = clients[i].request("DUMP", key)
            evidence.record("read-only source row unchanged", "state-contract", after == dumps[(i, key)],
                            node=i, key=key, expected=dumps[(i, key)], actual=after)
        ttl = clients[1].request("PTTL", source)
        evidence.record("LATEST source deadline stays live", "state-contract", ttl[0] == ":" and 0 < int(ttl[1]) <= 600000, actual=ttl)
        for i, client in enumerate(clients):
            evidence.setup(f"node{i}/ordinary SET survives", client.request("SET", "diagnostic-ordinary", "retained") == ["+", "OK"])
            evidence.setup(f"node{i}/ordinary GET survives", client.request("GET", "diagnostic-ordinary") == ["$", b"retained".hex()])
        save(output / "topology.json", dict(keys=keys, nodes=[server.record for server in servers],
                                            source="Explicit", database_zero_contract=True))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, required=True)
    parser.add_argument("--binary-sha256", required=True)
    parser.add_argument("--kind", choices=("full", "timeseries"), required=True)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    def interrupted(_signal, _frame):
        raise KeyboardInterrupt("probe received termination")
    signal.signal(signal.SIGTERM, interrupted)
    args.output.mkdir(exist_ok=False)
    require(digest(args.binary) == args.binary_sha256, "selected normal ELF changed")
    evidence = Evidence(args.output)
    report = dict(schema="timeseries-native-peer-diagnostic/v1", kind=args.kind,
                  binary=str(args.binary.resolve()), binary_sha256=args.binary_sha256,
                  execution_complete=False, product_contract_passed=False,
                  started_unix=time.time(), socket_timeout_seconds=8,
                  fixture_passwords="public disposable test literals; no account secrets")
    save(args.output / "results.json", report)
    with recording() as observations:
        try:
            scenario(args.binary.resolve(), args.kind, args.output, evidence)
            report["execution_complete"] = True
        except BaseException as error:
            report["error"] = dict(type=type(error).__name__, message=str(error))
            raise
        finally:
            report["checks"] = len(evidence.rows)
            report["failed_checks"] = [row["name"] for row in evidence.rows if not row["passed"]]
            report["product_contract_passed"] = report["execution_complete"] and not report["failed_checks"]
            report["finished_unix"] = time.time()
            save(args.output / "wire-observations.json", observations)
            save(args.output / "results.json", report)
    # A finished diagnostic returns zero so the outer runner can retain both
    # configurations. Only that outer summary classifies the functional result.


if __name__ == "__main__":
    main()
