#!/usr/bin/env python3
"""Bounded, paired native TCP Cluster health experiment (session F).

This orchestrator does not build or modify either server or the shared wire
driver.  It imports topology.py, wire.py and the process-sampling/percentile
helpers from pr158_performance/run.py in --repo.  Every arm uses the same wire
driver ELF.  Its OWNER prefixes put independent per-client key sets in the
single {f-bench} slot. Workloads are GET/MIX50, default 1/4 clients (selectable
with --clients 1,2), pipeline 16, native Memory storage, with a runtime-disabled
standalone control.

Server receipts may be existing pr158_performance/build.py manifests, the
explicit session B full-service manifest (head/source_diff_sha256, flat Cargo
artifacts, core_rlib/service_rlib and frozen_dependencies), or compact external
JSON receipts with this shape:
  {
    "complete": true,
    "source": {"head": "<git SHA>", "diff_sha256": "<patch SHA256>"},
    "server_sha256": "<server ELF SHA256>",
    "wire_driver_sha256": "<shared wire driver ELF SHA256>",
    "driver_source_sha256": "<unmodified driver.rs SHA256>",
    "comparison_contract": {
      "profile": {"opt_level": 3, "lto": "off", "codegen_units": 128},
      "rustc": "<rustc -Vv output>",
      "features": ["<actual enabled features>"],
      "compiler_environment": {}
    }
  }
Both arms must use the same receipt schema and equal compilation contracts.
Session B's recorded O3/LTO-off/debug-0/global-CGU-128 contract is distinct from
the old bounded build (service CGU=256). Full core/service features, rustc -Vv,
Cargo.lock and actual frozen dependency hashes are compared. Only the two
explicit core/service implementation outputs may differ. Their hashes are
still verified separately. Original receipt bytes are retained unchanged.

B's driver_source_sha256 describes its native probe, so it is never treated
as a wire-driver binding. Supply --wire-receipt for an independently compiled
original driver.rs (--cfg wire_only). Its pr158-std-wire-v1 JSON records
complete=true, exit_code=0, source_unchanged=true, rustc, command, environment,
source={path,sha256}, and binary={path,sha256}. The direct rustc command must
record edition 2024 and O3/LTO-off/debug-0/CGU-128. A legacy server receipt may
continue to bind its own wire ELF when no separate wire receipt is supplied.
No build profile is inferred from an ELF filename.

Example (replace artifact, receipt and shared-lock paths with actual paths):
  python3 cluster_perf.py --repo /path/to/nazo-state-f \
    --baseline /path/to/parent/server --candidate /path/to/candidate/server \
    --wire-driver /path/to/wire-driver --wire-receipt /path/to/wire.json \
    --baseline-receipt /path/to/parent/manifest.json \
    --candidate-receipt /path/to/candidate/manifest.json \
    --heavy-lock /path/to/shared/heavy.lock --outdir /path/to/new-results \
    --clock-utc "<UTC timestamp from the clock tool>"

The lock is acquired nonblocking by this script.  Do not additionally hold
that same flock in an outer wrapper.  Defaults require six or more distinct
physical cores; explicit CPU masks are available. --allow-cpu-sharing is an
explicit opt-in for constrained runners: logical groups are separated where
possible and clients share their group round-robin. CPU model, quota and
logical/physical overlap evidence is retained. Such a run is not evidence of
exclusive physical-core placement or unconstrained scaling. A/A runs before A/B, each
case has equal AB/BA ordering, and failed/undersampled cells stop the run with
all existing evidence retained.  P99 is a pooled whole-batch histogram upper
bound, not individual-command or open-loop latency.  RSS/PSS are sampled at
the ready/measured barriers, before final verification; VmHWM is separately
labelled as lifetime high-water RSS.  No persistence-throughput claim is made.
All UTC timestamps use the externally supplied --clock-utc plus monotonic
elapsed time from process entry. The script does not read the host wall clock.
--clock-source defaults to clock-tool. In CI, explicitly select ci-runner and
pass a fresh runner UTC reading; it is recorded as runner time, not a tool
observation. Original anchor text and source are retained. Anchor-to-launch
latency is unknown to this process and remains an uncertainty of either source.
After all A/A cells and before any A/B fixture starts, each case must pass the
fixed median paired A2/A1 gate: throughput and service CPU/command 0.95..1.05,
P99 0.85..1.15, inclusive. Missing/zero/nonfinite measurements fail. Failed A/A
is retained and stops A/B; the script never retries or subtracts observed drift.
"""

import argparse
from collections import Counter, defaultdict
from contextlib import ExitStack, contextmanager
from datetime import datetime, timedelta, timezone
import fcntl
import importlib.util
import itertools
import json
import math
import os
from pathlib import Path
import random
import signal
import socket
import statistics
import subprocess
import sys
import time
import traceback
from types import SimpleNamespace

# Importing helpers must not create bytecode in the frozen repository.
sys.dont_write_bytecode = True

from cluster_perf_receipts import (identify, identify_wire, receipt_contract,
                                   require_comparable, retain_receipts)

RANGES = ((0, 5460), (5461, 10922), (10923, 16383))
TAG = "{f-bench}"
PIPELINE = 16
CONNECTION_LIMIT = 128
CASES = list(itertools.product(("standalone", "cluster"), ("get", "mixed50"), (1, 4)))
AA_BOUNDS = {"commands_per_second": (0.95, 1.05), "cpu_ns_per_command": (0.95, 1.05),
             "p99_us": (0.85, 1.15)}
UTC_ANCHOR = None
UTC_ANCHOR_MONOTONIC_NS = None


def utc_now():
    require(UTC_ANCHOR is not None and UTC_ANCHOR_MONOTONIC_NS is not None,
            "UTC clock anchor has not been initialized")
    elapsed_us = (time.monotonic_ns() - UTC_ANCHOR_MONOTONIC_NS) // 1000
    return (UTC_ANCHOR + timedelta(microseconds=elapsed_us)).isoformat(timespec="microseconds")


