#!/usr/bin/env python3
"""Small, finite Search KNN regression on three real local Nazo primaries.

Example (run only after the session owner has scheduled shared resources):
  python3 cluster_oracle.py --parent /path/to/frozen/server \
      --candidate /path/to/candidate/server --output /path/to/new/evidence

This is a correctness fixture, not a benchmark or a Redis compatibility matrix.
FLAT uses an independent binary32 L2 document oracle. Its contract is local
distance/sequence/key top-K, followed by coordinator distance/key top-K. These
two stages are deliberately observable in the filtered tie case. JSON points
are reduced to one minimum distance per document before either stage.

HNSW, and optional SVS-VAMANA, check returned fields and parent/candidate
equivalence only. A 64-point search window exceeds every local fixture graph;
that does not establish an exact-search guarantee for either ANN algorithm.
Fresh parent clusters and repeated ANN queries expose observed instability;
ANN differences are retained and are never automatically called regressions.

Only public commands are sent. The script manages only its own child PIDs and
six newly allocated loopback ports at a time. Runs are sequential. The output
directory must be new; logs, data, configuration, replies and failures remain.
No compilation, resource-lock acquisition, load generation, or restart test is
performed. Storage-mode selection alone is not a durability/recovery claim.
"""

import argparse
import binascii
from contextlib import ExitStack
from copy import deepcopy
import datetime
import hashlib
import json
import math
import os
from pathlib import Path
import platform
import struct
import subprocess
import sys
import time
import traceback


REPO = Path(__file__).resolve().parents[2]
HELPERS = REPO / "tools" / "redis_compat"
sys.dont_write_bytecode = True
sys.path.insert(0, str(HELPERS))
from persistence import plain  # noqa: E402
from topology import free_ports, wait_for  # noqa: E402
from wire import Connection  # noqa: E402


SLOTS = ((0, 5460), (5461, 10922), (10923, 16383))
WINDOW = 64
FILTERS = {"all": "*", "keep": "@group:{keep}",
           "numeric": "@rank:[2 7]", "missing": "@group:{missing}"}


def now():
    return datetime.datetime.now(datetime.timezone.utc).isoformat()


def require(condition, message):
    if not condition:
        raise ValueError(message)


def sha(path):
    with Path(path).open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def save(path, value):
    temporary = path.with_suffix(path.suffix + ".tmp")
    temporary.write_text(json.dumps(value, indent=2, allow_nan=False) + "\n")
    temporary.replace(path)


def elf_identity(path):
    path = Path(path)
    with path.open("rb") as stream:
        require(stream.read(4) == b"\x7fELF", f"Not an ELF executable: {path}")
    stat = path.stat()
    return {"path": str(path), "sha256": sha(path), "size": stat.st_size,
            "mtime_ns": stat.st_mtime_ns, "device": stat.st_dev, "inode": stat.st_ino}


def encoded(command):
    return [(part if isinstance(part, bytes) else str(part).encode()).hex()
            for part in command]


class Trace:
    def __init__(self, path):
        self.stream = path.open("x")
        self.sequence = 0

    def emit(self, **row):
        self.sequence += 1
        self.stream.write(json.dumps({"event_sequence": self.sequence, "at": now(),
                                     "monotonic_ns": time.monotonic_ns(), **row},
                                    allow_nan=False) + "\n")
        self.stream.flush()

    def close(self):
        self.stream.close()


class ObservedConnection(Connection):
    """Reuse the existing binary-safe RESP encoder/decoder, including HELLO 3.

    wire.Connection sorts map/set entries when decoding. Array/hit order, RESP
    types, bulk bytes, numeric spelling and error text are retained unchanged.
    The outer recorder also captures send failures, which its reader cannot.
    """

    def __init__(self, port, protocol, node, trace):
        self.protocol, self.node, self.trace = protocol, node, trace
        self.label = "connection handshake"
        self.phase = "setup"
        try:
            super().__init__(port, protocol)
        except Exception:
            if hasattr(self, "reader"):
                self.reader.close()
            if hasattr(self, "sock"):
                self.sock.close()
            raise

    def request(self, *command):
        row = {"event": "request", "node": self.node, "port": self.port,
               "protocol": self.protocol, "phase": self.phase, "case": self.label,
               "request_hex": encoded(command)}
        try:
            response = super().request(*command)
            row["response"] = response
            return response
        except Exception as error:
            row["transport_error"] = {"type": type(error).__name__, "message": str(error)}
            raise
        finally:
            self.trace.emit(**row)