def set_utc_anchor(raw, monotonic_ns):
    global UTC_ANCHOR, UTC_ANCHOR_MONOTONIC_NS
    text = raw.strip()
    if text.endswith(" UTC"):
        text = text[:-4] + "+00:00"
    elif text.endswith("Z"):
        text = text[:-1] + "+00:00"
    anchor = datetime.fromisoformat(text)
    require(anchor.tzinfo is not None and anchor.utcoffset() == timedelta(0),
            "--clock-utc must be an explicit UTC timestamp from the declared external source")
    UTC_ANCHOR = anchor.astimezone(timezone.utc)
    UTC_ANCHOR_MONOTONIC_NS = monotonic_ns


def json_value(value):
    if isinstance(value, Path):
        return str(value)
    if isinstance(value, dict):
        return {k: json_value(v) for k, v in value.items()}
    if isinstance(value, (tuple, list)):
        return [json_value(v) for v in value]
    return value


def save_json(path, value):
    temporary = path.with_name(path.name + ".tmp")
    temporary.write_text(json.dumps(json_value(value), indent=2, sort_keys=True) + "\n")
    temporary.replace(path)


def require(condition, explanation):
    if not condition:
        raise RuntimeError(explanation)


def load_module(name, path):
    spec = importlib.util.spec_from_file_location(name, path)
    require(spec is not None and spec.loader is not None, f"cannot import {path}")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def helpers(repo):
    compat = repo / "tools/redis_compat"
    sys.path.insert(0, str(compat))
    wire = load_module("wire", compat / "wire.py")
    sys.modules["wire"] = wire
    topology = load_module("cluster_perf_topology", compat / "topology.py")
    common = load_module("cluster_perf_common", compat / "pr158_performance/run.py")
    paths = [Path(__file__).resolve(), Path(__file__).with_name("cluster_perf_receipts.py").resolve(),
             compat / "wire.py", compat / "topology.py",
             compat / "pr158_performance/run.py", compat / "pr158_performance/driver.rs"]
    return SimpleNamespace(wire=wire, topology=topology, common=common, paths=paths)


def physical_cpu_key(cpu):
    path = Path(f"/sys/devices/system/cpu/cpu{cpu}/topology/thread_siblings_list")
    return path.read_text().strip() if path.exists() else str(cpu)


def client_counts(raw):
    try:
        values = [int(part) for part in raw.split(",")]
    except ValueError as error:
        raise argparse.ArgumentTypeError("client counts must be a comma-separated subset of 1,2,4") from error
    if not values or len(values) != len(set(values)) or not set(values) <= {1, 2, 4}:
        raise argparse.ArgumentTypeError("client counts must be a comma-separated subset of 1,2,4 without duplicates")
    return sorted(values)


def cpu_masks(args, h):
    maximum_clients = max(getattr(args, "clients", (1, 4)))
    sharing = getattr(args, "allow_cpu_sharing", False)
    requested = (args.owner_cpus, args.peer_cpus, args.client_cpus)
    if any(requested):
        require(all(requested), "supply all of --owner-cpus, --peer-cpus and --client-cpus")
        owner, peer, client = [h.common.cpu_set(raw) for raw in requested]
    else:
        physical = {}
        logical = sorted(os.sched_getaffinity(0))
        for cpu in logical:
            physical.setdefault(physical_cpu_key(cpu), cpu)
        cpus = list(physical.values())
        if len(cpus) >= maximum_clients + 2:
            owner_count = min(4, len(cpus) - maximum_clients - 1)
            owner, peer, client = (cpus[:owner_count], cpus[owner_count:owner_count+1],
                                   cpus[owner_count+1:owner_count+1+maximum_clients])
        else:
            require(sharing, f"need {maximum_clients + 2} physical cores for this client set; "
                    "use explicit disjoint masks or explicitly opt into --allow-cpu-sharing")
            require(logical, "empty process CPU affinity")
            owner = [logical[0]]
            if len(logical) >= 3:
                # Prefer a sibling for the low-volume peer/control group so the
                # client group can stay on other physical cores when possible.
                peer_cpu = next((cpu for cpu in logical[1:]
                                 if physical_cpu_key(cpu) == physical_cpu_key(owner[0])), logical[1])
                peer = [peer_cpu]
                remaining = [cpu for cpu in logical if cpu not in owner + peer]
                remaining.sort(key=lambda cpu: (physical_cpu_key(cpu) == physical_cpu_key(owner[0]), cpu))
                client = remaining[:maximum_clients]
            elif len(logical) == 2:
                peer, client = owner.copy(), [logical[1]]
            else:
                peer, client = owner.copy(), owner.copy()
    require(owner and peer and client, "CPU groups must be nonempty")
    groups = (set(owner), set(peer), set(client))
    siblings = [{physical_cpu_key(cpu) for cpu in group} for group in groups]
    if not sharing:
        require(len(client) >= maximum_clients, "strict placement requires a distinct CPU for every client")
        require(not any(a & b for a, b in itertools.combinations(groups, 2)), "CPU masks must be disjoint")
        require(not any(a & b for a, b in itertools.combinations(siblings, 2)),
                "owner, peer and client groups must not share physical cores")
        require(len({physical_cpu_key(cpu) for cpu in client[:maximum_clients]}) == maximum_clients,
                "strict placement requires different physical cores for the client processes")
    return dict(owner=owner, peer=peer, client=client)