def request(clients, node, label, *command, phase="setup"):
    client = clients[node]
    client.label, client.phase = label, phase
    return client.request(*command)


def ok(response):
    require(response == ["+", "OK"], f"Expected OK, got {response!r}")


def map_value(value):
    if isinstance(value, dict):
        return value
    require(isinstance(value, list) and len(value) % 2 == 0, f"Not a map: {value!r}")
    result = dict(zip(value[::2], value[1::2]))
    require(len(result) * 2 == len(value), "Duplicate map key")
    return result


def total(response):
    value = plain(response)
    if isinstance(value, dict):
        return value.get("total_results")
    return value[0] if isinstance(value, list) and value else None


def slot_tags():
    return [next(f"e158-slot-{i}" for i in range(10000)
                 if lo <= binascii.crc_hqx(f"e158-slot-{i}".encode(), 0) & 16383 <= hi)
            for lo, hi in SLOTS]


def f32(value):
    return struct.unpack("<f", struct.pack("<f", value))[0]


def l2(point, query):
    result = f32(0)
    for left, right in zip(point, query, strict=True):
        delta = f32(f32(left) - f32(right))
        result = f32(result + f32(delta * delta))
    require(math.isfinite(result), "Fixture unexpectedly produced a non-finite distance")
    return result


def points_for(source, identity, point):
    if source == "hash":
        return [list(point)]
    far = [12 + identity % 3, 9 + identity % 5]
    if identity == 80:
        # More close points than the usual default EF, in a single document.
        return [far, None, *[list(point) for _ in range(12)]]
    values = [far, None, list(point)]
    rotation = identity // 10 % len(values)
    return values[rotation:] + values[:rotation]


def fixture(source, index, tags):
    # Intentionally insert node 0's key 80 before key 10 at equal distance.
    layout = (((80, (1, 0), "keep"), (10, (-1, 0), "keep"), (70, (4, 0), "drop")),
              ((50, (0, 1), "keep"), (20, (2, 0), "drop"), (60, (0, 3), "keep")),
              ((40, (0, -1), "keep"), (30, (-2, 0), "keep"), (90, (0, 0), "drop")))
    return [{"identity": identity, "node": node, "sequence": sequence,
             "key": f"{index}:doc-{identity:02}:{{{tags[node]}}}",
             "group": group, "rank": identity // 10,
             "points": points_for(source, identity, point)}
            for node, local in enumerate(layout)
            for sequence, (identity, point, group) in enumerate(local, 1)]


def schema(index, source, algorithm):
    options = ["TYPE", "FLOAT32", "DIM", 2, "DISTANCE_METRIC", "L2"]
    if algorithm == "HNSW":
        options += ["M", 16, "EF_CONSTRUCTION", WINDOW, "EF_RUNTIME", WINDOW]
    elif algorithm == "SVS-VAMANA":
        options += ["GRAPH_MAX_DEGREE", 16, "CONSTRUCTION_WINDOW_SIZE", WINDOW,
                    "SEARCH_WINDOW_SIZE", WINDOW]
    fields = (["$.group", "AS", "group", "TAG", "$.rank", "AS", "rank", "NUMERIC",
               "$.points[*]", "AS", "v"] if source == "json" else
              ["group", "TAG", "rank", "NUMERIC", "v"])
    return ["FT.CREATE", index, "ON", source.upper(), "PREFIX", 1, index + ":",
            "SKIPINITIALSCAN", "SCHEMA", *fields, "VECTOR", algorithm, len(options), *options]


def write_document(clients, source, doc, label, initial):
    if source == "json":
        payload = json.dumps({"group": doc["group"], "rank": doc["rank"],
                              "points": doc["points"]}, separators=(",", ":"), allow_nan=False)
        ok(request(clients, doc["node"], label, "JSON.SET", doc["key"], "$", payload))
    else:
        response = request(clients, doc["node"], label, "HSET", doc["key"],
                           "group", doc["group"], "rank", doc["rank"],
                           "v", struct.pack("<2f", *doc["points"][0]))
        require(response == [":", "3" if initial else "0"], f"Unexpected HSET: {response!r}")


def case(name, *, k=None, radius=None, query=(0, 0), filter_name="all", page=(0, 32)):
    require((k is None) != (radius is None), "Case needs exactly one of K or radius")
    return {"name": name, "k": k, "radius": radius, "query": list(query),
            "filter": filter_name, "page": list(page)}


def cases(algorithm):
    if algorithm != "FLAT":
        return [case("ann-k1", k=1), case("ann-k9", k=9),
                case("ann-filter-tie", k=1, filter_name="keep"),
                case("ann-inclusive-radius", radius=1)]
    return [case("k0", k=0), case("k1", k=1), case("k3-cross-node-tie", k=3),
            case("k-equals-population", k=9), case("k-above-population", k=12),
            case("filter-local-cutoff-before-global-key", k=1, filter_name="keep"),
            case("numeric-filter", k=3, filter_name="numeric"),
            case("empty-filter", k=3, filter_name="missing"),
            case("second-vector", k=4, query=(1, 1)), case("radius-zero", radius=0),
            case("radius-just-below-one", radius=math.nextafter(1.0, 0.0)),
            case("inclusive-radius-page", radius=1, page=(1, 2))]


def accepted(doc, filter_name):
    return (filter_name == "all" or filter_name == "keep" and doc["group"] == "keep"
            or filter_name == "numeric" and 2 <= doc["rank"] <= 7)


def eligible(model, spec):
    result = []
    for doc in model:
        if not accepted(doc, spec["filter"]):
            continue
        distance = min(l2(point, spec["query"]) for point in doc["points"] if point is not None)
        if spec["radius"] is None or distance <= spec["radius"]:
            result.append((doc, distance))
    return result


def expected_flat(model, spec):
    matches, local = eligible(model, spec), []
    for node in range(3):
        rows = sorted((pair for pair in matches if pair[0]["node"] == node),
                      key=lambda pair: (pair[1], pair[0]["sequence"], pair[0]["key"].encode()))
        local.append(rows if spec["k"] is None else rows[:spec["k"]])
    merged = sorted((pair for rows in local for pair in rows),
                    key=lambda pair: (pair[1], pair[0]["key"].encode()))
    if spec["k"] is not None:
        merged = merged[:spec["k"]]
    offset, limit = spec["page"]
    response = {"total": len(merged), "hits": [
        {"key": doc["key"], "distance": distance} for doc, distance in merged[offset:offset + limit]]}
    return {"response": response, "local_candidates": [
        [{"key": doc["key"], "distance": distance, "sequence": doc["sequence"]}
         for doc, distance in rows] for rows in local]}


def query_command(index, algorithm, spec):
    parameters = ["q", struct.pack("<2f", *spec["query"])]
    if spec["k"] is None:
        expression = "@v:[VECTOR_RANGE $radius $q]=>{$YIELD_DISTANCE_AS:distance}"
        parameters += ["radius", repr(spec["radius"])]
    else:
        ef = f" EF_RUNTIME {WINDOW}" if algorithm == "HNSW" else ""
        expression = f"({FILTERS[spec['filter']]})=>[KNN {spec['k']} @v $q AS distance{ef}]"
    return ["FT.SEARCH", index, expression, "SORTBY", "distance", "ASC", "RETURN", 1,
            "distance", "PARAMS", len(parameters), *parameters, "LIMIT", *spec["page"],
            "DIALECT", 2, "TIMEOUT", 0]


def bulk(frame):
    require(frame[0] == "$" and frame[1] is not None, f"Expected bulk string: {frame!r}")
    return bytes.fromhex(frame[1]).decode("utf-8")