def cpu_evidence(args, masks):
    names = ("owner", "peer", "client")
    physical = {name: sorted({physical_cpu_key(cpu) for cpu in masks[name]}) for name in names}
    logical_overlap = {a + "/" + b: sorted(set(masks[a]) & set(masks[b]))
                       for a, b in itertools.combinations(names, 2)}
    physical_overlap = {a + "/" + b: sorted(set(physical[a]) & set(physical[b]))
                        for a, b in itertools.combinations(names, 2)}
    assignments = {}
    for count in args.clients:
        cpus = [masks["client"][i % len(masks["client"])] for i in range(count)]
        assignments[str(count)] = dict(logical_cpus=cpus, physical_cores=[physical_cpu_key(cpu) for cpu in cpus],
                                      unique_logical_cpus=len(set(cpus)),
                                      unique_physical_cores=len({physical_cpu_key(cpu) for cpu in cpus}))
    cpuinfo = Path("/proc/cpuinfo").read_text() if Path("/proc/cpuinfo").exists() else ""
    models = sorted({line.split(":", 1)[1].strip() for line in cpuinfo.splitlines()
                     if ":" in line and line.split(":", 1)[0].strip() in ("model name", "Hardware")})
    limits = {}
    for path in ("/proc/self/cgroup", "/sys/fs/cgroup/cpu.max", "/sys/fs/cgroup/cpu.stat",
                 "/sys/fs/cgroup/cpuset.cpus.effective", "/sys/fs/cgroup/cpu/cpu.cfs_quota_us",
                 "/sys/fs/cgroup/cpu/cpu.cfs_period_us"):
        try:
            limits[path] = Path(path).read_text().strip()
        except OSError:
            pass
    notes = ["CPU affinity restricts placement; it does not reserve host or VM cores exclusively.",
             "A/A retains the same placement as A/B; it describes observed noise and does not remove runner contention."]
    if args.allow_cpu_sharing:
        notes.append("CPU sharing was explicitly allowed. Interpret throughput/P99 only for the recorded runner limits; no exclusive-core or unconstrained-scaling claim.")
    return dict(mode="explicit-cpu-sharing-opt-in" if args.allow_cpu_sharing else "strict-disjoint-physical-groups",
                model_names=models, physical_groups=physical, logical_group_overlap=logical_overlap,
                physical_group_overlap=physical_overlap, client_assignments=assignments,
                observed_cgroup_limits=limits, limitations=notes)


@contextmanager
def exclusive_lock(path):
    with path.open("a+") as lock:
        try:
            fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except BlockingIOError as error:
            raise RuntimeError(f"shared heavy-resource lock is busy: {path}") from error
        stat = os.fstat(lock.fileno())
        yield dict(path=str(path), device=stat.st_dev, inode=stat.st_ino,
                   acquired_utc=utc_now(), owner_pid=os.getpid())


class Reservations:
    """Hold every socket until immediately before its owning server is spawned."""

    def __init__(self, count, used_ports):
        self.sockets = []
        self.ports = []
        try:
            while len(self.ports) < count:
                sock = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
                sock.bind(("127.0.0.1", 0))
                port = sock.getsockname()[1]
                if port in used_ports:
                    sock.close()
                    continue
                used_ports.add(port)
                self.sockets.append(sock)
                self.ports.append(port)
        except BaseException:
            self.close()
            raise

    def release(self, index):
        self.sockets[index].close()

    def close(self):
        for sock in self.sockets:
            sock.close()


def stop_child(child):
    if child.poll() is None:
        child.terminate()
        try:
            child.wait(timeout=2)
        except subprocess.TimeoutExpired:
            child.kill()
            child.wait(timeout=3)
    else:
        child.wait()


def check_alive(nodes):
    for node in nodes:
        require(node["child"].poll() is None,
                f"server {node['name']} exited; inspect {node['log']}")


def parse_slots(reply, h):
    require(reply[0] == "*" and isinstance(reply[1], list), f"invalid CLUSTER SLOTS reply: {reply!r}")
    ranges = []
    for row in reply[1]:
        require(row[0] == "*" and len(row[1]) == 3, f"expected three primaries without replicas: {row!r}")
        start, end, owner = row[1]
        require(start[0] == end[0] == ":" and owner[0] == "*", f"invalid slot range: {row!r}")
        ip, port, identity, *_ = owner[1]
        require(port[0] == ":", f"invalid owner port: {row!r}")
        ranges.append([int(start[1]), int(end[1]), h.topology.bulk(ip), int(port[1]), h.topology.bulk(identity)])
    return sorted(ranges)


def cluster_snapshot(nodes, h):
    check_alive(nodes)
    rows = []
    for node in nodes:
        info = h.topology.bulk(h.topology.request(node["port"], "CLUSTER", "INFO"))
        require(info is not None, "CLUSTER INFO did not return a bulk string")
        values = dict(line.split(":", 1) for line in info.splitlines() if ":" in line)
        slots = parse_slots(h.topology.request(node["port"], "CLUSTER", "SLOTS"), h)
        names = h.topology.bulk(h.topology.request(node["port"], "CLUSTER", "NODES"))
        rows.append(dict(node=node["name"], port=node["port"], info=values, slots=slots, nodes=names))
    return rows


def snapshot_ok(rows, expected):
    fields = {"cluster_state": "ok", "cluster_slots_assigned": "16384", "cluster_slots_ok": "16384",
              "cluster_slots_pfail": "0", "cluster_slots_fail": "0", "cluster_known_nodes": "3", "cluster_size": "3"}
    return all(all(row["info"].get(k) == v for k, v in fields.items()) and row["slots"] == expected for row in rows)


def connection_capacity(args, h, nodes, directory):
    """Observe admission capacity before any driver or measured-phase sample."""
    count = max(args.clients) + 1  # One connection per driver plus a control connection.
    require(count <= CONNECTION_LIMIT, "connection preflight exceeds the fixed service limit")
    report = dict(schema="pr158-session-f-connection-capacity-v1", complete=False,
                  started_utc=utc_now(), expected_maxclients=CONNECTION_LIMIT,
                  driver_connections=max(args.clients), control_connections=1,
                  simultaneous_connections_per_node=count, ping_rounds=2, nodes=[])
    path = directory / "connection-capacity.json"
    save_json(path, report)

    def close(connection, record):
        try:
            connection.close()
            record["closed"] = True
        except BaseException as error:
            record["close_error"] = repr(error)
            raise

    def request(connection, row, index, parts, round_number=None):
        event = dict(connection=index, command=list(parts))
        if round_number is not None:
            event["round"] = round_number
        row["requests"].append(event)
        try:
            event["reply"] = connection.request(*parts)
            return event["reply"]
        except BaseException as error:
            event["error"] = repr(error)
            raise

    try:
        with ExitStack() as stack:
            pools = []
            for node in nodes:
                row = dict(node=node["name"], port=node["port"], connections=[], requests=[])
                report["nodes"].append(row)
                connections = []
                for index in range(count):
                    record = dict(index=index, opened=False, closed=False)
                    row["connections"].append(record)
                    try:
                        connection = h.wire.Connection(node["port"])
                    except BaseException as error:
                        record["open_error"] = repr(error)
                        raise
                    record["opened"] = True
                    stack.callback(close, connection, record)
                    connections.append(connection)
                pools.append((row, connections))
            # Keep every connection on every node alive until both passes finish.
            expected = ["*", [["$", b"maxclients".hex()],
                               ["$", str(CONNECTION_LIMIT).encode().hex()]]]
            for row, connections in pools:
                reply = request(connections[0], row, 0, ("CONFIG", "GET", "maxclients"))
                require(reply == expected,
                        f"{row['node']} must report CONFIG GET maxclients={CONNECTION_LIMIT}; got {reply!r}")
            for round_number in range(2):
                for row, connections in pools:
                    for index, connection in enumerate(connections):
                        reply = request(connection, row, index, ("PING",), round_number)
                        require(reply == ["+", "PONG"],
                                f"{row['node']} connection {index} failed capacity PING: {reply!r}")
        report["complete"] = True
    except BaseException as error:
        report["failure"] = repr(error)
        raise
    finally:
        report["all_opened_connections_closed"] = all(
            not connection["opened"] or connection["closed"]
            for node in report["nodes"] for connection in node["connections"])
        report["ended_utc"] = utc_now()
        save_json(path, report)
    return report