def typed_map(frame, key_type="+"):
    require(frame[0] == "%" and isinstance(frame[1], list), f"Expected RESP3 map: {frame!r}")
    result = {}
    for key, value in frame[1]:
        require(key[0] == key_type, f"Unexpected map key type: {key!r}")
        name = key[1] if key_type == "+" else bulk(key)
        require(name not in result, f"Duplicate response field: {name}")
        result[name] = value
    return result


def decode_search(response, protocol):
    if protocol == 2:
        require(response[0] == "*" and isinstance(response[1], list), f"Expected array: {response!r}")
        values = response[1]
        require(len(values) % 2 == 1, "Unexpected RESP2 result shape")
        count, raw_hits = values[0], []
        for key, fields in zip(values[1::2], values[2::2], strict=True):
            require(fields[0] == "*" and len(fields[1]) == 2, f"Unexpected fields: {fields!r}")
            require(bulk(fields[1][0]) == "distance", "Missing distance field")
            raw_hits.append((key, fields[1][1]))
    else:
        result = typed_map(response)
        require(set(result) == {"attributes", "format", "results", "total_results", "warning"},
                f"Unexpected response fields: {set(result)}")
        require(result["attributes"] == ["*", []] and result["warning"] == ["*", []]
                and result["format"] == ["+", "STRING"], "Unexpected attributes/format/warnings")
        require(result["results"][0] == "*", "Expected results array")
        count, raw_hits = result["total_results"], []
        for row in result["results"][1]:
            fields = typed_map(row)
            require(set(fields) == {"id", "extra_attributes", "values"}
                    and fields["values"] == ["*", []], "Unexpected result shape")
            attributes = typed_map(fields["extra_attributes"], "$")
            require(set(attributes) == {"distance"}, "Unexpected projected fields")
            raw_hits.append((fields["id"], attributes["distance"]))
    require(count[0] == ":" and int(count[1]) >= 0, "Expected nonnegative integer count")
    hits = []
    for key, distance in raw_hits:
        value = float(bulk(distance))
        require(math.isfinite(value) and value >= 0, "Unexpected non-finite/negative L2 result")
        hits.append({"key": bulk(key), "distance": value})
    require(len({hit["key"] for hit in hits}) == len(hits), "Duplicate document in result")
    return {"total": int(count[1]), "hits": hits}


def validate_ann(actual, model, spec):
    # Validate every returned row, without asserting recall or exact top-K.
    distances = {doc["key"]: distance for doc, distance in eligible(model, spec)}
    for hit in actual["hits"]:
        require(hit["key"] in distances, "ANN returned an ineligible/unknown document")
        require(hit["distance"] == distances[hit["key"]], "ANN returned an incorrect document distance")
    ordered = sorted(actual["hits"], key=lambda hit: (hit["distance"], hit["key"].encode()))
    require(actual["hits"] == ordered, "Coordinator did not order ANN rows by distance/key")
    upper = len(distances) if spec["k"] is None else min(spec["k"], len(distances))
    require(0 <= actual["total"] <= upper, "ANN result count exceeds eligible documents/K")
    offset, limit = spec["page"]
    require(len(actual["hits"]) == min(limit, max(0, actual["total"] - offset)),
            "ANN page size disagrees with returned total")


def observe(run, trace, clients, model, index, source, algorithm, spec, ordinal):
    command = query_command(index, algorithm, spec)
    for repeat in range(1 if algorithm == "FLAT" else 2):
        row = {"protocol": run["protocol"], "source": source, "algorithm": algorithm,
               "case": spec["name"], "query_repeat": repeat, "node": ordinal % 3,
               "request_hex": encoded(command), "spec": spec}
        if algorithm == "FLAT":
            row["oracle"] = expected_flat(model, spec)
        try:
            row["response"] = request(clients, row["node"], index + "/" + spec["name"],
                                      *command, phase="query")
            actual = decode_search(row["response"], run["protocol"])
            row["decoded"] = actual
            if algorithm == "FLAT":
                require(actual == row["oracle"]["response"], "Independent FLAT oracle mismatch")
            else:
                validate_ann(actual, model, spec)
            row["verified"] = True
        except Exception as error:
            row.update(verified=False, error={"type": type(error).__name__, "message": str(error)})
        run["samples"].append(row)
        trace.emit(event="verification", **row)