@contextmanager
def fixture(args, h, binary, surface, masks, directory, used_ports):
    cluster = surface == "cluster"
    count = 3 if cluster else 1
    nodes = []
    # Compute placement independently, then check the server's KEYSLOT reply.
    import binascii
    slot = binascii.crc_hqx(b"f-bench", 0) & 16383
    owner_index = next(i for i, (low, high) in enumerate(RANGES) if low <= slot <= high) if cluster else 0
    with ExitStack() as stack:
        reservations = Reservations(count * (2 if cluster else 1), used_ports)
        stack.callback(reservations.close)
        for i in range(count):
            port = reservations.ports[i]
            bus = reservations.ports[count+i] if cluster else None
            pins = masks["owner"] if i == owner_index else masks["peer"]
            node_dir = directory / f"node-{i}"
            node_dir.mkdir()
            # The second positional parameter is a connection limit, not a worker count.
            # Keep room for every client plus control/probe connections on every arm.
            command = [str(binary), f"127.0.0.1:{port}", str(CONNECTION_LIMIT)]
            if cluster:
                command += ["--cluster-enabled", "yes", "--cluster-bus-port-protected-mode", "no",
                            "--cluster-port", str(bus), "--cluster-config-file", str(node_dir / "nodes.conf"),
                            "--cluster-node-timeout", str(args.node_timeout_ms)]
            log_path = node_dir / "server.log"
            log = stack.enter_context(log_path.open("wb"))
            reservations.release(i)
            if cluster:
                reservations.release(count+i)
            child = subprocess.Popen(command, cwd=node_dir, stdout=log, stderr=log,
                                     preexec_fn=lambda pins=pins: os.sched_setaffinity(0, pins))
            stack.callback(stop_child, child)
            node = dict(name=f"node-{i}", child=child, pid=child.pid, port=port, bus=bus,
                        cpus=pins, connection_limit=CONNECTION_LIMIT, owner=i == owner_index,
                        command=command, log=str(log_path))
            nodes.append(node)
            save_json(directory / "processes.json", [{k: v for k, v in n.items() if k != "child"} for n in nodes])

            def ready(port=port):
                check_alive(nodes)
                return h.topology.request(port, "PING") == ["+", "PONG"]

            h.topology.wait_for(ready, args.startup_timeout)
        connection_capacity(args, h, nodes, directory)
        owner = nodes[owner_index]
        expected = None
        initial = None
        if cluster:
            identities = []
            for i, node in enumerate(nodes):
                require(h.topology.request(node["port"], "CLUSTER", "SET-CONFIG-EPOCH", i+1) == ["+", "OK"],
                        "cannot assign initial config epoch")
                require(h.topology.request(node["port"], "CLUSTER", "ADDSLOTSRANGE", *RANGES[i]) == ["+", "OK"],
                        "cannot assign primary slot range")
                identities.append(h.topology.bulk(h.topology.request(node["port"], "CLUSTER", "MYID")))
            require(len(set(identities)) == 3 and all(identities), "node IDs must be distinct")
            expected = [[low, high, "127.0.0.1", node["port"], identity]
                        for (low, high), node, identity in zip(RANGES, nodes, identities)]
            for source in nodes:
                for target in nodes:
                    if source is not target:
                        require(h.topology.request(source["port"], "CLUSTER", "MEET", "127.0.0.1",
                                                   target["port"], target["bus"]) == ["+", "OK"], "CLUSTER MEET failed")

            def converged():
                state = cluster_snapshot(nodes, h)
                return state if snapshot_ok(state, expected) else False

            initial = h.topology.wait_for(converged, args.startup_timeout)
            # Let the normal gossip loop settle before any measured phase.
            time.sleep(args.settle_ms / 1000)
            initial = cluster_snapshot(nodes, h)
            require(snapshot_ok(initial, expected), "topology lost agreement during settlement")
            require(h.topology.request(owner["port"], "CLUSTER", "KEYSLOT", TAG + ":probe") == [":", str(slot)],
                    "Python placement and server KEYSLOT disagree")
        probe = TAG + ":topology-probe"
        for node in nodes:
            expected_reply = ["+", "OK"] if node is owner else ["-", f"MOVED {slot} 127.0.0.1:{owner['port']}"]
            require(h.topology.request(node["port"], "SET", probe, "value") == expected_reply,
                    "expected exactly one write owner and exact MOVED replies")
        require(h.topology.bulk(h.topology.request(owner["port"], "GET", probe)) == "value", "probe GET failed")
        require(h.topology.request(owner["port"], "DEL", probe) == [":", "1"], "probe cleanup failed")
        save_json(directory / "topology-before.json", dict(slot=slot, owner=owner["name"], expected=expected, snapshot=initial))
        yield nodes, owner, expected, slot


def sampled_nodes(nodes, h):
    rows = []
    check_alive(nodes)
    for node in nodes:
        began = time.monotonic_ns()
        sample = h.common.sample(node["pid"])
        ended = time.monotonic_ns()
        require(all(k in sample for k in ("cpu_ns", "rss_kib", "pss_kib", "peak_rss_kib")),
                f"incomplete process sample for {node['name']}")
        rows.append(dict(node=node["name"], pid=node["pid"], owner=node["owner"],
                         sample_begin_monotonic_ns=began, sample_end_monotonic_ns=ended, **sample))
    return rows


def load_histogram(path):
    hist = Counter()
    for line in path.read_text().splitlines():
        ns, count = map(int, line.split())
        require(ns >= 0 and count > 0, f"invalid histogram row in {path}")
        hist[ns] += count
    return hist


def measure(args, h, nodes, owner, scenario, clients, masks, directory):
    children = []
    events = []
    commands = []
    minimum_per_client = math.ceil(args.min_pooled_batches / clients)
    with ExitStack() as stack:
        # Retain partial barrier evidence on failure, without doing filesystem
        # writes between the run token and the measured CPU endpoint.
        stack.callback(save_json, directory / "driver-events.json", events)
        for i in range(clients):
            prefix = f"{TAG}:c{i}:"
            overrides = dict(OWNER=prefix, KEYS=str(args.keys), RESIDENT_KEYS=str(args.keys),
                             KEY_BYTES="8", VALUE_BYTES=str(args.value_bytes), PIPELINE=str(PIPELINE),
                             BATCH_LIMIT=str(args.max_batches), MIN_BATCHES=str(minimum_per_client),
                             MAX_MS=str(args.max_ms), HISTOGRAM=str(directory / f"client-{i}.hist"))
            env = dict(os.environ)
            # An inherited budget must not silently truncate one of the arms.
            env.pop("REQUEST_BYTE_LIMIT", None)
            env.update(overrides)
            command = [str(args.wire_driver), "tcp", str(owner["port"]), scenario, str(args.ms)]
            pins = [masks["client"][i % len(masks["client"])]]
            log = stack.enter_context((directory / f"client-{i}.stderr.log").open("wb"))
            child = subprocess.Popen(command, cwd=directory, env=env, stdin=subprocess.PIPE,
                                     stdout=subprocess.PIPE, stderr=log, text=True, bufsize=1,
                                     preexec_fn=lambda pins=pins: os.sched_setaffinity(0, pins))
            stack.callback(child.stdout.close)
            stack.callback(child.stdin.close)
            stack.callback(stop_child, child)
            children.append(child)
            commands.append(dict(client=i, pid=child.pid, command=command, cpus=pins, environment=overrides))
        save_json(directory / "drivers.json", commands)

        def receive(expected, timeout):
            deadline = time.monotonic() + timeout
            rows = []
            for i, child in enumerate(children):
                remaining = deadline - time.monotonic()
                require(remaining > 0, f"{expected} barrier deadline exceeded")
                value = h.common.read_result(child, remaining)
                events.append(dict(client=i, observed_utc=utc_now(), monotonic_ns=time.monotonic_ns(), value=value))
                if expected is not None:
                    require(value == {"phase": expected}, f"unexpected driver phase: {value!r}")
                rows.append(value)
            return rows

        receive("ready", args.driver_timeout)
        before = sampled_nodes(nodes, h)
        start = time.monotonic_ns()
        for child in children:
            child.stdin.write("run\n")
            child.stdin.flush()
        released = time.monotonic_ns()
        receive("measured", args.max_ms / 1000 + args.driver_timeout)
        end = time.monotonic_ns()
        after = sampled_nodes(nodes, h)
        save_json(directory / "process-samples.json", dict(before=before, after=after,
                  release_begin_monotonic_ns=start, release_end_monotonic_ns=released,
                  measured_barriers_observed_monotonic_ns=end))
        for child in children:
            child.stdin.write("finish\n")
            child.stdin.flush()
        results = receive(None, args.driver_timeout)
        for i, (child, row) in enumerate(zip(children, results)):
            require(child.wait(timeout=args.driver_timeout) == 0, f"driver {i} exited unsuccessfully")
            require(row.get("final_state_verified") is True and row.get("debug_assertions") is False,
                    "wire driver did not verify the final state or was compiled with debug assertions")
            require(row["commands"] == row["batches"] * PIPELINE and row["batches"] > 0 and row["seconds"] > 0,
                    "wire driver counts disagree with the requested P16 workload")
        check_alive(nodes)
    histogram = Counter()
    for i, row in enumerate(results):
        hist = load_histogram(directory / f"client-{i}.hist")
        require(sum(hist.values()) == row["batches"], f"client {i} histogram count differs from measured batches")
        histogram.update(hist)
    batches = sum(row["batches"] for row in results)
    command_count = sum(row["commands"] for row in results)
    require(sum(histogram.values()) == batches, "pooled histogram count differs from measured batches")
    (directory / "pooled.hist").write_text("".join(f"{ns} {count}\n" for ns, count in sorted(histogram.items())))
    wall_seconds = (end-start) / 1e9
    seconds = results[0]["seconds"] if clients == 1 else wall_seconds
    per_node = []
    for first, last in zip(before, after):
        require(first["pid"] == last["pid"] and last["cpu_ns"] >= first["cpu_ns"], "process identity/CPU clock changed")
        delta = last["cpu_ns"] - first["cpu_ns"]
        per_node.append(dict(node=last["node"], pid=last["pid"], owner=last["owner"], cpu_total_ns=delta,
                             cpu_ns_per_command=delta / command_count, rss_kib=last["rss_kib"],
                             pss_kib=last["pss_kib"], lifetime_peak_rss_kib=last["peak_rss_kib"],
                             cpu_sample_window_seconds=(last["sample_begin_monotonic_ns"] - first["sample_begin_monotonic_ns"]) / 1e9))
    owner_metric = next(row for row in per_node if row["owner"])
    reportable = (all(row["minimum_batches_met"] and row["seconds"] >= args.ms / 1000 for row in results)
                  and batches >= args.min_pooled_batches)
    return dict(commands=command_count, batches=batches, seconds=seconds, barrier_wall_seconds=wall_seconds,
                elapsed_kind="driver measured seconds" if clients == 1 else "all-clients barrier wall seconds",
                release_skew_ns=released-start, commands_per_second=command_count/seconds,
                barrier_wall_commands_per_second=command_count/wall_seconds,
                p50_us=h.common.quantile(histogram, 50), p99_us=h.common.quantile(histogram, 99),
                cpu_ns_per_command=sum(row["cpu_total_ns"] for row in per_node) / command_count,
                owner_cpu_ns_per_command=owner_metric["cpu_ns_per_command"],
                rss_kib=sum(row["rss_kib"] for row in per_node), pss_kib=sum(row["pss_kib"] for row in per_node),
                owner_rss_kib=owner_metric["rss_kib"], owner_pss_kib=owner_metric["pss_kib"],
                per_node=per_node, per_client=results, final_state_verified=True, reportable=reportable,
                min_batches_per_client=minimum_per_client, min_pooled_batches=args.min_pooled_batches)