def topology(clients, ports):
    ids = [plain(request(clients, node, "node identity", "CLUSTER", "MYID")) for node in range(3)]
    require(len(set(ids)) == 3 and all(isinstance(value, str) and len(value) == 40 for value in ids),
            "Expected three distinct cluster node IDs")
    for node in range(3):
        ok(request(clients, node, "config epoch", "CLUSTER", "SET-CONFIG-EPOCH", node + 1))
        ok(request(clients, node, "slot ownership", "CLUSTER", "ADDSLOTSRANGE", *SLOTS[node]))
    for node in range(3):
        for peer in range(3):
            if node != peer:
                ok(request(clients, node, "meet peer", "CLUSTER", "MEET", "127.0.0.1",
                           ports[peer * 2], ports[peer * 2 + 1]))

    def healthy():
        states = []
        for node in range(3):
            value = plain(request(clients, node, "wait for cluster", "CLUSTER", "INFO"))
            require(isinstance(value, str), "CLUSTER INFO did not return text")
            fields = dict(line.split(":", 1) for line in value.splitlines() if ":" in line)
            states.append(all(fields.get(key) == expected for key, expected in
                              (("cluster_state", "ok"), ("cluster_known_nodes", "3"),
                               ("cluster_slots_assigned", "16384"), ("cluster_slots_ok", "16384"))))
        return all(states)

    wait_for(healthy, timeout=30)
    for node in range(3):
        request(clients, node, "final cluster membership", "CLUSTER", "NODES")
        ok(request(clients, node, "publish search topology", "SEARCH.CLUSTERREFRESH"))
        value = map_value(plain(request(clients, node, "search topology", "SEARCH.CLUSTERINFO")))
        require(value["num_partitions"] == 3 and value["cluster_type"] == "redis_oss",
                "Search did not discover three partitions")
        shards = [map_value(shard) for shard in value["shards"]]
        require(len(shards) == 3, "Search topology has an unexpected shard count")
        actual = {shard["id"]: (shard["host"], shard["port"], shard["slots"]) for shard in shards}
        expected = {ids[i]: ("127.0.0.1", ports[i * 2], list(SLOTS[i])) for i in range(3)}
        require(actual == expected, "Search topology differs from assigned node/slot ownership")
    return ids


def start_node(stack, trace, directory, binary, expected_sha, port, bus, mode, node, run):
    directory.mkdir()
    stdout_path, stderr_path = directory / "stdout.log", directory / "stderr.log"
    stdout = stack.enter_context(stdout_path.open("xb"))
    stderr = stack.enter_context(stderr_path.open("xb"))
    command = [str(binary), f"127.0.0.1:{port}", "32"]
    if mode != "memory":
        command += [str(directory / "data"), mode]
    command += ["--cluster-enabled", "yes", "--cluster-bus-port-protected-mode", "no",
               "--cluster-port", str(bus), "--cluster-node-timeout", "1000",
               "--cluster-config-file", str(directory / "nodes.conf")]
    process = subprocess.Popen(command, cwd=directory, stdin=subprocess.DEVNULL,
                               stdout=stdout, stderr=stderr)
    detail = {"node": node, "pid": process.pid, "port": port, "bus_port": bus, "command": command}
    run["nodes"].append(detail)

    def stop():
        already_exited = process.poll() is not None
        if not already_exited:
            process.terminate()
        try:
            code = process.wait(timeout=4)
        except subprocess.TimeoutExpired:
            process.kill()
            code = process.wait(timeout=4)
        detail.update(exit_code=code, exited_before_cleanup=already_exited)
        trace.emit(event="process_stopped", node=node, pid=process.pid,
                   exit_code=code, exited_before_cleanup=already_exited)

    stack.callback(stop)
    trace.emit(event="process_started", **detail)

    def announced():
        require(process.poll() is None, f"Node {node} exited during startup; inspect {stderr_path}")
        line = stdout_path.read_bytes().splitlines()
        if not line:
            return False
        require(line[0] == f"127.0.0.1:{port}".encode(), f"Unexpected listener announcement: {line[0]!r}")
        return True

    wait_for(announced, timeout=20)
    # Hash the running process's executable, not just a path supplied by a caller.
    actual = elf_identity(Path(f"/proc/{process.pid}/exe"))
    actual["link_target"] = os.readlink(f"/proc/{process.pid}/exe")
    detail["running_elf"] = actual
    trace.emit(event="running_executable", node=node, **actual)
    require(actual["sha256"] == expected_sha, "The running ELF differs from the recorded input binary")


def exercise(args, role, repetition, protocol, identity, output):
    directory = output / f"{role}-{repetition:02}-resp{protocol}"
    directory.mkdir()
    run = {"role": role, "repetition": repetition, "protocol": protocol, "mode": args.mode,
           "started_at": now(), "directory": str(directory), "binary": identity,
           "nodes": [], "datasets": [], "samples": [], "completed": False}
    trace = Trace(directory / "observations.jsonl")
    try:
        with ExitStack() as stack:
            ports = free_ports(6)
            clients = []
            for node in range(3):
                start_node(stack, trace, directory / str(node), Path(identity["path"]),
                           identity["sha256"], ports[node * 2], ports[node * 2 + 1], args.mode, node, run)
                client = ObservedConnection(ports[node * 2], protocol, node, trace)
                stack.callback(client.close)
                clients.append(client)
                require(request(clients, node, "initial ping", "PING") == ["+", "PONG"], "PING failed")
            run["node_ids"] = topology(clients, ports)
            tags = slot_tags()
            for algorithm in args.algorithms:
                for source in args.sources:
                    index = "e158-" + algorithm.lower() + "-" + source
                    model = fixture(source, index, tags)
                    create = schema(index, source, algorithm)
                    run["datasets"].append({"index": index, "algorithm": algorithm, "source": source,
                                            "initial_model": deepcopy(model), "schema_hex": encoded(create)})
                    ok(request(clients, 0, index + "/create", *create))
                    for node in range(3):
                        listing = plain(request(clients, node, index + "/catalog", "FT._LIST"))
                        require(isinstance(listing, list) and index in listing, "Catalog missing from a primary")
                        key = next(doc["key"] for doc in model if doc["node"] == node)
                        expected_slot = binascii.crc_hqx(tags[node].encode(), 0) & 16383
                        require(request(clients, node, index + "/key slot", "CLUSTER", "KEYSLOT", key)
                                == [":", str(expected_slot)], "Unexpected hash slot")
                    for doc in model:
                        write_document(clients, source, doc, index + "/seed", True)
                    wait_for(lambda: total(request(clients, 0, index + "/index ready", "FT.SEARCH",
                                                   index, "*", "NOCONTENT", "LIMIT", 0, 0)) == len(model))
                    for ordinal, spec in enumerate(cases(algorithm)):
                        observe(run, trace, clients, model, index, source, algorithm, spec, ordinal)
                    if algorithm != "FLAT":
                        continue
                    # Update changes an indexed value and therefore the local sequence.
                    changed = next(doc for doc in model if doc["identity"] == 80)
                    changed.update(points=points_for(source, 80, (-1, 0)), sequence=4)
                    write_document(clients, source, changed, index + "/update", False)
                    observe(run, trace, clients, model, index, source, algorithm,
                            case("updated-tie-sequence", k=1, filter_name="keep"), 0)
                    observe(run, trace, clients, model, index, source, algorithm,
                            case("updated-distance", k=4, query=(1, 1)), 1)
                    removed = next(doc for doc in model if doc["identity"] == 10)
                    require(request(clients, 0, index + "/delete", "DEL", removed["key"]) == [":", "1"],
                            "DEL did not remove the expected document")
                    model.remove(removed)
                    observe(run, trace, clients, model, index, source, algorithm,
                            case("after-delete", k=2, filter_name="keep"), 2)
                    removed["sequence"] = 5
                    write_document(clients, source, removed, index + "/reinsert", True)
                    model.append(removed)
                    observe(run, trace, clients, model, index, source, algorithm,
                            case("reinserted-tie-sequence", k=1, filter_name="keep"), 0)
            run["completed"] = True
    except Exception as error:
        run["fatal_error"] = {"type": type(error).__name__, "message": str(error),
                              "traceback": traceback.format_exc()}
        trace.emit(event="run_failure", **run["fatal_error"])
    finally:
        run["finished_at"] = now()
        trace.close()
        run["observations_sha256"] = sha(directory / "observations.jsonl")
        save(directory / "result.json", run)
    return run