def run_cell(args, h, identities, masks, used_ports, cell):
    directory = args.outdir / cell["name"]
    directory.mkdir()
    start = utc_now()
    binary = Path(identities[cell["binary_role"]]["binary"])
    with h.wire.recording() as traces:
        try:
            with fixture(args, h, binary, cell["surface"], masks, directory, used_ports) as (nodes, owner, expected, slot):
                if expected is not None:
                    for i in range(cell["clients"]):
                        for key_index in (0, args.keys-1):
                            key = f"{TAG}:c{i}:k{key_index:07d}"
                            require(h.topology.request(owner["port"], "CLUSTER", "KEYSLOT", key) == [":", str(slot)],
                                    "driver key is not pinned to the chosen owner")
                row = measure(args, h, nodes, owner, cell["workload"], cell["clients"], masks, directory)
                if expected is not None:
                    final = cluster_snapshot(nodes, h)
                    require(snapshot_ok(final, expected), "topology/health changed across the measured phase")
                    save_json(directory / "topology-after.json", final)
                result = dict(**cell, **row, started_utc=start, ended_utc=utc_now(),
                              binary_sha256=identities[cell["binary_role"]]["sha256"],
                              pipeline=PIPELINE, keys_per_client=args.keys, value_bytes=args.value_bytes,
                              mode="memory", directory=str(directory), owner_slot=slot,
                              owner_port=owner["port"], topology_verified=expected is not None,
                              cpu_sharing_allowed=args.allow_cpu_sharing,
                              client_affinity=[masks["client"][i % len(masks["client"])] for i in range(cell["clients"])])
                save_json(directory / "result.json", result)
                return result
        except BaseException as error:
            save_json(directory / "failure.json", dict(started_utc=start, ended_utc=utc_now(),
                      error=repr(error), traceback=traceback.format_exc(), cell=cell))
            raise
        finally:
            save_json(directory / "topology-wire.json", traces)


def schedule(args):
    rng = random.Random(args.seed)
    cells = []
    for stage, blocks, arms in (("aa", args.aa_blocks, (("A1", "baseline"), ("A2", "baseline"))),
                                ("ab", args.ab_blocks, (("A", "baseline"), ("B", "candidate")))):
        for block in range(blocks):
            cases = list(enumerate(itertools.product(("standalone", "cluster"), ("get", "mixed50"),
                                                    getattr(args, "clients", (1, 4)))))
            rng.shuffle(cases)
            for ordinal, (surface, workload, clients) in cases:
                ordered = arms if (ordinal+block) % 2 == 0 else tuple(reversed(arms))
                for position, (arm, binary_role) in enumerate(ordered):
                    name = f"{stage}-b{block:02d}-{surface}-{workload}-c{clients}-p{position}-{arm}"
                    cells.append(dict(stage=stage, block=block, arm=arm, binary_role=binary_role,
                                      surface=surface, workload=workload, clients=clients,
                                      position=position, name=name))
    return cells


def assess_aa(rows, args):
    """Fixed per-case median paired ratios; never correct A/B with A/A drift."""
    expected = set(itertools.product(("standalone", "cluster"), ("get", "mixed50"),
                                     getattr(args, "clients", (1, 4))))
    groups = defaultdict(lambda: defaultdict(dict))
    errors = []
    for row in rows:
        if row.get("stage") != "aa":
            errors.append("A/A gate must run before any A/B row exists")
            continue
        case = (row.get("surface"), row.get("workload"), row.get("clients"))
        arm, block = row.get("arm"), row.get("block")
        if case not in expected or arm not in ("A1", "A2") or block not in range(args.aa_blocks):
            errors.append("unexpected A/A case, arm or block: " + repr((case, arm, block)))
            continue
        if arm in groups[case][block]:
            errors.append("duplicate A/A arm: " + repr((case, arm, block)))
        groups[case][block][arm] = row
    cases = []
    for case in sorted(expected):
        paired = {metric: [] for metric in AA_BOUNDS}
        pairs = []
        local_errors = []
        for block in range(args.aa_blocks):
            arms = groups[case][block]
            if set(arms) != {"A1", "A2"}:
                local_errors.append(f"block {block}: missing A1 or A2")
                continue
            ratios = {}
            for metric in AA_BOUNDS:
                values = [arms[arm].get(metric) for arm in ("A1", "A2")]
                if not all(isinstance(v, (int, float)) and not isinstance(v, bool)
                           and math.isfinite(v) and v > 0 for v in values):
                    local_errors.append(f"block {block}: missing, zero or nonfinite {metric}")
                    continue
                ratio = values[1] / values[0]
                if not math.isfinite(ratio) or ratio <= 0:
                    local_errors.append(f"block {block}: nonfinite or zero {metric} ratio")
                    continue
                ratios[metric] = ratio
                paired[metric].append(ratio)
            pairs.append(dict(block=block, ratios=ratios))
        gates = {}
        for metric, bounds in AA_BOUNDS.items():
            median = statistics.median(paired[metric]) if len(paired[metric]) == args.aa_blocks else None
            if median is not None and not math.isfinite(median):
                local_errors.append(f"nonfinite {metric} median ratio")
                median = None
            passed = median is not None and bounds[0] <= median <= bounds[1]
            gates[metric] = dict(median_paired_ratio=median, inclusive_bounds=bounds, passed=passed)
        passed = not local_errors and all(gate["passed"] for gate in gates.values())
        cases.append(dict(surface=case[0], workload=case[1], clients=case[2], pairs=pairs,
                          gates=gates, errors=local_errors, passed=passed))
    return dict(passed=not errors and all(case["passed"] for case in cases), errors=errors, cases=cases,
                ratio="A2/A1", statistic="per-case median of paired ratios", pairs_per_case=args.aa_blocks,
                failure_action="retain A/A evidence and stop before the first A/B fixture; no automatic retry, threshold adjustment or drift subtraction")