def comparisons(runs, args):
    # Enumerate the planned scope so a missing case cannot silently disappear.
    grouped = {}
    for protocol in args.protocols:
        for algorithm in args.algorithms:
            names = [spec["name"] for spec in cases(algorithm)]
            if algorithm == "FLAT":
                names += ["updated-tie-sequence", "updated-distance", "after-delete", "reinserted-tie-sequence"]
            for source in args.sources:
                for name in names:
                    grouped[protocol, algorithm, source, name] = []
    for run in runs:
        for sample in run["samples"]:
            key = tuple(sample[name] for name in ("protocol", "algorithm", "source", "case"))
            grouped[key].append({"role": run["role"], "build": run["repetition"], **sample})
    result = []
    for key, rows in grouped.items():
        protocol, algorithm, source, name = key
        expected_counts = {"parent": args.parent_repetitions * (1 if algorithm == "FLAT" else 2),
                           "candidate": args.candidate_repetitions * (1 if algorithm == "FLAT" else 2)}
        by_role = {role: [row for row in rows if row["role"] == role] for role in expected_counts}
        complete = all(len(by_role[role]) == count for role, count in expected_counts.items())
        valid = complete and all(row["verified"] for row in rows)
        aligned = bool(rows) and all(row["request_hex"] == rows[0]["request_hex"] for row in rows)
        stability = {}
        for role, selected in by_role.items():
            replies = [row.get("response") for row in selected]
            builds = {row["build"] for row in selected}
            stability[role] = {"observations": len(selected), "builds": len(builds),
                               "all_observed_replies_equal": (all(reply == replies[0] for reply in replies[1:])
                                                              if len(replies) >= 2 else None),
                               "within_build_equal": all(
                                   all(row.get("response") == same[0].get("response") for row in same[1:])
                                   for build in builds
                                   for same in [[row for row in selected if row["build"] == build]])}
        equal = valid and aligned and all(row["response"] == rows[0]["response"] for row in rows)
        unstable = any(item["all_observed_replies_equal"] is False or not item["within_build_equal"]
                       for item in stability.values())
        classification = ("missing-observations" if not complete else "request-sequence-mismatch" if not aligned
                          else "query-validation-failure" if not valid
                          else "flat-exact-match" if algorithm == "FLAT" and equal
                          else "flat-typed-response-difference" if algorithm == "FLAT"
                          else "ann-observed-instability" if unstable
                          else "ann-equivalence-match" if equal else "ann-parent-candidate-difference")
        result.append({"protocol": protocol, "algorithm": algorithm, "source": source, "case": name,
                       "classification": classification, "stability": stability,
                       "passed": classification in ("flat-exact-match", "ann-equivalence-match"),
                       "observations": rows})
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--parent", type=Path, required=True)
    parser.add_argument("--candidate", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--parent-label", default="3207c15d75d926846fde6d3e368d4de81a4dca3d")
    parser.add_argument("--candidate-label", default="unspecified")
    parser.add_argument("--protocols", nargs="+", type=int, choices=(2, 3), default=[2, 3])
    parser.add_argument("--sources", nargs="+", choices=("hash", "json"), default=["hash", "json"])
    parser.add_argument("--algorithms", nargs="+", choices=("FLAT", "HNSW", "SVS-VAMANA"),
                        default=["FLAT", "HNSW"])
    parser.add_argument("--mode", choices=("memory", "write-group", "sync-group"), default="memory")
    parser.add_argument("--parent-repetitions", type=int, default=2)
    parser.add_argument("--candidate-repetitions", type=int, default=1)
    args = parser.parse_args()
    require(args.parent_repetitions >= 1 and args.candidate_repetitions >= 1, "Repetitions must be positive")
    for name in ("protocols", "sources", "algorithms"):
        require(len(getattr(args, name)) == len(set(getattr(args, name))), f"Duplicate --{name}")
    args.parent, args.candidate, args.output = args.parent.resolve(), args.candidate.resolve(), args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=False)
    manifest = {"format_version": 1, "session": "E", "started_at": now(),
                "python": sys.version, "platform": platform.platform(),
                "arguments": {name: str(value) if isinstance(value, Path) else value
                              for name, value in vars(args).items()},
                "scope": {"nodes": 3, "dimension": 2, "precision": "FLOAT32", "metric": "L2",
                          "documents_per_source": 9, "slots": SLOTS, "ann_window": WINDOW,
                          "flat": "independent FP32 document minima; local distance/sequence/key top-K, then coordinator distance/key top-K",
                          "ann": "returned-field validity and parent/candidate equivalence; no exact recall claim",
                          "distance_observation": "wire decimal numeric values, not access to native internal distance bits",
                          "recording": "typed RESP with binary bulk hex; helper sorts map/set entries; array/hit order preserved",
                          "k0": "FT.SEARCH parse_usize accepts zero in the frozen source; expect an empty successful result",
                          "durability": "not tested; no process restart or persistence recovery in this fixture"},
                "source_sha256": {str(path.relative_to(REPO)): sha(path) for path in
                                  (Path(__file__).resolve(), HELPERS / "wire.py", HELPERS / "topology.py",
                                   HELPERS / "persistence.py", HELPERS / "search_cluster_query.py")},
                "runs": []}
    manifest_path = args.output / "manifest.json"
    save(manifest_path, manifest)
    try:
        binaries = {"parent": elf_identity(args.parent), "candidate": elf_identity(args.candidate)}
        manifest["binaries"] = binaries
        manifest["same_input_elf"] = binaries["parent"]["sha256"] == binaries["candidate"]["sha256"]
        manifest["labels_are_caller_declarations"] = True
        save(manifest_path, manifest)
        for protocol in args.protocols:
            for role, count in (("parent", args.parent_repetitions), ("candidate", args.candidate_repetitions)):
                for repetition in range(count):
                    run = exercise(args, role, repetition, protocol, binaries[role], args.output)
                    manifest["runs"].append(run)
                    save(manifest_path, manifest)
                    print(json.dumps({"event": "run_finished", "role": role, "repetition": repetition,
                                      "protocol": protocol, "completed": run["completed"],
                                      "queries": len(run["samples"]),
                                      "verified": sum(row["verified"] for row in run["samples"])}), flush=True)
        compared = comparisons(manifest["runs"], args)
        save(args.output / "comparisons.json", compared)
        counts = {name: sum(row["classification"] == name for row in compared)
                  for name in sorted({row["classification"] for row in compared})}
        healthy_runs = all(run["completed"] and all(not node.get("exited_before_cleanup", True)
                                                    for node in run["nodes"]) for run in manifest["runs"])
        manifest["summary"] = {"cases": len(compared), "classifications": counts,
                               "passed": healthy_runs and all(row["passed"] for row in compared),
                               "comparisons_sha256": sha(args.output / "comparisons.json")}
    except Exception as error:
        manifest["fatal_error"] = {"type": type(error).__name__, "message": str(error),
                                   "traceback": traceback.format_exc()}
        manifest["summary"] = {"passed": False}
    manifest["finished_at"] = now()
    save(manifest_path, manifest)
    print(json.dumps({"event": "finished", "output": str(args.output), **manifest["summary"]}), flush=True)
    return 0 if manifest["summary"]["passed"] else 1


if __name__ == "__main__":
    sys.exit(main())