def summarize(rows):
    groups = defaultdict(dict)
    for row in rows:
        groups[(row["stage"], row["surface"], row["workload"], row["clients"], row["block"])][row["arm"]] = row
    metrics = ("commands_per_second", "p99_us", "cpu_ns_per_command", "owner_cpu_ns_per_command", "rss_kib", "pss_kib")
    values = defaultdict(lambda: defaultdict(list))
    for (stage, surface, workload, clients, block), arms in sorted(groups.items()):
        left, right = ("A1", "A2") if stage == "aa" else ("A", "B")
        if left not in arms or right not in arms:
            continue
        for metric in metrics:
            first, last = arms[left][metric], arms[right][metric]
            require(first > 0, f"invalid denominator for {metric}")
            values[(stage, surface, workload, clients)][metric].append(dict(block=block,
                    left=first, right=last, ratio=last/first, percent_change=(last/first-1)*100))
    output = []
    for (stage, surface, workload, clients), metrics_rows in sorted(values.items()):
        summary = dict(stage=stage, surface=surface, workload=workload, clients=clients, metrics={})
        for metric, pairs in metrics_rows.items():
            changes = [pair["percent_change"] for pair in pairs]
            summary["metrics"][metric] = dict(pairs=pairs, median_percent_change=statistics.median(changes),
                                               min_percent_change=min(changes), max_percent_change=max(changes),
                                               max_absolute_percent_change=max(map(abs, changes)))
        output.append(summary)
    return dict(comparisons=output,
                interpretation="Descriptive paired ratios only. A/A uses identical server bytes. No statistical-confidence or production-P99 claim follows from the block count alone.",
                latency="Nearest-rank pooled batch histogram upper bounds (<0.1% quantization); closed loop; includes exact reply checks; no coordinated-omission correction.",
                resources="CPU sums all service processes between ready and measured barriers. RSS/PSS are measured-end endpoints before final-state verification. Per-node owner metrics are also retained.",
                runner_limitations=("CPU sharing was explicitly enabled. These results describe the recorded constrained runner, not exclusive physical cores or unconstrained scaling. Exact overlaps, client assignments, CPU model and observed cgroup limits are in metadata.json."
                                    if any(row.get("cpu_sharing_allowed") for row in rows) else
                                    "Strict physical-group affinity was used; affinity alone does not reserve host or VM cores exclusively."))


def interrupted(signum, _frame):
    raise KeyboardInterrupt(f"received signal {signum}")


def expired(_signum, _frame):
    raise TimeoutError("whole-experiment deadline exceeded")


def main():
    entry_monotonic_ns = time.monotonic_ns()
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    for option in ("repo", "baseline", "candidate", "wire-driver", "baseline-receipt", "candidate-receipt", "heavy-lock", "outdir"):
        parser.add_argument("--" + option, required=True, type=Path)
    parser.add_argument("--wire-receipt", type=Path,
                        help="independent pr158-std-wire-v1 receipt; required when using session B server manifests")
    parser.add_argument("--clock-utc", required=True,
                        help="fresh external UTC reading; YYYY-MM-DD HH:MM:SS UTC or ISO 8601 UTC")
    parser.add_argument("--clock-source", choices=("clock-tool", "ci-runner"), default="clock-tool",
                        help="source of the external --clock-utc anchor; default clock-tool, explicit ci-runner for CI wall-clock UTC")
    parser.add_argument("--owner-cpus")
    parser.add_argument("--peer-cpus")
    parser.add_argument("--client-cpus")
    parser.add_argument("--clients", type=client_counts, default=[1, 4],
                        help="comma-separated client counts from 1,2,4; default 1,4")
    parser.add_argument("--allow-cpu-sharing", action="store_true",
                        help="explicitly allow shared logical/physical CPU placement; record runner limits and round-robin client affinity")
    parser.add_argument("--aa-blocks", type=int, default=2)
    parser.add_argument("--ab-blocks", type=int, default=2)
    parser.add_argument("--ms", type=int, default=1000)
    parser.add_argument("--max-ms", type=int, default=5000)
    parser.add_argument("--min-pooled-batches", type=int, default=1000)
    parser.add_argument("--max-batches", type=int, default=1000000)
    parser.add_argument("--keys", type=int, default=64)
    parser.add_argument("--value-bytes", type=int, default=32)
    parser.add_argument("--node-timeout-ms", type=int, default=5000)
    parser.add_argument("--settle-ms", type=int, default=500)
    parser.add_argument("--startup-timeout", type=float, default=20)
    parser.add_argument("--driver-timeout", type=float, default=30)
    parser.add_argument("--total-timeout", type=float, default=900)
    parser.add_argument("--seed", type=int, default=15820261211)
    args = parser.parse_args()
    set_utc_anchor(args.clock_utc, entry_monotonic_ns)
    require(all(n >= 2 and n % 2 == 0 for n in (args.aa_blocks, args.ab_blocks)),
            "A/A and A/B block counts must both be positive even numbers >=2")
    require(args.keys >= PIPELINE and args.keys % PIPELINE == 0, "KEYS must be a positive multiple of 16")
    require(0 < args.ms <= args.max_ms and args.min_pooled_batches >= 1000 and args.max_batches >= args.min_pooled_batches,
            "invalid duration/sample bounds")
    require(args.value_bytes > 0 and args.node_timeout_ms > 0 and 0 <= args.settle_ms <= 10000,
            "invalid payload, node timeout or settle interval")
    require(all(t > 0 for t in (args.startup_timeout, args.driver_timeout, args.total_timeout)), "timeouts must be positive")
    for key in ("repo", "baseline", "candidate", "wire_driver", "baseline_receipt", "candidate_receipt"):
        setattr(args, key, getattr(args, key).resolve(strict=True))
    if args.wire_receipt is not None:
        args.wire_receipt = args.wire_receipt.resolve(strict=True)
    args.outdir = args.outdir.resolve()
    args.heavy_lock = args.heavy_lock.resolve()
    require(args.outdir != args.repo and args.repo not in args.outdir.parents, "keep result artifacts outside the frozen repository")
    require(not args.outdir.exists(), "output directory already exists; retain old evidence and use a fresh path")
    signal.signal(signal.SIGTERM, interrupted)
    signal.signal(signal.SIGALRM, expired)
    with exclusive_lock(args.heavy_lock) as lock:
        h = helpers(args.repo)
        masks = cpu_masks(args, h)
        placement = cpu_evidence(args, masks)
        original_affinity = sorted(os.sched_getaffinity(0))
        # Control uses the recorded peer mask. In the explicit sharing mode,
        # this can overlap owner/client CPUs and is included in the limitations.
        os.sched_setaffinity(0, masks["peer"])
        try:
            identities = {role: identify(getattr(args, role), getattr(args, role + "_receipt"), h)
                          for role in ("baseline", "candidate")}
            require_comparable(identities)
            wire_identity = identify_wire(args.wire_driver, args.wire_receipt, identities, h)
            wire_sha = wire_identity["sha256"]
            helper_hashes = {str(path): h.common.digest(path) for path in h.paths}
            cells = schedule(args)
            args.outdir.mkdir(parents=True, exist_ok=False)
            retain_receipts(args.outdir / "receipts", identities, wire_identity)
            metadata = dict(started_utc=utc_now(), arguments=vars(args), lock=lock, identities=identities,
                            clock=dict(source=args.clock_source, anchor_input=args.clock_utc,
                                       source_description=("clock tool UTC observation supplied via --clock-utc"
                                                           if args.clock_source == "clock-tool" else
                                                           "CI runner wall-clock UTC supplied externally via --clock-utc"),
                                       anchor_utc=UTC_ANCHOR.isoformat(),
                                       anchor_monotonic_ns=UTC_ANCHOR_MONOTONIC_NS,
                                       method="external anchor UTC plus monotonic elapsed; script does not read host wall clock; source-observation-to-process-entry delay is not measured"),
                            wire_driver_sha256=wire_sha, wire_driver_identity=wire_identity, helper_sha256=helper_hashes,
                            platform=dict(zip(("sysname", "nodename", "release", "version", "machine"), os.uname())),
                            original_affinity=original_affinity, cpu_masks=masks,
                            cpu_placement=placement, client_counts=args.clients,
                            cpu_siblings={str(cpu): physical_cpu_key(cpu) for cpu in original_affinity},
                            environment={k: v for k, v in os.environ.items() if k.startswith("NAZO_") or k in ("MALLOC_CONF", "RUST_LOG")},
                            schedule=cells, pipeline=PIPELINE, hash_tag=TAG,
                            aa_gate=dict(state="pending", inclusive_bounds=AA_BOUNDS,
                                         statistic="per-case median paired A2/A1; checked before any A/B fixture"),
                            port_reservation="Data/bus sockets reserved together, unique across this schedule, released just before each spawn. The server cannot inherit listener fds, so a competing bind causes failure rather than retry/substitution.",
                            scope="Native Memory throughput. Cluster topology config is persisted normally. No WAL/Sync throughput, crash-durability, or failover-under-load claim.",
                            complete=False)
            save_json(args.outdir / "metadata.json", metadata)
            rows = []
            used_ports = set()
            signal.setitimer(signal.ITIMER_REAL, args.total_timeout)
            try:
                with (args.outdir / "runs.jsonl").open("w") as log:
                    for cell in cells:
                        if cell["stage"] == "ab" and metadata["aa_gate"]["state"] == "pending":
                            gate = assess_aa(rows, args)
                            save_json(args.outdir / "aa-gate.json", gate)
                            metadata["aa_gate"].update(state="passed" if gate["passed"] else "failed",
                                                       checked_utc=utc_now(), result=str(args.outdir / "aa-gate.json"))
                            save_json(args.outdir / "metadata.json", metadata)
                            require(gate["passed"], "A/A validity gate failed; no A/B cell was started; inspect aa-gate.json")
                        row = run_cell(args, h, identities, masks, used_ports, cell)
                        rows.append(row)
                        print(json.dumps(row, sort_keys=True), file=log, flush=True)
                        print(json.dumps({k: row[k] for k in ("name", "commands_per_second", "p99_us", "cpu_ns_per_command", "rss_kib", "pss_kib", "batches", "reportable")}), flush=True)
                        save_json(args.outdir / "summary.json", summarize(rows))
                        require(row["reportable"], "sample minimum or requested duration not met; retained cell is not reportable")
                require(helper_hashes == {str(path): h.common.digest(path) for path in h.paths}, "harness/helper source changed during execution")
                for role, identity in identities.items():
                    require(h.common.digest(identity["binary"]) == identity["sha256"], f"{role} server changed during execution")
                    require(h.common.digest(identity["receipt_path"]) == identity["receipt_sha256"],
                            f"{role} receipt changed during execution")
                require(h.common.digest(args.wire_driver) == wire_sha, "wire driver changed during execution")
                if args.wire_receipt is not None:
                    require(h.common.digest(args.wire_receipt) == wire_identity["receipt_sha256"],
                            "independent wire receipt changed during execution")
                metadata["complete"] = True
                metadata["completed_cells"] = len(rows)
            except BaseException as error:
                metadata["failure"] = dict(error=repr(error), traceback=traceback.format_exc(), completed_cells=len(rows))
                raise
            finally:
                signal.setitimer(signal.ITIMER_REAL, 0)
                metadata["ended_utc"] = utc_now()
                save_json(args.outdir / "metadata.json", metadata)
        finally:
            os.sched_setaffinity(0, original_affinity)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
