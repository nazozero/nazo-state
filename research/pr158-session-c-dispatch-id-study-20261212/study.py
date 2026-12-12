#!/usr/bin/env python3
"""Session C: parent/dispatch_id study on native ARM."""
import argparse
import collections
import datetime
import hashlib
import json
import math
import os
from pathlib import Path
import re
import select
import shlex
import shutil
import signal
import socket
import statistics
import subprocess
import sys
import time
import tomllib
import traceback

HERE = Path(__file__).resolve().parent
PREFIX = "research/pr158-session-c-dispatch-id-study-20261212/"
PRODUCT_COMMIT = "593384296395e922392b1c5e895fc769dee1e842"
PRODUCT_TREE = "dbfc0b8d4d255983c5ce4052f62194ef68f5db9b"
PRODUCT_BLOBS = {'crates/nazo-state-server/build.rs': 'f090432aa168f57a87fb09749a8681acfe8aa65b', 'crates/nazo-state-server/src/commands.rs': '69fc1f78222319d56b8600d99309b25cfd65c8d2', 'crates/nazo-state-server/src/commands/dispatch_id.rs': '02337ef5afa8ec53e5d323e2466d8bc6e2c233a2', 'crates/nazo-state-server/src/commands/metadata.rs': '22630fc746cfe7791a82fca06f41fcf7f10183b1', 'crates/nazo-state-server/src/diagnostics.rs': 'af960c268446994af77159eb4ff9245bdb98d262', 'crates/nazo-state-server/src/embedded.rs': 'dbe9cfc9411740eccbcaff769438413d1f8196fe', 'crates/nazo-state-server/src/engine.rs': '1e7ec6b53860b3a5271cce9dbef7bde16239693c', 'crates/nazo-state-server/src/lib.rs': 'bdcbd62e5eaacc6d88c64f97021db58a93e50326'}
PRODUCT_PATHS = ('crates/nazo-state-server/build.rs', 'crates/nazo-state-server/src/commands.rs', 'crates/nazo-state-server/src/commands/metadata.rs', 'crates/nazo-state-server/src/commands/dispatch_id.rs', 'crates/nazo-state-server/src/diagnostics.rs', 'crates/nazo-state-server/src/embedded.rs', 'crates/nazo-state-server/src/engine.rs', 'crates/nazo-state-server/src/lib.rs')
PROBE_PATH = "crates/nazo-state-server/tests/linux/ordered_pipeline_probe.c"
ACTIVE = set()
DEADLINE = float("inf")
ANSI = re.compile(r"\x1b(?:\[[0-?]*[ -/]*[@-~]|\][^\x07\x1b]*(?:\x07|\x1b\\))")
BUILD_RESOURCE_SCOPE = (
    "A fresh Python wrapper runs only the build child, then records "
    "getrusage(RUSAGE_CHILDREN). max_rss_kib is the Linux-reported maximum for "
    "that child and its waited-for descendants, not the sum or concurrent peak "
    "RSS of the process tree. Parent compiles dependencies; dispatch_id reuses dependency "
    "artifacts after cleaning first-party packages. Whole-build wall/CPU/RSS are "
    "resource observations, not an isolated monomorphization or build-time benefit claim."
)
METRICS = (
    "commands_per_second", "server_cpu_ns_per_command",
    "client_cpu_ns_per_command", "total_cpu_ns_per_command", "batch_p99_us",
    "server_rss_kib", "server_pss_kib", "client_rss_kib", "client_pss_kib",
    "total_rss_kib", "total_pss_kib",
)

EMBEDDED_METRICS = ("commands_per_second", "total_cpu_ns_per_command", "batch_p99_us",
                    "total_rss_kib", "total_pss_kib")
TCP_SCOPE = "Every service thread plus all independent client processes; live server/client/total RSS and PSS."
EMBEDDED_SCOPE = "Entire Embedded driver and service in the same process; no server/client split."


def metrics_for(case):
    return METRICS if case["surface"] == "tcp" else EMBEDDED_METRICS


def scope_for(case):
    return TCP_SCOPE if case["surface"] == "tcp" else EMBEDDED_SCOPE


def require(condition, message):
    if not condition:
        raise RuntimeError(message)


def build_resource_values(path):
    require(path.stat().st_size <= 4096, "oversized build resource receipt")
    values = json.loads(path.read_text())
    require(isinstance(values, dict) and set(values) == {
        "wall_seconds", "user_seconds", "system_seconds", "max_rss_kib", "returncode"
    }, "build resource receipt fields")
    for field in ("wall_seconds", "user_seconds", "system_seconds"):
        require(type(values[field]) in (int, float) and math.isfinite(values[field])
                and values[field] >= 0, "invalid build resource time: " + field)
    require(type(values["max_rss_kib"]) is int and values["max_rss_kib"] >= 0,
            "invalid build maximum RSS")
    require(type(values["returncode"]) is int, "invalid build resource return code")
    return values


def utc():
    return datetime.datetime.now(datetime.timezone.utc).isoformat()


def sha(path):
    with Path(path).open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def save(path, value):
    path = Path(path)
    path.parent.mkdir(parents=True, exist_ok=True)
    temporary = path.with_suffix(path.suffix + ".tmp")
    temporary.write_text(json.dumps(value, indent=2, sort_keys=True) + "\n")
    temporary.replace(path)


def progress(event, **values):
    print(json.dumps(dict(event=event, utc=utc(), **values)), flush=True)


def limit_logs(directory):
    """Keep bounded diagnostic ends, with the original byte count and digest."""
    for path in directory.rglob("*.log"):
        size = path.stat().st_size
        if size <= 262144:
            continue
        digest = sha(path)
        with path.open("rb") as stream:
            first = stream.read(32768)
            stream.seek(-229376, os.SEEK_END)
            last = stream.read()
        path.write_bytes(first + b"\n[bounded log; see adjacent retention receipt]\n" + last)
        save(path.with_suffix(".retention.json"), dict(original_bytes=size, original_sha256=digest,
             retained_first_bytes=32768, retained_last_bytes=229376))


def timeout(seconds):
    remaining = DEADLINE - time.monotonic()
    if remaining <= 0:
        raise TimeoutError("study deadline")
    return min(seconds, remaining)


def stop(child):
    if child.poll() is None:
        try:
            os.killpg(child.pid, signal.SIGTERM)
            child.wait(timeout=3)
        except subprocess.TimeoutExpired:
            os.killpg(child.pid, signal.SIGKILL)
            child.wait(timeout=5)
        except ProcessLookupError:
            child.wait(timeout=5)
    ACTIVE.discard(child)


def spawn(command, *, cpus=None, **kwargs):
    affinity = None if cpus is None else lambda: os.sched_setaffinity(0, cpus)
    child = subprocess.Popen(command, start_new_session=True, preexec_fn=affinity, **kwargs)
    ACTIVE.add(child)
    return child


class Pipe:
    """Bound the complete line, including a process that writes a partial line."""
    def __init__(self, child):
        self.child, self.buffer = child, b""

    def line(self, seconds=60):
        until = time.monotonic() + timeout(seconds)
        while b"\n" not in self.buffer:
            left = until - time.monotonic()
            if left <= 0 or not select.select([self.child.stdout], [], [], left)[0]:
                raise TimeoutError("process output/barrier")
            chunk = os.read(self.child.stdout.fileno(), 65536)
            require(chunk, f"process exited before its barrier: {self.child.poll()}")
            self.buffer += chunk
            require(len(self.buffer) <= 1024 * 1024, "process output line exceeds 1 MiB")
        line, self.buffer = self.buffer.split(b"\n", 1)
        return line.decode()

    def json(self, seconds=60):
        return json.loads(self.line(seconds))


def read_optional(path):
    try:
        return Path(path).read_text().strip()
    except FileNotFoundError:
        return None


def physical_cpu(cpu):
    root = f"/sys/devices/system/cpu/cpu{cpu}/topology"
    package, core = read_optional(root + "/physical_package_id"), read_optional(root + "/core_id")
    return None if package is None or core is None else f"package{package}/core{core}"


def host():
    raw = Path("/proc/stat").read_text().splitlines()[0].split()
    return dict(
        utc=utc(), uname=list(os.uname()), affinity=sorted(os.sched_getaffinity(0)),
        cpu_ticks=dict(zip(("user", "nice", "system", "idle", "iowait", "irq",
                           "softirq", "steal", "guest", "guest_nice"), map(int, raw[1:]))),
        loadavg=Path("/proc/loadavg").read_text().strip(),
        cgroup_cpu_max=read_optional("/sys/fs/cgroup/cpu.max"),
        cgroup_cpu_stat=read_optional("/sys/fs/cgroup/cpu.stat"),
        cgroup_memory_max=read_optional("/sys/fs/cgroup/memory.max"),
        cpuinfo=next((s.split(":", 1)[1].strip() for s in Path("/proc/cpuinfo").read_text().splitlines()
                      if s.startswith("model name")), "unknown"),
    )


def resources():
    allowed = sorted(os.sched_getaffinity(0))
    topology = {
        str(cpu): read_optional(f"/sys/devices/system/cpu/cpu{cpu}/topology/thread_siblings_list")
        for cpu in allowed
    }
    physical = {str(cpu): physical_cpu(cpu) for cpu in allowed}
    raw = read_optional("/sys/fs/cgroup/cpu.max")
    quota = None
    if raw and raw.split()[0] != "max":
        limit, period = map(int, raw.split())
        quota = limit / period
    progress("resource-topology", allowed=allowed, physical_cores=physical,
             thread_siblings=topology, quota_cores=quota)
    require(len(allowed) >= 4, "four available physical CPUs are required")
    require(all(physical.values()) and all(topology.values()), "physical CPU topology is incomplete")
    require(quota is None or quota >= 4, "CPU quota cannot support four physical cores")
    groups = {}
    for cpu in allowed:
        groups.setdefault(physical[str(cpu)], cpu)
    independent = list(groups.values())
    require(len(independent) >= 4, "four distinct physical cores are required; no SMT fallback")
    selected = independent[:4]
    require(len({topology[str(cpu)] for cpu in selected}) == 4, "selected CPUs share an SMT sibling group")
    server, clients = selected[:2], selected[2:]
    server_physical = {physical[str(cpu)] for cpu in server}
    client_physical = {physical[str(cpu)] for cpu in clients}
    require(len(server_physical) == len(client_physical) == 2
            and server_physical.isdisjoint(client_physical), "physical server/client masks overlap")
    return dict(
        allowed=allowed, server_cpus=server, client_cpus=clients,
        physical_representatives=independent, thread_siblings=topology,
        cpu_physical_cores=physical,
        cacheline_bytes={str(cpu): read_optional(
            f"/sys/devices/system/cpu/cpu{cpu}/cache/index0/coherency_line_size") for cpu in allowed},
        shared_physical_core=False, server_uses_smt=False,
        server_client_shared_physical_groups=[],
        cpu_quota_cores=quota, server_maxclients=16,
        tcp4_clients_share_cpu=True,
        interpretation="Exactly two physical server cores and two other physical client cores, without SMT sharing. All cases keep server maxclients=16 and the same masks; TCP1 may have only one active owner. CPU deltas and last-CPU snapshots do not constitute a scheduling trace.",
    )


def sample(pid):
    result = dict(pid=pid, cpu_ns=time.clock_gettime_ns((~pid << 3) | 2),
                  affinity=sorted(os.sched_getaffinity(pid)))
    for line in Path(f"/proc/{pid}/status").read_text().splitlines():
        name, _, rest = line.partition(":")
        if name in ("VmRSS", "VmHWM", "Threads"):
            result[dict(VmRSS="rss_kib", VmHWM="peak_rss_kib", Threads="threads")[name]] = int(rest.split()[0])
    for line in Path(f"/proc/{pid}/smaps_rollup").read_text().splitlines():
        if line.startswith("Pss:"):
            result["pss_kib"] = int(line.split()[1])
    fields = Path(f"/proc/{pid}/stat").read_text().rsplit(")", 1)[1].split()
    result.update(user_ticks=int(fields[11]), system_ticks=int(fields[12]),
                  start_ticks=int(fields[19]), clock_ticks_per_second=os.sysconf("SC_CLK_TCK"))
    require(all(key in result for key in ("rss_kib", "pss_kib")), "missing live process memory")
    # /proc/PID/stat and the process CPU clock account for the whole process.
    # Write serves directly on its main task; read that task's own CPU counters.
    main_task = Path(f"/proc/{pid}/task/{pid}")
    main_stat = (main_task / "stat").read_text().rsplit(")", 1)[1].split()
    result["main_thread"] = dict(tid=pid, name=(main_task / "comm").read_text().strip(),
        affinity=sorted(os.sched_getaffinity(pid)), user_ticks=int(main_stat[11]),
        system_ticks=int(main_stat[12]), start_ticks=int(main_stat[19]),
        last_cpu=int(main_stat[36]), physical_core=physical_cpu(int(main_stat[36])))
    reactors = {}
    for task in Path(f"/proc/{pid}/task").iterdir():
        name = (task / "comm").read_text().strip()
        if name.startswith("nazo-io-"):
            stat = (task / "stat").read_text().rsplit(")", 1)[1].split()
            reactors[task.name] = dict(name=name, affinity=sorted(os.sched_getaffinity(int(task.name))),
                                      user_ticks=int(stat[11]), system_ticks=int(stat[12]), start_ticks=int(stat[19]),
                                      last_cpu=int(stat[36]), physical_core=physical_cpu(int(stat[36])))
    result["io_threads"] = reactors
    return result


def reactor_model(mode):
    require(mode in ("memory", "write", "write-group", "sync", "sync-group"), "unknown reactor mode")
    return "main_task" if mode in ("write", "write-group") else "named_workers"


def reactor_tasks(snapshot, mode):
    if reactor_model(mode) == "named_workers":
        return snapshot["io_threads"]
    main = snapshot.get("main_thread")
    if main is None:
        return {}
    require(main["tid"] == snapshot["pid"] and main["start_ticks"] == snapshot["start_ticks"],
            "main reactor identity does not match the process")
    return {str(main["tid"]): main}


def reactor_observation(before, after, mode, clients, allowed_cpus, *, timed):
    require(before["pid"] == after["pid"] and before["start_ticks"] == after["start_ticks"],
            "server identity changed")
    model = reactor_model(mode)
    first, last = reactor_tasks(before, mode), reactor_tasks(after, mode)
    deltas = {}
    for tid, current in last.items():
        prior = first.get(tid)
        require(prior is not None and prior["start_ticks"] == current["start_ticks"],
                "reactor identity changed")
        user = current["user_ticks"] - prior["user_ticks"]
        system = current["system_ticks"] - prior["system_ticks"]
        require(user >= 0 and system >= 0, "reactor task CPU counters moved backwards")
        deltas[tid] = dict(name=current["name"], affinity=current["affinity"],
            user_ticks=user, system_ticks=system,
            last_cpu_before=prior["last_cpu"], last_cpu_after=current["last_cpu"],
            physical_core_before=prior["physical_core"], physical_core_after=current["physical_core"])
    active = sum(r["user_ticks"] + r["system_ticks"] > 0 for r in deltas.values())
    physical = {r["physical_core_after"] for r in deltas.values()
                if r["user_ticks"] + r["system_ticks"] > 0 and r["physical_core_after"] is not None}
    minimum = 1 if model == "main_task" else 2
    allowed = set(allowed_cpus)
    gates = dict(presence=min(len(first), len(last)) >= minimum,
        stable=set(first) == set(last) and all(first[tid]["name"] == task["name"] for tid, task in last.items()),
        affinity=all(task["affinity"] and set(task["affinity"]) <= allowed
                     for tasks in (first, last) for task in tasks.values()))
    if timed:
        gates["active"] = active >= (1 if model == "main_task" or clients == 1 else 2)
        # This new gate uses observed physical endpoints, not a scheduling trace.
        # S3 recorded this set but did not gate it. TCP1 may have one active owner.
        gates["physical_endpoints"] = model == "main_task" or clients == 1 or len(physical) >= 2
    return dict(model=model, gates=gates, passed=all(gates.values()), cpu_delta=deltas,
                actual_reactors=len(deltas), active_reactors=active,
                active_physical_endpoints=sorted(physical))


def reactor_reader_regression():
    # Fictional snapshots only: no /proc reads, process launches, sleeps or I/O.
    def task(tid, name, cpu, ticks):
        return dict(tid=tid, name=name, affinity=[0, 1], user_ticks=ticks, system_ticks=0,
                    start_ticks=10, last_cpu=cpu, physical_core=f"package0/core{cpu}")
    first = dict(pid=100, start_ticks=10, cpu_ns=1000,
        main_thread=task(100, "server", 0, 5),
        io_threads={"101": task(101, "nazo-io-0", 0, 5), "102": task(102, "nazo-io-1", 1, 5)})
    last = json.loads(json.dumps(first))
    last["cpu_ns"] += 1000000000
    last["main_thread"]["user_ticks"] += 1
    for thread in last["io_threads"].values():
        thread["user_ticks"] += 1
    def evaluate(mode, a=first, b=last, *, clients=4, timed=True):
        return reactor_observation(a, b, mode, clients, [0, 1], timed=timed)["passed"]
    positive = 0
    for mode in ("memory", "write", "write-group", "sync", "sync-group"):
        require(evaluate(mode), "reactor positive mode: " + mode)
        positive += 1
    quiet = json.loads(json.dumps(first))
    quiet["cpu_ns"] += 1000000000
    require(evaluate("write-group", first, quiet, timed=False), "tiny preflight has no CPU-tick gate")
    one_active = json.loads(json.dumps(last))
    one_active["io_threads"]["102"]["user_ticks"] = first["io_threads"]["102"]["user_ticks"]
    require(evaluate("memory", first, one_active, clients=1), "TCP1 may have one active owner")
    positive += 2
    for mode in ("memory", "sync-group"):
        require(not evaluate(mode, first, quiet, clients=1), "TCP1 must have an active named owner")
    negatives = []
    missing_a, missing_b = json.loads(json.dumps(first)), json.loads(json.dumps(last))
    missing_a.pop("main_thread"); missing_b.pop("main_thread")
    negatives.append(("write-group", missing_a, missing_b))
    negatives.append(("write-group", first, quiet))  # Process CPU must not substitute for task CPU.
    outside = json.loads(json.dumps(last)); outside["main_thread"]["affinity"] = [2]
    negatives.append(("write-group", first, outside))
    wrong_name = json.loads(json.dumps(last)); wrong_name["main_thread"]["name"] = "different"
    negatives.append(("write-group", first, wrong_name))
    empty_a, empty_b = json.loads(json.dumps(first)), json.loads(json.dumps(last))
    empty_a["io_threads"] = {}; empty_b["io_threads"] = {}
    require(evaluate("write-group", empty_a, empty_b), "Write main task needs no named worker")
    positive += 1
    negatives.extend((mode, empty_a, empty_b) for mode in ("memory", "sync-group"))
    single_a, single_b = json.loads(json.dumps(first)), json.loads(json.dumps(last))
    single_a["io_threads"].pop("102"); single_b["io_threads"].pop("102")
    negatives.append(("memory", single_a, single_b))
    negatives.append(("sync-group", first, one_active))
    same_core = json.loads(json.dumps(last)); same_core["io_threads"]["102"]["physical_core"] = "package0/core0"
    negatives.append(("memory", first, same_core))
    outside_worker = json.loads(json.dumps(last)); outside_worker["io_threads"]["102"]["affinity"] = [3]
    negatives.append(("sync-group", first, outside_worker))
    for index, (mode, a, b) in enumerate(negatives):
        require(not evaluate(mode, a, b), "reactor invalid geometry accepted: " + str(index))
    identity_errors = []
    bad_main = json.loads(json.dumps(last)); bad_main["main_thread"]["start_ticks"] += 1
    identity_errors.append(("write-group", first, bad_main))
    bad_worker = json.loads(json.dumps(last)); bad_worker["io_threads"]["101"]["start_ticks"] += 1
    identity_errors.append(("memory", first, bad_worker))
    identity_errors.append(("other", first, last))
    for index, (mode, a, b) in enumerate(identity_errors):
        try:
            evaluate(mode, a, b)
        except RuntimeError:
            continue
        raise RuntimeError("reactor identity/mode error accepted: " + str(index))
    return dict(positive_cases=positive, rejected_geometry_cases=len(negatives) + 2,
                rejected_identity_or_mode_cases=len(identity_errors), source="fictional snapshots only")


def validate_plan(plan):
    require(re.fullmatch("[0-9a-f]{40}", PRODUCT_COMMIT) and re.fullmatch("[0-9a-f]{40}", PRODUCT_TREE),
            "UNFROZEN: product SHA/tree must be independently frozen before any execution")
    require(plan["base"] == "3cc013eaa71d4b2ddee829ff5b260ccd50d9ac9a", "baseline changed")
    require(plan["schema"] == "pr158-session-c-dispatch-id-v1", "study schema changed")
    require(plan["dispatch_id"] == "GITHUB_SHA", "dispatch_id candidate must be the frozen workflow SHA")
    require(plan["dispatch_id_product"] == PRODUCT_COMMIT, "dispatch_id product changed")
    require(plan["runner_source"] == "be30233ce3c15eaba5f781ef75b221a08d4a3e48", "runner source changed")
    require(all(name not in plan for name in ("effects", "layout", "mget", "identity", "receipt", "receipt_product")), "unrelated product arm")
    require(plan["production_paths"] == list(PRODUCT_PATHS), "production path set changed")
    require(plan["product_blobs"] == PRODUCT_BLOBS, "frozen product source blobs changed")
    require(plan["product_tree"] == PRODUCT_TREE, "product tree changed")
    require(plan["physical_allocation"] == {"server_cores": 2, "client_cores": 2,
            "minimum_named_reactors": 2, "minimum_tcp4_active_named_reactors": 2,
            "minimum_tcp4_active_physical_endpoints": 2, "minimum_write_main_reactors": 1,
            "minimum_tcp1_active_named_reactors": 1}, "physical allocation changed")
    require(plan["runner"] == "ubuntu-24.04-arm" and plan["architecture"] == "aarch64", "study is native ARM only")
    require(plan["oracle_sha256"] == "873041c287334744333d2798e69f18b371ea46c2f280168b3d79ce13e6dfb88b",
            "common eight-case oracle changed")
    require(sha(HERE / "effects_oracle.py") == plan["oracle_sha256"], "oracle bytes changed")
    require(plan["milliseconds"] == 3000 and plan["minimum_batches"] == 10000, "window plan changed")
    require(plan["deadline_seconds"] == 5100 and plan["client_capacity_warning_fraction"] == 0.9,
            "deadline or client-capacity gate changed")
    require(plan["aa_bounds"] == {'commands_per_second': [0.95, 1.05], 'server_cpu_ns_per_command': [0.95, 1.05], 'client_cpu_ns_per_command': [0.95, 1.05], 'total_cpu_ns_per_command': [0.95, 1.05], 'batch_p99_us': [0.85, 1.15]}, "AA bounds changed")
    require(plan["aa_first"] == ["A", "B", "B", "A"], "AA order changed")
    require(plan["ab_first"] == ["A", "B", "B", "A"], "AB order changed")
    cases = plan["cases"]
    fields = ("label", "surface", "mode", "protocol", "clients", "pipeline", "workload", "mget_keys")
    frozen_cases = [
        ('r2-tcp4-p16-get', 'tcp', 'memory', 2, 4, 16, 'get', 1),
        ('r2-tcp4-p16-set', 'tcp', 'memory', 2, 4, 16, 'set', 1),
        ('r2-tcp4-p16-mixed20', 'tcp', 'memory', 2, 4, 16, 'mixed20', 1),
        ('r2-tcp4-p16-mixed50', 'tcp', 'memory', 2, 4, 16, 'mixed50', 1),
        ('r2-tcp4-p16-mget4', 'tcp', 'memory', 2, 4, 16, 'mget', 4),
        ('r2-tcp4-p16-mget64', 'tcp', 'memory', 2, 4, 16, 'mget', 64),
        ('r2-tcp1-p1-get', 'tcp', 'memory', 2, 1, 1, 'get', 1),
        ('r2-tcp1-p1-set', 'tcp', 'memory', 2, 1, 1, 'set', 1),
        ('r3-tcp4-p16-get', 'tcp', 'memory', 3, 4, 16, 'get', 1),
        ('r3-tcp4-p16-set', 'tcp', 'memory', 3, 4, 16, 'set', 1),
        ('r3-tcp4-p16-mget4', 'tcp', 'memory', 3, 4, 16, 'mget', 4),
        ('r3-tcp4-p16-mget64', 'tcp', 'memory', 3, 4, 16, 'mget', 64),
        ('r2-tcp4-p16-hash50', 'tcp', 'memory', 2, 4, 16, 'hash50', 1),
        ('r2-tcp4-p16-ping', 'tcp', 'memory', 2, 4, 16, 'ping', 1),
        ('r2-tcp4-p16-get-miss', 'tcp', 'memory', 2, 4, 16, 'get-miss', 1),
        ('r2-commands-p16-get', 'commands', 'memory', 2, 1, 16, 'get', 1),
        ('r2-commands-p16-hash50', 'commands', 'memory', 2, 1, 16, 'hash50', 1),
        ('r2-request-p16-get', 'request', 'memory', 2, 1, 16, 'get', 1),
        ('r2-request-p16-hash50', 'request', 'memory', 2, 1, 16, 'hash50', 1),
        ('r2-tcp4-p16-write-group-mixed50', 'tcp', 'write-group', 2, 4, 16, 'mixed50', 1),
        ('r2-tcp4-p16-sync-group-mixed50', 'tcp', 'sync-group', 2, 4, 16, 'mixed50', 1),
    ]
    require([tuple(c[k] for k in fields) for c in cases] == frozen_cases, "frozen dispatch_id cases changed")
    require(plan["expected_windows"] == 336
            == len(cases) * 2 * (len(plan["aa_first"]) + len(plan["ab_first"])), "window plan changed")
    require(plan["embedded_driver_source"] == {
        "commit": "a5f2d4a4d112bab4f4f2f9bc4e7e3f97eb2e1a19",
        "path": "research/pr158-session-c-ci-20261211/runtime/driver.rs",
        "sha256": "e2d42b83856e6f37f72d14ef033d10d10e4a98c1cece45b1d966e5ae7eadcb75"},
        "inherited Embedded driver changed")
    for name, expected in (
        ("boundary_wire.rs", "b24d10dcf29fca5624a34f7e23aeee1d399f9f5da3cc0498e24bae7fd93c7839"),
        ("driver_build.py", "d510525257f11d8f800fe53d02a4dcf5fb6497b69eacb4556064ab0627d248ba")):
        require(plan["driver_inputs"][name] == dict(path=PREFIX + name, sha256=expected)
                and sha(HERE / name) == expected, "boundary driver input changed: " + name)
    require(plan["segments"] == [dict(name="memory_embedded", start=0, stop=19, windows=304),
                                  dict(name="ordered_group", start=19, stop=21, windows=32)], "segment order changed")
    require(plan["adverse_stop"] == dict(after_segment="memory_embedded", require_aa_eligible=True,
        require_capacity_unlimited=True, strict_adverse_pairs=4,
        commands_per_second_below=0.95, total_cpu_ns_per_command_above=1.05, batch_p99_us_above=1.15),
        "preregistered adverse-stop rule changed")
    require(plan["group_preflight"] == dict(probe_path=PROBE_PATH,
        scope="preflight_only", clients=4, pipeline=16, keys_per_client=64, value_bytes=32,
        owners=["c0:", "c1:", "c2:", "c3:"], batches_per_client=1, commands=64, changing_sets=32,
        minimum_writev=1, minimum_wal_write_syscalls=1, maximum_wal_write_syscalls_exclusive=32,
        write_syncs=0, minimum_sync_syncs=1, maximum_sync_syncs_exclusive=32), "group witness changed")


def scheduled_windows(plan, cases, stage):
    require(stage in ("aa", "dispatch_id"), "unknown study stage")
    for case in cases:
        for pair, first in enumerate(plan["aa_first" if stage == "aa" else "ab_first"]):
            for role in (("A", "B") if first == "A" else ("B", "A")):
                yield case, pair, role


def plan_scheduler_regression(plan):
    validate_plan(plan)
    corruptions = [
        ("minimum_batches", 9999), ("milliseconds", 2999), ("expected_windows", 335),
        ("deadline_seconds", 6600), ("client_capacity_warning_fraction", 0.91),
        ("dispatch_id_product", "UNFROZEN"), ("product_tree", "UNFROZEN"),
        ("aa_first", ["B", "A", "A", "B"]), ("ab_first", ["A", "B", "A", "B"]),
    ]
    invalid = []
    for key, value in corruptions:
        altered = json.loads(json.dumps(plan)); altered[key] = value
        invalid.append(altered)
    altered = json.loads(json.dumps(plan)); altered["cases"][19]["mode"] = "sync-group"
    invalid.append(altered)
    altered = json.loads(json.dumps(plan)); altered["cases"][0]["clients"] = 1
    invalid.append(altered)
    altered = json.loads(json.dumps(plan)); altered["segments"][0]["stop"] = 18
    invalid.append(altered)
    for index, altered in enumerate(invalid):
        try:
            validate_plan(altered)
        except RuntimeError:
            continue
        raise RuntimeError("altered plan accepted: " + str(index))
    counts = []
    for segment, expected in zip(plan["segments"], (304, 32)):
        cases = plan["cases"][segment["start"]:segment["stop"]]
        stages = {stage: list(scheduled_windows(plan, cases, stage)) for stage in ("aa", "dispatch_id")}
        require(sum(map(len, stages.values())) == expected, "segment scheduler count")
        for stage, rows in stages.items():
            require(len({(case["label"], pair, role) for case, pair, role in rows}) == expected // 2,
                    "scheduler duplicated or omitted a window")
            for case in cases:
                selected = [(pair, role) for current, pair, role in rows if current["label"] == case["label"]]
                require(selected == [(0, "A"), (0, "B"), (1, "B"), (1, "A"),
                                     (2, "B"), (2, "A"), (3, "A"), (3, "B")], "balanced scheduler order")
        counts.append(expected)
    require(sum(counts) == 336, "total scheduler count")
    # Exercise the actual unchanged stopping predicate on synthetic summaries.
    study = Study.__new__(Study)
    study.plan = plan
    case = dict(label="synthetic", eligible=True, client_capacity_warning=False,
        aa_client_capacity_warning=False,
        median_ratios=dict(commands_per_second=1.0, total_cpu_ns_per_command=1.0, batch_p99_us=1.0),
        adverse_pairs=dict(commands_per_second=4, total_cpu_ns_per_command=4, batch_p99_us=4))
    require(not study.adverse_stop(dict(cases=[case]))["triggered"], "neutral stop control")
    stop_positive = 0
    for metric, ratio in (("commands_per_second", 0.949), ("total_cpu_ns_per_command", 1.051), ("batch_p99_us", 1.151)):
        altered = json.loads(json.dumps(case)); altered["median_ratios"][metric] = ratio
        require(study.adverse_stop(dict(cases=[altered]))["triggered"], "strict adverse stop control")
        stop_positive += 1
    adverse = json.loads(json.dumps(case)); adverse["median_ratios"]["commands_per_second"] = 0.94
    for field, value in (("eligible", False), ("client_capacity_warning", True), ("aa_client_capacity_warning", True)):
        altered = json.loads(json.dumps(adverse)); altered[field] = value
        require(not study.adverse_stop(dict(cases=[altered]))["triggered"], "ineligible/capacity stop exclusion")
    altered = json.loads(json.dumps(adverse)); altered["adverse_pairs"]["commands_per_second"] = 3
    require(not study.adverse_stop(dict(cases=[altered]))["triggered"], "four-pair stop requirement")
    return dict(rejected_plans=len(invalid), windows=336, segment_windows=counts,
                balanced_orders=True, stop_positive_cases=stop_positive, stop_negative_cases=5)


def elf_section_sizes(output):
    require(len(output.encode()) <= 128 * 1024, "oversized ELF section header output")
    require("Section Headers:" in output, "missing ELF section header table")
    wanted = {".text", ".rodata", ".data.rel.ro", ".data", ".bss"}
    sizes, types = {}, {}
    for line in output.splitlines():
        header = re.match(r"^\s*\[\s*\d+\]\s+(\S+)", line)
        if header is None or header[1] not in wanted:
            continue
        fields = re.match(
            r"^\s*\[\s*\d+\]\s+(\S+)\s+(\S+)\s+[0-9a-fA-F]+\s+"
            r"[0-9a-fA-F]+\s+([0-9a-fA-F]+)(?:\s|$)", line)
        require(fields is not None, "invalid selected ELF section row: " + header[1])
        name, kind, size = fields.groups()
        require(name not in sizes, "duplicate selected ELF section: " + name)
        sizes[name], types[name] = int(size, 16), kind
    require(sizes.get(".text", 0) > 0, "missing or empty ELF .text section")
    return dict(section_bytes=sizes, section_types=types)


def elf_section_reader_regression():
    table = """Section Headers:
  [Nr] Name              Type             Address          Off    Size   ES Flg Lk Inf Al
  [ 1] .text             PROGBITS         0000000000001000 001000 000040 00  AX  0   0 16
  [ 2] .bss              NOBITS           0000000000002000 002000 000010 00  WA  0   0  8
"""
    require(elf_section_sizes(table)["section_bytes"] == {".text": 64, ".bss": 16},
            "ELF section basic reader regression")
    extended = table + """  [ 3] .rodata PROGBITS 0000000000003000 003000 000020 00 A 0 0 8
  [ 4] .data.rel.ro PROGBITS 0000000000004000 004000 000008 00 WA 0 0 8
  [ 5] .data PROGBITS 0000000000005000 005000 000004 00 WA 0 0 8
"""
    require(elf_section_sizes(extended)["section_bytes"] == {
        ".text": 64, ".bss": 16, ".rodata": 32, ".data.rel.ro": 8, ".data": 4},
        "ELF section extended reader regression")
    negatives = [table.replace("Section Headers:", ""), table.replace(".text", ".other"),
                 table + table.splitlines()[2] + "\n", table.replace("000040", "zzzzzz"),
                 table.replace("000040", "000000")]
    for invalid in negatives:
        try:
            elf_section_sizes(invalid)
        except RuntimeError:
            continue
        raise RuntimeError("ELF section reader accepted invalid table")
    return dict(positive_cases=2, rejected_invalid_cases=len(negatives))


def cargo_artifacts(lines, plan, receipt):
    """Cargo -vv prefixes build-script stdout; JSON records remain strict."""
    first = {}
    receipt.update(lines=0, json_lines=0, chatter_lines=0, blank_lines=0,
                   chatter_samples=[], build_finished=0, validated=False, ansi_normalized_lines=0)
    for number, raw in enumerate(lines, 1):
        receipt["lines"] = number
        line = ANSI.sub("", raw).strip()
        receipt["ansi_normalized_lines"] += ANSI.search(raw) is not None
        if not line:
            receipt["blank_lines"] += 1
            continue
        if not line.startswith("{"):
            require(re.match(r"^\[[A-Za-z0-9_-]+ [0-9]+\.[0-9]+\.[0-9]+[A-Za-z0-9.+-]*\](?: |$)", line),
                    f"unexpected Cargo stdout at line {number}: {line[:240]!r}")
            receipt["chatter_lines"] += 1
            if len(receipt["chatter_samples"]) < 8:
                receipt["chatter_samples"].append(dict(line=number, text=line[:512]))
            continue
        try:
            item = json.loads(line)
        except json.JSONDecodeError as error:
            raise RuntimeError(f"invalid Cargo JSON at line {number}: {line[:240]!r}") from error
        require(isinstance(item, dict), f"Cargo JSON is not an object at line {number}")
        receipt["json_lines"] += 1
        if item.get("reason") == "build-finished":
            require(item.get("success") is True, "Cargo build-finished did not report success")
            receipt["build_finished"] += 1
        if item.get("reason") != "compiler-artifact":
            continue
        target = item["target"]
        key = {"nazo_state": "core", "nazo_state_server": "service",
               "nazo-state-server": "binary"}.get(target["name"])
        if key is None or "custom-build" in target["kind"]:
            continue
        require(key not in first, "duplicate first-party Cargo artifact")
        require(item["fresh"] is False, "first-party artifact was not freshly compiled")
        profile = item["profile"]
        require(str(profile["opt_level"]) == "3" and profile["debuginfo"] == 1
                and profile["debug_assertions"] is False and profile["test"] is False, "actual artifact profile")
        expected = plan["core_features"] if key == "core" else plan["server_features"]
        require(sorted(item["features"]) == sorted(expected), "default feature closure: " + key)
        first[key] = item
    require(receipt["build_finished"] == 1, "expected one successful Cargo build-finished record")
    require(set(first) == {"core", "service", "binary"}, "missing actual first-party artifact")
    receipt["validated"] = True
    return first


def rustc_invocations(lines):
    """Read only real first-party Running commands, not dependency chatter."""
    compiler = []
    for line in lines:
        line = ANSI.sub("", line)
        if "Running " not in line or not re.search(r"--crate-name nazo_state(?:_server)? ", line):
            continue
        tokens = shlex.split(line.split("Running ", 1)[1].strip().strip(chr(96)))
        codegen = {}
        for i, token in enumerate(tokens):
            value = tokens[i + 1] if token == "-C" else token[2:] if token.startswith("-C") else None
            if value is not None:
                key, _, value = value.partition("=")
                codegen[key] = value
        require(all(codegen.get(k) == v for k, v in
                    (("opt-level", "3"), ("codegen-units", "1"), ("debuginfo", "1"))), "actual rustc defaults")
        require(codegen.get("lto") == "thin" or codegen.get("linker-plugin-lto") in ("", "yes", "on"),
                "actual ThinLTO")
        require("target-cpu" not in codegen, "CPU specialization is not allowed")
        compiler.append(dict(crate=tokens[tokens.index("--crate-name") + 1], codegen=codegen,
                             command=line.strip()))
    require(collections.Counter(c["crate"] for c in compiler) ==
            {"nazo_state": 1, "nazo_state_server": 2}, "expected three actual first-party rustc invocations")
    return compiler



def embedded_link_inputs(compiler, rlibs):
    """Use the successful binary's real search paths, without guessing Cargo layout."""
    binaries = []
    for record in compiler:
        command = record["command"]
        require("Running " in command, "missing actual Running rustc command")
        tokens = shlex.split(command.split("Running ", 1)[1].strip().strip(chr(96)))
        kinds = []
        for index, token in enumerate(tokens):
            if token == "--crate-type":
                require(index + 1 < len(tokens), "truncated rustc crate type")
                kinds.append(tokens[index + 1])
            elif token.startswith("--crate-type="):
                kinds.append(token.partition("=")[2])
        if any("bin" in kind.split(",") for kind in kinds):
            require(kinds == ["bin"] and record["crate"] == "nazo_state_server", "unexpected binary rustc identity")
            binaries.append((record, tokens))
    require(len(binaries) == 1, "one actual final service binary rustc invocation required")
    record, tokens = binaries[0]
    search_paths, externs = [], {}
    for index, token in enumerate(tokens):
        search = None
        external = None
        if token in ("-L", "--extern"):
            require(index + 1 < len(tokens), "truncated rustc " + token)
            if token == "-L":
                search = tokens[index + 1]
            else:
                external = tokens[index + 1]
        elif token.startswith("-L"):
            search = token[2:]
        elif token.startswith("--extern="):
            external = token.partition("=")[2]
        if search is not None:
            kind, separator, path = search.partition("=")
            require(separator and kind in ("dependency", "native") and Path(path).is_absolute(),
                    "unsupported/nonabsolute actual rustc search path")
            search_paths.append(search)
        if external is not None:
            crate, separator, path = external.partition("=")
            if crate in ("nazo_state", "nazo_state_server"):
                require(separator and crate not in externs, "missing/duplicate first-party extern")
                externs[crate] = path
    require(search_paths, "actual final binary has no dependency search paths")
    expected = {"nazo_state": str(rlibs["core"]), "nazo_state_server": str(rlibs["service"])}
    require(externs == expected, "actual binary externs do not match exact Cargo core/service artifacts")
    return dict(search_paths=search_paths, externs=externs,
                actual_command_sha256=hashlib.sha256(record["command"].encode()).hexdigest(),
                crate="nazo_state_server", crate_type="bin")


def embedded_link_reader_regression():
    # Minimal shape from S2's successful parent build: libs in build/<crate>/<hash>/out,
    # final binary -L paths, and exact --extern. No full identity or command archive.
    rlibs = dict(core="/target/release/build/nazo-state/core-hash/out/libnazo_state-core.rlib",
                 service="/target/release/build/nazo-state-server/service-hash/out/libnazo_state_server-service.rlib")
    paths = ["dependency=/target/release/build/dep-a/hash-a/out",
             "dependency=/target/release/build/nazo-state/core-hash/out",
             "native=/target/release/build/native-lib/hash-b/out/lib"]
    def record(arguments, crate="nazo_state_server"):
        return dict(crate=crate, command="Running `" + shlex.join(["rustc", "--crate-name", crate, *arguments]) + "`")
    args = ["--crate-type", "bin", "--extern", "nazo_state=" + rlibs["core"],
            "--extern", "nazo_state_server=" + rlibs["service"],
            "-L", paths[0], "-L" + paths[1], "-L", paths[2], "src/main.rs"]
    libraries = [record(["--crate-type", "lib"], "nazo_state"), record(["--crate-type", "lib"])]
    actual = libraries + [record(args)]
    require(embedded_link_inputs(actual, rlibs)["search_paths"] == paths, "real-layout link reader positive")
    alternate = ["--crate-type=bin", "--extern=nazo_state=" + rlibs["core"],
                 "--extern=nazo_state_server=" + rlibs["service"], "-L", paths[0], "-L", paths[0]]
    require(embedded_link_inputs(libraries + [record(alternate)], rlibs)["search_paths"] == [paths[0], paths[0]],
            "inline option/repeated search path must retain exact order")
    bad = [
        libraries,
        actual + [record(args)],
        libraries + [record(args[:6])],
        libraries + [record(args + ["-L", "framework=/target/framework"])],
        libraries + [record(args + ["-L", "dependency=relative"])],
        libraries + [record(args + ["-L"])],
        libraries + [record(["--crate-type", "bin", "-L", paths[0]])],
        libraries + [record([v.replace(rlibs["service"], "/other/libnazo_state_server.rlib") for v in args])],
        libraries + [record(args + ["--extern", "nazo_state=" + rlibs["core"]])],
        libraries + [record(args, crate="other_binary")],
    ]
    for index, records in enumerate(bad):
        try:
            embedded_link_inputs(records, rlibs)
        except RuntimeError:
            continue
        raise RuntimeError("link reader accepted invalid fixture " + str(index))
    return dict(positive_cases=2, rejected_invalid_cases=len(bad),
                shape_source="S2 run48945864069 parent actual bin: build/<crate>/<hash>/out, exact externs; minimal fixture only.")


def reader_regression(plan):
    """Cheap format checks before any new build; no Rust compiler or service."""
    # Exact chatter from run 48907372951. Only the complete retained lines were
    # used as evidence; its clipped stdout/stderr are not a complete Cargo stream.
    chatter = "[proc-macro2 1.0.107] cargo:rustc-check-cfg=cfg(fuzzing)"
    artifacts = []
    for name, kind in (("nazo_state", "lib"), ("nazo_state_server", "lib"), ("nazo-state-server", "bin")):
        artifacts.append(dict(reason="compiler-artifact", target=dict(name=name, kind=[kind]), fresh=False,
            features=plan["core_features"] if name == "nazo_state" else plan["server_features"],
            profile=dict(opt_level="3", debuginfo=1, debug_assertions=False, overflow_checks=False, test=False)))
    finish = dict(reason="build-finished", success=True)

    def read(records, before=None):
        receipt = {}
        result = cargo_artifacts([chatter] + (before or []) + [json.dumps(r) for r in records], plan, receipt)
        return result, receipt

    parsed, receipt = read(artifacts + [finish])
    require(len(parsed) == 3 and receipt["chatter_lines"] == 1 and receipt["build_finished"] == 1,
            "mixed Cargo stdout regression")
    negatives = 0

    def rejected(call, label):
        nonlocal negatives
        try:
            call()
        except (RuntimeError, ValueError):
            negatives += 1
            return
        raise RuntimeError("reader regression accepted invalid " + label)

    rejected(lambda: read(artifacts), "missing build-finished")
    rejected(lambda: read(artifacts + [dict(reason="build-finished", success=False)]), "failed build-finished")
    rejected(lambda: read(artifacts + [finish, finish]), "duplicate build-finished")
    rejected(lambda: read(artifacts + [finish], ["{invalid JSON}"]), "JSON")
    rejected(lambda: read(artifacts + [finish], ["unexpected unprefixed stdout"]), "stdout prefix")
    rejected(lambda: read(artifacts + [artifacts[0], finish]), "duplicate artifact")
    for field, value in (("fresh", True), ("features", [])):
        rows = json.loads(json.dumps(artifacts))
        rows[0][field] = value
        rejected(lambda rows=rows: read(rows + [finish]), field)
    for field, value in (("opt_level", "2"), ("debuginfo", 0), ("debug_assertions", True), ("test", True)):
        rows = json.loads(json.dumps(artifacts))
        rows[0]["profile"][field] = value
        rejected(lambda rows=rows: read(rows + [finish]), field)
    # The failed run has an ANSI reset between Running and its following space;
    # its real libraries use a bare linker-plugin-lto flag, the binary lto=thin.
    commands = [f"\x1b[1mRunning\x1b[0m `rustc --crate-name {name} -C opt-level=3 "
                f"-C {lto} -C codegen-units=1 -C debuginfo=1`"
                for name, lto in (("nazo_state", "linker-plugin-lto"),
                                  ("nazo_state_server", "linker-plugin-lto"),
                                  ("nazo_state_server", "lto=thin"))]
    require(len(rustc_invocations(["Running `CARGO_PKG_DESCRIPTION='dependency multiline"] + commands)) == 3,
            "ANSI Rust command regression")
    rejected(lambda: rustc_invocations([s.replace("codegen-units=1", "codegen-units=128") for s in commands]), "CGU")
    rejected(lambda: rustc_invocations([s.replace("linker-plugin-lto", "linker-plugin-lto=off") for s in commands]), "LTO")
    rejected(lambda: rustc_invocations(commands[:2]), "missing rustc invocation")
    return dict(positive_cases=2, rejected_invalid_cases=negatives,
                shape_source="Complete retained records from run48907372951; clipped logs were not validated as complete streams.")


class Study:
    def __init__(self, args, plan):
        self.args, self.plan = args, plan
        self.repo, self.work, self.out = (getattr(args, name).resolve() for name in ("repo", "work", "output"))
        require(self.work != self.out and self.repo not in self.work.parents
                and self.repo not in self.out.parents and self.work not in self.out.parents
                and self.out not in self.work.parents, "work/evidence must be separate and outside checkout")
        self.work.mkdir(parents=True, exist_ok=False)
        self.out.mkdir(parents=True, exist_ok=False)
        self.source, self.target = self.work / "source", self.work / "target"
        self.env = os.environ.copy()
        for key in list(self.env):
            if key.startswith(("CARGO_PROFILE_", "GIT_TRACE")) or key in (
                "RUSTFLAGS", "CARGO_ENCODED_RUSTFLAGS", "RUSTC", "RUSTDOC",
                "RUSTC_WRAPPER", "RUSTC_WORKSPACE_WRAPPER", "RUSTC_BOOTSTRAP",
                "CARGO_BUILD_TARGET", "SERVICE_CGU", "LD_PRELOAD", "CUT", "POST_EIO",
            ):
                self.env.pop(key)
        self.env.update(CARGO_TARGET_DIR=str(self.target), CARGO_INCREMENTAL="0",
                        CARGO_BUILD_JOBS="1", CARGO_TERM_COLOR="never", GIT_TERMINAL_PROMPT="0")
        self.binaries, self.builds, self.rows = {}, {}, []
        self.embedded_binaries, self.embedded_builds, self.group_witnesses = {}, {}, {}
        self.allocation = resources()
        self.report = dict(schema="pr158-session-c-dispatch-id-v1", complete=False,
                           performance_accepted=False, plan=plan, resources=self.allocation,
                           comparisons="Shared parent/parent AA; independent dispatch_id/parent AB. Exactly two product arms.",
                           host_before=host(), builds=self.builds, embedded_builds=self.embedded_builds,
                           group_witnesses=self.group_witnesses)
        save(self.out / "identity.json", self.report)

    def command(self, label, command, *, cwd=None, seconds=180, capture=False, env=None):
        directory = self.out / "logs"
        directory.mkdir(exist_ok=True)
        stdout, stderr = directory / (label + ".stdout.log"), directory / (label + ".stderr.log")
        receipt = dict(command=list(map(str, command)), cwd=str(cwd or self.repo), started=utc())
        data = b""
        with stderr.open("wb") as errors, stdout.open("wb") as output:
            child = spawn(receipt["command"], cwd=cwd or self.repo, env=env or self.env,
                          stdin=subprocess.DEVNULL, stdout=subprocess.PIPE if capture else output, stderr=errors)
            try:
                if capture:
                    data, _ = child.communicate(timeout=timeout(seconds))
                    require(len(data) <= 16 * 1024 * 1024, "bounded command capture exceeded")
                else:
                    child.wait(timeout=timeout(seconds))
                receipt.update(returncode=child.returncode, completed=utc())
                if capture:
                    receipt.update(captured_bytes=len(data), captured_sha256=hashlib.sha256(data).hexdigest())
                save(directory / (label + ".json"), receipt)
                require(child.returncode == 0, f"{label}: exit {child.returncode}; see retained logs")
            except BaseException as error:
                receipt.update(error=type(error).__name__ + ": " + str(error), completed=utc())
                save(directory / (label + ".json"), receipt)
                raise
            finally:
                stop(child)
        if capture:
            stdout.unlink()
        return data if capture else stdout

    def git(self, label, *arguments, cwd=None):
        return self.command(label, ["git", *arguments], cwd=cwd, capture=True).decode()

    def prepare(self):
        candidate = self.args.candidate
        require(re.fullmatch("[0-9a-f]{40}", candidate), "candidate must be a full frozen SHA")
        require(not os.environ.get("GITHUB_SHA") or os.environ["GITHUB_SHA"] == candidate, "not GITHUB_SHA")
        require(candidate != self.plan["base"], "candidate equals baseline")
        require(self.git("checkout-head", "rev-parse", "HEAD").strip() == candidate, "checkout moved")
        self.commits = dict(parent=self.plan["base"], dispatch_id=candidate)
        for role, commit in (("base", self.plan["base"]), ("dispatch-id-product", self.plan["dispatch_id_product"]),
                             ("embedded-driver", self.plan["embedded_driver_source"]["commit"])):
            self.command("fetch-" + role, ["git", "fetch", "--no-tags", "--depth=1", "--filter=blob:none",
                                          "origin", commit], seconds=180)
        changed = self.git("candidate-paths", "diff", "--name-only", self.plan["base"], candidate).splitlines()
        allowed = set(PRODUCT_PATHS) | {"docs/convergence/source-manifest.json",
                                       ".github/workflows/pr158-c-dispatch-id-default.yml"}
        require(set(PRODUCT_PATHS) <= set(changed), "missing intended dispatch_id production delta")
        require(all(path in allowed or path.startswith(PREFIX) for path in changed),
                "unrelated candidate source delta")
        product_paths = self.git("product-paths", "diff", "--name-only", self.plan["base"],
                                 self.plan["dispatch_id_product"]).splitlines()
        require(set(PRODUCT_PATHS) <= set(product_paths)
                <= set(PRODUCT_PATHS) | {"docs/convergence/source-manifest.json"},
                "frozen dispatch_id leaf paths changed")
        product_commit = self.git("product-parent", "cat-file", "-p", self.plan["dispatch_id_product"])
        require(re.findall(r"(?m)^parent ([0-9a-f]{40})$", product_commit) == [self.plan["base"]],
                "dispatch_id product must be an independent direct child of baseline")
        product_tree = self.git("product-tree", "rev-parse", self.plan["dispatch_id_product"] + "^{tree}").strip()
        require(product_tree == self.plan["product_tree"], "frozen dispatch_id product tree changed")
        blobs = {}
        for index, path in enumerate(PRODUCT_PATHS):
            product_blob = self.git(f"product-blob-{index}", "rev-parse",
                                    self.plan["dispatch_id_product"] + ":" + path).strip()
            candidate_blob = self.git(f"candidate-product-blob-{index}", "rev-parse",
                                      candidate + ":" + path).strip()
            require(candidate_blob == product_blob == self.plan["product_blobs"][path],
                    "production file differs from frozen dispatch_id leaf: " + path)
            blobs[path] = dict(frozen_blob=product_blob, candidate_blob=candidate_blob)
        production_identity = dict(frozen_leaf=self.plan["dispatch_id_product"], tree=product_tree,
            baseline=self.plan["base"], blobs=blobs, frozen_leaf_changed_paths=product_paths)
        frozen = {}
        for name in ("study.py", "plan.json", "effects_oracle.py", "build_resources.py",
                     "boundary_wire.rs", "driver_build.py"):
            path = HERE / name
            body = self.command("freeze-" + name.replace(".", "-"),
                                ["git", "show", candidate + ":" + PREFIX + name], capture=True)
            require(path.read_bytes() == body, "uncommitted common input: " + name)
            frozen[name] = dict(bytes=len(body), sha256=sha(path))
        require(frozen["effects_oracle.py"]["sha256"] == self.plan["oracle_sha256"], "oracle identity changed")
        workflow_path = ".github/workflows/pr158-c-dispatch-id-default.yml"
        workflow = self.repo / workflow_path
        require(workflow.read_bytes() == self.command("freeze-workflow", ["git", "show",
                candidate + ":" + workflow_path], capture=True), "workflow differs from frozen candidate")
        frozen[workflow_path] = dict(bytes=workflow.stat().st_size, sha256=sha(workflow))
        helper = self.repo / "tools/redis_compat/wire.py"
        require(helper.read_bytes() == self.command("freeze-python-wire", ["git", "show",
                candidate + ":tools/redis_compat/wire.py"], capture=True), "Python observation helper changed")
        frozen["tools/redis_compat/wire.py"] = dict(bytes=helper.stat().st_size, sha256=sha(helper))
        sys.path.insert(0, str(helper.parent))
        from wire import Connection
        self.observe_connection = Connection
        self.embedded_source = self.work / "embedded-driver.rs"
        source = self.plan["embedded_driver_source"]
        self.embedded_source.write_bytes(self.command("embedded-driver-source", ["git", "show",
                                        source["commit"] + ":" + source["path"]], capture=True))
        require(sha(self.embedded_source) == source["sha256"], "legacy Embedded source identity mismatch")
        wire = HERE / "boundary_wire.rs"
        probe = self.work / "ordered_pipeline_probe.c"
        probe.write_bytes(self.command("group-probe-source", ["git", "show",
                          candidate + ":" + PROBE_PATH], capture=True))
        frozen[PROBE_PATH] = dict(bytes=probe.stat().st_size, sha256=sha(probe))
        self.report.update(candidate=candidate, commits=self.commits,
                           changed_paths=dict(dispatch_id=changed), production_identity=production_identity, common_inputs=frozen,
                           embedded_driver_source=source, boundary_wire_source=self.plan["driver_inputs"]["boundary_wire.rs"],
                           toolchain=self.command("rustc-version", ["rustc", "+1.100.0", "-Vv"], capture=True).decode(),
                           cargo=self.command("cargo-version", ["cargo", "+1.100.0", "-V"], capture=True).decode(),
                           source_path=str(self.source), target_path=str(self.target),
                           build_environment={k: self.env[k] for k in
                                              ("CARGO_TARGET_DIR", "CARGO_BUILD_JOBS", "CARGO_INCREMENTAL", "CARGO_TERM_COLOR")})
        targets = re.findall(r"(?m)^host: (\S+)$", self.report["toolchain"])
        require(len(targets) == 1, "missing or ambiguous rustc host target")
        require(targets[0] == "aarch64-unknown-linux-gnu" and os.uname().machine == "aarch64",
                "dispatch_id study requires native aarch64 Linux")
        self.report["rustc_host_target"] = targets[0]
        self.command("source-worktree", ["git", "worktree", "add", "--detach", "--no-checkout",
                                         str(self.source), self.plan["base"]])
        self.command("source-sparse", ["git", "sparse-checkout", "set", "--cone", "src", "crates", "tools", "examples"], cwd=self.source)
        self.command("source-base", ["git", "checkout", "--detach", self.plan["base"]], cwd=self.source)
        self.command("dependencies", ["cargo", "+1.100.0", "fetch", "--locked",
                                      "--target", self.report["rustc_host_target"]], cwd=self.source, seconds=600)
        self.command("wire-compile", ["rustc", "+1.100.0", "--edition=2024", "--cfg", "wire_only",
                     "--check-cfg", "cfg(wire_only)", "--check-cfg", "cfg(embedded_commands)",
                     "-C", "opt-level=3", "-C", "lto=thin", "-C", "codegen-units=1",
                     "-C", "debuginfo=1", str(wire), "-o", str(self.work / "wire")], seconds=180)
        self.report["wire_binary"] = dict(path=str(self.work / "wire"), sha256=sha(self.work / "wire"),
                                          bytes=(self.work / "wire").stat().st_size)
        self.probe = self.work / "ordered_pipeline_probe.so"
        self.command("group-probe-compile", ["cc", "-shared", "-fPIC", "-O2", str(probe),
                                            "-o", str(self.probe)], seconds=60)
        self.report["group_probe"] = dict(source=frozen[PROBE_PATH], path=str(self.probe),
            bytes=self.probe.stat().st_size, sha256=sha(self.probe), scope="preflight_only")
        self.report["timed_environment"] = {key: self.env.get(key) for key in ("LD_PRELOAD", "CUT", "POST_EIO")}
        require(all(value is None for value in self.report["timed_environment"].values()),
                "instrumentation leaked into the timed environment")
        save(self.out / "identity.json", self.report)

    def build(self, role, commit):
        if role != "parent":
            self.command("switch-" + role, ["git", "checkout", "--detach", commit], cwd=self.source)
            self.command("clean-first-party-" + role, ["cargo", "+1.100.0", "clean", "--release", "--locked",
                         "--offline", "-p", "nazo-state", "-p", "nazo-state-server"], cwd=self.source)
        require(self.git(role + "-head", "rev-parse", "HEAD", cwd=self.source).strip() == commit, "source SHA")
        require(not self.git(role + "-clean-before", "status", "--porcelain", cwd=self.source), "dirty source")
        profile = tomllib.loads((self.source / "Cargo.toml").read_text())["profile"]["release"]
        require(profile == {"debug": 1, "lto": "thin", "codegen-units": 1}, "release profile changed")
        progress("building", role=role, sha=commit)
        resource_path = self.out / "logs" / ("build-" + role + ".resources.json")
        cargo_command = ["cargo", "+1.100.0", "build", "--release", "--locked",
                         "--offline", "--jobs", "1", "-p", "nazo-state-server", "--bin", "nazo-state-server",
                         "--message-format=json", "-vv"]
        try:
            stdout = self.command("build-" + role,
                     [sys.executable, str(HERE / "build_resources.py"), "--output", str(resource_path),
                      "--", *cargo_command],
                     cwd=self.source, seconds=self.plan["build_timeout_seconds"])
        finally:
            resources = dict(path=str(resource_path.relative_to(self.out)), scope=BUILD_RESOURCE_SCOPE)
            try:
                resources.update(bytes=resource_path.stat().st_size, sha256=sha(resource_path))
                resources.update(build_resource_values(resource_path), status="recorded")
            except (OSError, ValueError, RuntimeError) as error:
                # Preserve any raw receipt on failed builds or signal/timeout exits.
                # The wrapper may be killed before writing it; never infer missing values.
                resources.update(status="missing" if not resource_path.exists() else "invalid",
                                 error=type(error).__name__ + ": " + str(error))
            self.report.setdefault("build_resources", {})[role] = resources
            save(self.out / "identity.json", self.report)
        require(resources["status"] == "recorded" and resources["returncode"] == 0,
                "successful build lacks a valid zero-exit resource receipt")
        reader = dict(stdout_sha256=sha(stdout), stdout_bytes=stdout.stat().st_size)
        try:
            with stdout.open() as lines:
                first = cargo_artifacts(lines, self.plan, reader)
        finally:
            save(self.out / "logs" / ("build-" + role + ".reader.json"), reader)
        errors = self.out / "logs" / ("build-" + role + ".stderr.log")
        with errors.open() as lines:
            compiler = rustc_invocations(lines)
        directory = self.work / "binaries" / role
        directory.mkdir(parents=True)
        executable = directory / "server"
        shutil.copy2(first["binary"]["executable"], executable)
        executable.chmod(0o555)
        require(sha(executable) == sha(first["binary"]["executable"]), "ELF copy changed")
        require(not self.git(role + "-clean-after", "status", "--porcelain", cwd=self.source), "source changed during build")
        record = dict(commit=commit, tree=self.git(role + "-tree", "rev-parse", "HEAD^{tree}", cwd=self.source).strip(),
                      path=str(executable), sha256=sha(executable), bytes=executable.stat().st_size,
                      checked_in_release_profile=profile, artifacts=first, actual_rustc=compiler,
                      cargo_reader=reader, stderr_sha256=sha(errors), resources=resources)
        self.binaries[role], self.builds[role] = executable, record
        save(self.out / "identity.json", self.report)
        progress("built", role=role, sha256=record["sha256"])

    def build_embedded(self, role):
        # Link now: the next role's first-party clean replaces these exact rlibs.
        paths = {}
        for crate in ("core", "service"):
            found = [Path(name) for name in self.builds[role]["artifacts"][crate]["filenames"]
                     if name.endswith(".rlib")]
            require(len(found) == 1 and found[0].is_file(), "one exact Cargo rlib required: " + crate)
            paths[crate] = found[0]
        link = embedded_link_inputs(self.builds[role]["actual_rustc"], paths)
        search_arguments = [argument for path in link["search_paths"] for argument in ("--search-path", path)]
        executable = self.work / "binaries" / role / "embedded"
        receipt_path = self.out / "logs" / ("embedded-" + role + ".build.json")
        try:
            self.command("embedded-build-" + role, [sys.executable, str(HERE / "driver_build.py"),
                "--source", str(self.embedded_source), "--output", str(executable),
                "--receipt", str(receipt_path), "--core-rlib", str(paths["core"]),
                "--server-rlib", str(paths["service"]), *search_arguments],
                cwd=self.source, seconds=self.plan["driver_build_timeout_seconds"])
        finally:
            record = dict(receipt=str(receipt_path.relative_to(self.out)), status="missing")
            if receipt_path.is_file():
                require(receipt_path.stat().st_size <= 65536, "oversized Embedded build receipt")
                record.update(json.loads(receipt_path.read_text()))
                record["receipt_sha256"] = sha(receipt_path)
            record["cargo_link_source"] = dict(actual_command_sha256=link["actual_command_sha256"],
                crate=link["crate"], crate_type=link["crate_type"], search_path_count=len(link["search_paths"]))
            self.embedded_builds[role] = record
            save(self.out / "identity.json", self.report)
        require(record.get("schema") == "pr158-receipt-embedded-driver-build-v2"
                and record.get("search_paths") == link["search_paths"], "Embedded link search-path receipt mismatch")
        require(record["status"] == "compiled" and record["output"]["sha256"] == sha(executable),
                "Embedded driver is not the frozen successful link")
        require(record["source"]["sha256"] == self.plan["embedded_driver_source"]["sha256"],
                "Embedded link used a different source")
        require(record["libraries"]["core_rlib"]["sha256"] == sha(paths["core"])
                and record["libraries"]["server_rlib"]["sha256"] == sha(paths["service"]),
                "Embedded link used different Cargo libraries")
        executable.chmod(0o555)
        self.embedded_binaries[role] = executable
        progress("embedded-built", role=role, sha256=record["output"]["sha256"])

    def driver_env(self, case, directory, index):
        env = dict(self.env, OWNER="" if case["clients"] == 1 else f"c{index}:",
                   KEYS="64", RESIDENT_KEYS="64", VALUE_BYTES="32", KEY_BYTES="8",
                   PIPELINE=str(case["pipeline"]), RESP_VERSION=str(case["protocol"]),
                   MGET_KEYS=str(case["mget_keys"]), TRACKING_STATE="disabled",
                   MAX_DRIVER_BYTES=str(64 * 1024 * 1024),
                   MIN_BATCHES=str(self.plan["minimum_batches"]), MAX_MS="15000",
                   BATCH_LIMIT="100000000", REQUEST_BYTE_LIMIT=str(2**63),
                   HISTOGRAM=str(directory / f"histogram-{index}.txt"))
        if case["surface"] != "tcp":
            env["COMMAND_API"] = case["surface"]
        require(all(key not in env for key in ("LD_PRELOAD", "CUT", "POST_EIO")),
                "instrumentation leaked into a driver environment")
        return env

    def start_server(self, binary, mode, data, log, *, probe=False):
        env = self.env.copy()
        require(all(key not in env for key in ("LD_PRELOAD", "CUT", "POST_EIO")),
                "instrumentation leaked into ordinary server environment")
        if probe:
            require(mode in ("write-group", "sync-group"), "probe is only for group preflight")
            require(sha(self.probe) == self.report["group_probe"]["sha256"], "group probe changed")
            env["LD_PRELOAD"] = str(self.probe)
        command = [str(binary), "127.0.0.1:0", str(self.allocation["server_maxclients"])]
        if mode != "memory":
            require(data is not None and data.is_dir(), "persistent server needs a private directory")
            command += [str(data), mode]
        child = spawn(command, cpus=self.allocation["server_cpus"], cwd=data or self.work,
                      stdout=subprocess.PIPE, stderr=log, stdin=subprocess.DEVNULL, env=env)
        try:
            port = int(Pipe(child).line(90).strip().rsplit(":", 1)[1])
            require(0 < port < 65536, "invalid listening port")
            with socket.create_connection(("127.0.0.1", port), timeout=5):
                pass
            launch = dict(command=command, pid=child.pid, affinity=sorted(os.sched_getaffinity(child.pid)),
                proc_cmdline=Path(f"/proc/{child.pid}/cmdline").read_bytes().decode().split("\0")[:-1],
                mode=mode, instrumentation={key: env.get(key) for key in ("LD_PRELOAD", "CUT", "POST_EIO")})
            return child, port, launch
        except BaseException:
            stop(child)
            child.stdout.close()
            raise

    def kill_for_recovery(self, server):
        require(server.poll() is None, "server exited before abrupt recovery check")
        os.killpg(server.pid, signal.SIGKILL)
        server.wait(timeout=timeout(10))
        ACTIVE.discard(server)
        require(server.returncode == -signal.SIGKILL, "server was not killed for recovery")

    def recovery(self, binary, case, data, results, envs, directory):
        with (directory / "reopen-server.log").open("wb") as log:
            server, port, launch = self.start_server(binary, case["mode"], data, log)
            save(directory / "reopen-launch.json", launch)
            try:
                for index, (result, env) in enumerate(zip(results, envs)):
                    cmd = [str(self.work / "wire"), "tcp", str(port), case["workload"], "1", str(result["phase"])]
                    pins = [self.allocation["client_cpus"][index % len(self.allocation["client_cpus"])]]
                    with (directory / f"reopen-client-{index}.log").open("wb") as errors:
                        child = spawn(cmd, cpus=pins, env=env, stdin=subprocess.DEVNULL,
                                      stdout=subprocess.PIPE, stderr=errors, bufsize=0)
                        try:
                            reply = Pipe(child).json()
                            child.wait(timeout=timeout(60))
                            require(child.returncode == 0 and reply == {"reopen_verified": True},
                                    "persistent phase/recovery verification failed")
                            save(directory / f"reopen-client-{index}.json", dict(command=cmd, result=reply,
                                 phase=result["phase"], owner=env["OWNER"], affinity=pins))
                        finally:
                            stop(child)
                            child.stdout.close()
            finally:
                stop(server)
                server.stdout.close()
        return dict(verified=True, kind="service SIGKILL then same-ELF open without preload",
                    clients=len(results), phases=[result["phase"] for result in results])

    def group_preflight(self, product, case):
        require((case["surface"], case["workload"], case["clients"], case["pipeline"], case["protocol"])
                == ("tcp", "mixed50", 4, 16, 2) and case["mode"] in ("write-group", "sync-group"),
                "32-changing-SET witness is only valid for the frozen group input")
        mode = case["mode"]
        directory = self.out / "group-preflight" / product / mode
        directory.mkdir(parents=True)
        data = self.work / ("group-preflight-" + product + "-" + mode)
        data.mkdir()
        binary = self.binaries[product]
        require(sha(binary) == self.builds[product]["sha256"], "preflight ELF changed")
        receipt = dict(status="pending", product=product, mode=mode, scope="preflight_only",
            interpretation="Same input prefix and geometry in an independent untimed preload run; does not prove any uninstrumented timed window grouped.",
            server_sha256=self.builds[product]["sha256"], wire_sha256=self.report["wire_binary"]["sha256"],
            probe_sha256=self.report["group_probe"]["sha256"], expected_commands=64, expected_changing_sets=32,
            syscall_scope="w/v count physical WAL write syscalls, not WAL frames/appends; s counts fdatasync.")
        self.group_witnesses.setdefault(product, {})[mode] = receipt
        save(directory / "summary.json", receipt)
        server, children, handles, envs = None, [], [], []
        try:
            log = (directory / "server.log").open("wb")
            handles.append(log)
            require(not any((data / name).exists() for name in ("armed", "events", "gate")), "dirty preflight data")
            server, port, launch = self.start_server(binary, mode, data, log, probe=True)
            launch["clients"] = []
            pipes = []
            for index in range(4):
                env = self.driver_env(case, directory, index)
                env.update(MIN_BATCHES="1", BATCH_LIMIT="1")
                require({key: env[key] for key in ("OWNER", "KEYS", "VALUE_BYTES", "PIPELINE")}
                        == dict(OWNER=f"c{index}:", KEYS="64", VALUE_BYTES="32", PIPELINE="16"),
                        "group witness key/value/owner denominator changed")
                envs.append(env)
                cmd = [str(self.work / "wire"), "tcp", str(port), "mixed50", "1"]
                pins = [self.allocation["client_cpus"][index % len(self.allocation["client_cpus"])]]
                errors = (directory / f"client-{index}.log").open("wb")
                handles.append(errors)
                child = spawn(cmd, cpus=pins, env=env, stdin=subprocess.PIPE,
                              stdout=subprocess.PIPE, stderr=errors, bufsize=0)
                children.append(child)
                pipes.append(Pipe(child))
                launch["clients"].append(dict(command=cmd, affinity=pins, owner=env["OWNER"],
                    minimum_batches=1, batch_limit=1, instrumentation={key: env.get(key) for key in ("LD_PRELOAD", "CUT", "POST_EIO")}))
            save(directory / "launch.json", launch)
            for pipe in pipes:
                require(pipe.json() == {"phase": "ready"}, "group preflight ready barrier")
            before = sample(server.pid)
            save(directory / "boundaries.json", dict(before=before, after=None,
                 scope="Untimed one-batch preflight; pending completion, not a performance sample."))
            (data / "armed").touch(exist_ok=False)
            for child in children:
                child.stdin.write(b"run\n")
                child.stdin.flush()
            for pipe in pipes:
                require(pipe.json() == {"phase": "measured"}, "group preflight measured barrier")
            (data / "armed").unlink()
            after = sample(server.pid)
            require(before["start_ticks"] == after["start_ticks"], "preflight server identity changed")
            save(directory / "boundaries.json", dict(before=before, after=after,
                 scope="Untimed one-batch preflight; thread activity ticks are not a performance gate."))
            for child in children:
                child.stdin.write(b"finish\n")
                child.stdin.flush()
            results = []
            for index, (child, pipe) in enumerate(zip(children, pipes)):
                result = pipe.json()
                child.wait(timeout=timeout(60))
                save(directory / f"client-{index}.json", result)
                require(child.returncode == 0 and result["final_state_verified"]
                        and not result["debug_assertions"] and result["commands"] == 16
                        and result["batches"] == 1 and result["minimum_batches_met"]
                        and result["tracking_state"] == "disabled", "preflight reply/phase failure")
                results.append(result)
            events_path = data / "events"
            require(not events_path.exists() or events_path.stat().st_size <= 4096, "oversized group preflight trace")
            events = events_path.read_text() if events_path.exists() else ""
            require(set(events) <= set("wvs"), "unexpected group trace event")
            writes, vectors, syncs = events.count("w"), events.count("v"), events.count("s")
            wal_write_syscalls = writes + vectors
            count_passed = vectors >= 1 and 1 <= wal_write_syscalls < 32 and (
                syncs == 0 if mode == "write-group" else 1 <= syncs < 32)
            reactor = reactor_observation(before, after, mode, case["clients"],
                                          self.allocation["server_cpus"], timed=False)
            geometry = reactor["gates"]
            receipt.update(events=events, write_syscalls=writes, writev_syscalls=vectors,
                wal_write_syscalls=wal_write_syscalls, fdatasync_syscalls=syncs,
                count_gate_passed=count_passed, reactor_geometry=geometry,
                reactor_model=reactor["model"], reactor_observation=reactor,
                actual_commands=sum(result["commands"] for result in results),
                final_state_verified=True, wal_file_bytes=(data / "state.wal").stat().st_size)
            # Recovery checks run after disarming and with no shim at all.
            self.kill_for_recovery(server)
            server.stdout.close()
            server = None
            receipt["recovery"] = self.recovery(binary, case, data, results, envs, directory)
            qualified = count_passed and all(geometry.values())
            receipt.update(qualified=qualified, status="qualified" if qualified else "group_witness_unqualified")
            progress("group-preflight", product=product, mode=mode, qualified=qualified,
                     wal_write_syscalls=wal_write_syscalls, writev_syscalls=vectors, fdatasync_syscalls=syncs)
        except BaseException as error:
            receipt.update(status="failed", qualified=False, error=type(error).__name__ + ": " + str(error))
            raise
        finally:
            if (data / "armed").exists():
                (data / "armed").unlink()
            for child in children:
                stop(child)
                for stream in (child.stdin, child.stdout):
                    if stream:
                        stream.close()
            if server is not None:
                stop(server)
                server.stdout.close()
            for handle in handles:
                handle.close()
            if "events" not in receipt:
                # A barrier/child failure can happen before the normal trace read.
                # Retain its bounded partial trace before deleting transient WALs.
                try:
                    path = data / "events"
                    size = path.stat().st_size if path.exists() else 0
                    with path.open("rb") if size else open(os.devnull, "rb") as stream:
                        receipt.update(partial_events=stream.read(4096).decode("ascii", errors="replace"),
                                       partial_event_bytes=size, partial_events_truncated=size > 4096)
                except OSError as error:
                    receipt["partial_trace_error"] = type(error).__name__ + ": " + str(error)
            save(directory / "summary.json", receipt)
            save(self.out / "identity.json", self.report)
            shutil.rmtree(data)

    def record_sections(self, role):
        receipt = dict(status="pending", scope=(
            "ELF section sh_size bytes, separate from the complete debug1 ELF. "
            "NOBITS sections such as .bss describe virtual extent, not file bytes."))
        self.builds[role]["elf_sections"] = receipt
        try:
            output = self.command("sections-" + role,
                ["readelf", "--wide", "--sections", str(self.binaries[role])],
                capture=True, seconds=60, env=dict(self.env, LC_ALL="C"))
            receipt.update(elf_section_sizes(output.decode()))
            receipt.update(status="recorded", stdout_bytes=len(output),
                           stdout_sha256=hashlib.sha256(output).hexdigest())
        except BaseException as error:
            receipt.update(status="controller_failed", error=type(error).__name__ + ": " + str(error))
            self.report["failure_category"] = "controller_elf_section_reader"
            raise RuntimeError("ELF section reader controller failure, not product acceptance: " + str(error)) from error
        finally:
            save(self.out / "identity.json", self.report)
        progress("elf-sections", role=role, section_bytes=receipt["section_bytes"])

    def oracle(self, role):
        # Fail fast after each build; every oracle completes before measurement.
        directory = self.out / "oracle" / role
        self.command("oracle-" + role, [sys.executable, str(HERE / "effects_oracle.py"),
                     "--server", str(self.binaries[role]), "--output", str(directory)],
                     seconds=self.plan["oracle_timeout_seconds"])
        require(sha(self.binaries[role]) == self.builds[role]["sha256"], "oracle changed an ELF")
        progress("oracle-passed", role=role)

    def cell(self, stage, case, pair, role):
        if case["surface"] == "tcp":
            return self.tcp_cell(stage, case, pair, role)
        return self.embedded_cell(stage, case, pair, role)

    def tcp_cell(self, stage, case, pair, role):
        ordinal = len(self.rows)
        directory = self.out / "cells" / f"{ordinal:04d}-{stage}-{case['label']}-{role}"
        directory.mkdir(parents=True)
        product = "parent" if stage == "aa" or role == "A" else stage
        binary = self.binaries[product]
        require(sha(binary) == self.builds[product]["sha256"], "frozen service ELF changed")
        children, handles, envs = [], [], []
        server = None
        data = None
        if case["mode"] != "memory":
            data = self.work / f"cell-data-{ordinal:04d}"
            data.mkdir()
        before_host = host()
        try:
            log = (directory / "server.log").open("wb")
            handles.append(log)
            server, port, launch = self.start_server(binary, case["mode"], data, log)
            launch.update(product=product, clients=[])
            pipes = []
            for i in range(case["clients"]):
                env = self.driver_env(case, directory, i)
                envs.append(env)
                cmd = [str(self.work / "wire"), "tcp", str(port), case["workload"], str(self.plan["milliseconds"])]
                pins = [self.allocation["client_cpus"][i % len(self.allocation["client_cpus"])]]
                errors = (directory / f"client-{i}.log").open("wb")
                handles.append(errors)
                child = spawn(cmd, cpus=pins, env=env, stdin=subprocess.PIPE,
                              stdout=subprocess.PIPE, stderr=errors, bufsize=0)
                children.append(child)
                pipes.append(Pipe(child))
                launch["clients"].append(dict(command=cmd, pid=child.pid, affinity=pins,
                    instrumentation={key: env.get(key) for key in ("LD_PRELOAD", "CUT", "POST_EIO")},
                    settings={k: env[k] for k in ("OWNER", "KEYS", "RESIDENT_KEYS", "VALUE_BYTES",
                        "KEY_BYTES", "PIPELINE", "RESP_VERSION", "MGET_KEYS", "TRACKING_STATE",
                        "MIN_BATCHES", "MAX_MS", "BATCH_LIMIT", "REQUEST_BYTE_LIMIT", "MAX_DRIVER_BYTES")}))
            save(directory / "launch.json", launch)
            for pipe in pipes:
                require(pipe.json() == {"phase": "ready"}, "client ready barrier")
            client_before = [sample(c.pid) for c in children]
            server_before = sample(server.pid)
            start = time.monotonic_ns()
            for child in children:
                child.stdin.write(b"run\n")
                child.stdin.flush()
            for pipe in pipes:
                require(pipe.json() == {"phase": "measured"}, "client measured barrier")
            end = time.monotonic_ns()
            server_after = sample(server.pid)
            client_after = [sample(c.pid) for c in children]
            boundaries = dict(start_monotonic_ns=start, end_monotonic_ns=end,
                              server_before=server_before, server_after=server_after,
                              client_before=client_before, client_after=client_after)
            save(directory / "boundaries.json", boundaries)
            # Target commands are stationary. This observation happens after all
            # timed CPU/memory snapshots, before drivers perform final checks.
            snapshot = dict(request=["LATENCY", "HISTOGRAM", "GET", "SET", "MGET"],
                scope="Untimed cumulative histogram; includes prefill/warmup, not exact timed command counts.")
            observer = None
            try:
                observer = self.observe_connection(port, 2)
                snapshot["raw_resp"] = observer.request(*snapshot["request"])
            except Exception as error:
                snapshot["observation_error"] = type(error).__name__ + ": " + str(error)
            finally:
                if observer is not None:
                    observer.close()
            save(directory / "latency-histogram.json", snapshot)
            for child in children:
                child.stdin.write(b"finish\n")
                child.stdin.flush()
            results, histogram = [], collections.Counter()
            for i, (child, pipe) in enumerate(zip(children, pipes)):
                result = pipe.json()
                child.wait(timeout=timeout(60))
                require(child.returncode == 0 and result.get("final_state_verified")
                        and not result["debug_assertions"], "driver response/final-state failure")
                require(result["commands"] == result["batches"] * case["pipeline"], "command denominator")
                require(result["tracking_state"] == "disabled", "tracking unexpectedly enabled")
                points = {}
                for line in (directory / f"histogram-{i}.txt").read_text().splitlines():
                    ns, count = map(int, line.split())
                    require(ns > 0 and count > 0 and ns not in points, "invalid histogram")
                    points[ns] = count
                require(sum(points.values()) == result["batches"], "histogram count")
                require(quantile(points, 99) == result["p99_us"], "driver P99 mismatch")
                histogram.update(points)
                save(directory / f"client-{i}.json", result)
                results.append(result)
            commands = sum(r["commands"] for r in results)
            wall = (end - start) / 1e9
            server_cpu = server_after["cpu_ns"] - server_before["cpu_ns"]
            client_cpu = sum(a["cpu_ns"] - b["cpu_ns"] for a, b in zip(client_after, client_before))
            reactor = reactor_observation(server_before, server_after, case["mode"], case["clients"],
                                          self.allocation["server_cpus"], timed=True)
            io_deltas = reactor["cpu_delta"] if reactor["model"] == "named_workers" else {}
            main_delta = reactor["cpu_delta"] if reactor["model"] == "main_task" else None
            active_reactors = reactor["active_reactors"]
            active_physical = reactor["active_physical_endpoints"]
            effective_client_cpus = min(case["clients"], len(self.allocation["client_cpus"]))
            client_capacity = client_cpu / ((end - start) * effective_client_cpus)
            reactor_geometry = reactor["passed"]
            quality = reactor_geometry and all(
                r["minimum_batches_met"] and r["batches"] >= self.plan["minimum_batches"]
                and r["seconds"] >= self.plan["milliseconds"] / 1000 for r in results)
            witness = None if case["mode"] == "memory" else self.group_witnesses[product][case["mode"]]["qualified"]
            quality = quality and witness is not False
            recovery = None
            wal_file_bytes = None
            if data is not None:
                wal_file_bytes = (data / "state.wal").stat().st_size
                self.kill_for_recovery(server)
                server.stdout.close()
                server = None
                recovery = self.recovery(binary, case, data, results, envs, directory)
            row = dict(ordinal=ordinal, stage=stage, case=case["label"], geometry=case, pair=pair,
                       role=role, product=product, surface=case["surface"], mode=case["mode"],
                       measurement_scope=TCP_SCOPE, group_witness_passed=witness,
                       group_witness_scope="preflight_only" if witness is not None else "not_applicable",
                       recovery=recovery, wal_file_bytes=wal_file_bytes,
                       timed_instrumentation=launch["instrumentation"], server_sha256=self.builds[product]["sha256"],
                       wall_seconds=wall, commands=commands, batches=sum(r["batches"] for r in results),
                       commands_per_second=commands / wall, server_cpu_ns_per_command=server_cpu / commands,
                       client_cpu_ns_per_command=client_cpu / commands,
                       total_cpu_ns_per_command=(server_cpu + client_cpu) / commands,
                       batch_p99_us=quantile(histogram, 99), quality_passed=quality,
                       server_io_cpu_delta=io_deltas, actual_io_threads=len(io_deltas),
                        active_io_threads=active_reactors if io_deltas else 0,
                        active_io_physical_cores=active_physical if io_deltas else [],
                        server_main_task_cpu_delta=main_delta,
                        server_reactor_cpu_delta=reactor["cpu_delta"], reactor_model=reactor["model"],
                        actual_reactors=reactor["actual_reactors"], active_reactors=active_reactors,
                        active_reactor_physical_endpoints=active_physical,
                       scheduling_scope="Per-thread CPU deltas and last-CPU snapshots, not a complete scheduling trace.",
                       reactor_geometry_passed=reactor_geometry,
                        reactor_geometry=reactor["gates"],
                       client_effective_cpu_capacity=effective_client_cpus,
                       client_cpu_capacity_fraction=client_capacity,
                       client_capacity_warning=client_capacity >= self.plan["client_capacity_warning_fraction"],
                       each_client_cpu_cores=[(a["cpu_ns"] - b["cpu_ns"]) / (end - start)
                                              for a, b in zip(client_after, client_before)],
                       each_client_at_least_10000_batches=all(r["batches"] >= 10000 for r in results),
                       final_state_verified=True, minimum_client_seconds=min(r["seconds"] for r in results),
                       minimum_client_batches=min(r["batches"] for r in results),
                       host_before=before_host, host_after=host())
            for metric in ("rss_kib", "pss_kib"):
                row["server_" + metric] = server_after[metric]
                row["client_" + metric] = sum(c[metric] for c in client_after)
                row["total_" + metric] = row["server_" + metric] + row["client_" + metric]
            require(all(isinstance(row[k], (int, float)) and math.isfinite(row[k]) and row[k] > 0
                        for k in METRICS), "nonpositive/nonfinite measurement")
            save(directory / "row.json", row)
            with (self.out / "runs.jsonl").open("a") as stream:
                stream.write(json.dumps(row, sort_keys=True) + "\n")
            self.rows.append(row)
            progress("cell", ordinal=ordinal, stage=stage, case=case["label"],
                     role=role, pair=pair, quality=quality)
        finally:
            for child in children:
                stop(child)
                for stream in (child.stdin, child.stdout):
                    if stream:
                        stream.close()
            if server is not None:
                stop(server)
                server.stdout.close()
            for handle in handles:
                handle.close()
            if data is not None:
                shutil.rmtree(data)

    def embedded_cell(self, stage, case, pair, role):
        ordinal = len(self.rows)
        directory = self.out / "cells" / f"{ordinal:04d}-{stage}-{case['label']}-{role}"
        directory.mkdir(parents=True)
        product = "parent" if stage == "aa" or role == "A" else stage
        binary = self.embedded_binaries[product]
        require(sha(binary) == self.embedded_builds[product]["output"]["sha256"], "frozen Embedded ELF changed")
        env = self.driver_env(case, directory, 0)
        cmd = [str(binary), "memory", "UNUSED", case["workload"], str(self.plan["milliseconds"])]
        before_host = host()
        with (directory / "embedded.log").open("wb") as log:
            child = spawn(cmd, cpus=self.allocation["server_cpus"], env=env, cwd=self.work,
                          stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=log, bufsize=0)
            try:
                launch = dict(command=cmd, pid=child.pid, affinity=sorted(os.sched_getaffinity(child.pid)),
                    proc_cmdline=Path(f"/proc/{child.pid}/cmdline").read_bytes().decode().split("\0")[:-1],
                    mode="memory", surface=case["surface"], measurement_scope=EMBEDDED_SCOPE,
                    instrumentation={key: env.get(key) for key in ("LD_PRELOAD", "CUT", "POST_EIO")},
                    settings={key: env[key] for key in ("COMMAND_API", "OWNER", "KEYS", "RESIDENT_KEYS",
                        "VALUE_BYTES", "KEY_BYTES", "PIPELINE", "RESP_VERSION", "MGET_KEYS", "TRACKING_STATE",
                        "MIN_BATCHES", "MAX_MS", "BATCH_LIMIT", "REQUEST_BYTE_LIMIT", "MAX_DRIVER_BYTES")})
                save(directory / "launch.json", launch)
                pipe = Pipe(child)
                require(pipe.json() == {"phase": "ready"}, "Embedded ready barrier")
                before = sample(child.pid)
                start = time.monotonic_ns()
                child.stdin.write(b"run\n")
                child.stdin.flush()
                require(pipe.json() == {"phase": "measured"}, "Embedded measured barrier")
                end = time.monotonic_ns()
                after = sample(child.pid)
                require(before["start_ticks"] == after["start_ticks"], "Embedded process identity changed")
                save(directory / "boundaries.json", dict(start_monotonic_ns=start, end_monotonic_ns=end,
                     process_before=before, process_after=after, measurement_scope=EMBEDDED_SCOPE))
                child.stdin.write(b"finish\n")
                child.stdin.flush()
                result = pipe.json()
                child.wait(timeout=timeout(60))
                save(directory / "client-0.json", result)
                require(child.returncode == 0 and result.get("final_state_verified")
                        and not result["debug_assertions"], "Embedded response/final-state failure")
                require(result["commands"] == result["batches"] * case["pipeline"], "Embedded command denominator")
                require(result["tracking_state"] == "disabled", "Embedded tracking unexpectedly enabled")
                histogram = {}
                for line in (directory / "histogram-0.txt").read_text().splitlines():
                    ns, count = map(int, line.split())
                    require(ns > 0 and count > 0 and ns not in histogram, "invalid Embedded histogram")
                    histogram[ns] = count
                require(sum(histogram.values()) == result["batches"], "Embedded histogram count")
                require(quantile(histogram, 99) == result["p99_us"], "Embedded driver P99 mismatch")
                commands = result["commands"]
                wall = (end - start) / 1e9
                cpu = after["cpu_ns"] - before["cpu_ns"]
                affinity = all(snapshot["affinity"] == self.allocation["server_cpus"] for snapshot in (before, after))
                quality = affinity and result["minimum_batches_met"] and result["batches"] >= self.plan["minimum_batches"] \
                    and result["seconds"] >= self.plan["milliseconds"] / 1000
                row = dict(ordinal=ordinal, stage=stage, case=case["label"], geometry=case, pair=pair,
                    role=role, product=product, surface=case["surface"], mode="memory",
                    embedded_sha256=self.embedded_builds[product]["output"]["sha256"],
                    measurement_scope=EMBEDDED_SCOPE, group_witness_passed=None,
                    group_witness_scope="not_applicable", recovery=None, wal_file_bytes=None,
                    timed_instrumentation=launch["instrumentation"], wall_seconds=wall,
                    commands=commands, batches=result["batches"], commands_per_second=commands / wall,
                    total_cpu_ns_per_command=cpu / commands, batch_p99_us=quantile(histogram, 99),
                    total_rss_kib=after["rss_kib"], total_pss_kib=after["pss_kib"], quality_passed=quality,
                    server_cpu_ns_per_command=None, client_cpu_ns_per_command=None,
                    server_rss_kib=None, server_pss_kib=None, client_rss_kib=None, client_pss_kib=None,
                    reactor_geometry_passed=None, reactor_geometry=dict(status="not_applicable",
                        reason="Embedded driver/service share one process and have no TCP reactors or independent clients."),
                    client_capacity_warning=None, client_cpu_capacity_fraction=None,
                    client_effective_cpu_capacity=None, each_client_cpu_cores=None,
                    server_io_cpu_delta=None, actual_io_threads=None, active_io_threads=None,
                    active_io_physical_cores=None, process_affinity_passed=affinity,
                    each_client_at_least_10000_batches=result["batches"] >= 10000,
                    final_state_verified=True, minimum_client_seconds=result["seconds"],
                    minimum_client_batches=result["batches"], host_before=before_host, host_after=host())
                require(all(isinstance(row[k], (int, float)) and math.isfinite(row[k]) and row[k] > 0
                            for k in EMBEDDED_METRICS), "nonpositive/nonfinite Embedded measurement")
                save(directory / "row.json", row)
                with (self.out / "runs.jsonl").open("a") as stream:
                    stream.write(json.dumps(row, sort_keys=True) + "\n")
                self.rows.append(row)
                progress("cell", ordinal=ordinal, stage=stage, case=case["label"], role=role, pair=pair, quality=quality)
            finally:
                stop(child)
                child.stdin.close()
                child.stdout.close()

    def adverse_stop(self, comparison):
        triggers = []
        for case in comparison["cases"]:
            if not case["eligible"] or case["client_capacity_warning"] or case["aa_client_capacity_warning"]:
                continue
            for metric, threshold, lower in (("commands_per_second", 0.95, True),
                    ("total_cpu_ns_per_command", 1.05, False), ("batch_p99_us", 1.15, False)):
                median = case["median_ratios"][metric]
                if case["adverse_pairs"][metric] == 4 and (median < threshold if lower else median > threshold):
                    triggers.append(dict(case=case["label"], metric=metric, median_ratio=median,
                                         threshold=threshold, strict_adverse_pairs=4))
        return dict(triggered=bool(triggers), triggers=triggers,
                    rule=self.plan["adverse_stop"], scope="Stopping expansion only; not a benefit or adoption threshold.")

    def measure(self):
        require(sha(self.work / "wire") == self.report["wire_binary"]["sha256"], "wire ELF changed")
        selected = []
        for segment in self.plan["segments"]:
            batch = self.plan["cases"][segment["start"]:segment["stop"]]
            if segment["name"] == "ordered_group":
                # No instrumentation runs during any timed window. The witness
                # precedes this segment only, after Memory/Embedded completes.
                for product in ("parent", "dispatch_id"):
                    for case in batch:
                        self.group_preflight(product, case)
            selected += batch
            for stage in ("aa", "dispatch_id"):
                for case, pair, role in scheduled_windows(self.plan, batch, stage):
                    self.cell(stage, case, pair, role)
                save(self.out / ("summary-" + stage + ".json"), self.summary(stage, selected))
            comparison = self.summary("dispatch_id", selected)
            aa = self.summary("aa", selected)
            result = dict(comparisons={"dispatch_id": comparison}, shared_aa=aa,
                all_eligible=comparison["all_eligible"], automatic_performance_acceptance=False,
                candidates_combined=False, completed_windows=len(self.rows), planned_windows=self.plan["expected_windows"],
                completed_cases=[case["label"] for case in selected], group_witnesses=self.group_witnesses)
            self.report.setdefault("completed_segments", []).append(segment["name"])
            if segment["name"] == "memory_embedded":
                require(len(self.rows) == 304, "front segment incomplete")
                stopping = self.adverse_stop(comparison)
                result["preregistered_adverse_stop"] = stopping
                self.report["preregistered_adverse_stop"] = stopping
                if stopping["triggered"]:
                    result.update(all_eligible=False, measured_cases_all_eligible=comparison["all_eligible"],
                        unrun_windows=32, unrun_cases=[case["label"] for case in self.plan["cases"][19:]])
                    self.report.update(complete=False, status="preregistered_adverse_stop", windows=len(self.rows),
                        planned_windows=336, unrun_windows=32, front_segment_complete=True, host_after=host())
                    save(self.out / "identity.json", self.report)
                    save(self.out / "summary.json", result)
                    progress("preregistered-adverse-stop", windows=len(self.rows), unrun_windows=32,
                             triggers=stopping["triggers"])
                    return 2
            save(self.out / "identity.json", self.report)
            save(self.out / "summary.json", result)
        require(len(self.rows) == self.plan["expected_windows"], "planned windows incomplete")
        result["preregistered_adverse_stop"] = self.report["preregistered_adverse_stop"]
        result["unrun_windows"] = 0
        self.report.update(complete=True, host_after=host(), windows=len(self.rows),
                           status="completed_valid_pairs" if result["all_eligible"] else "completed_diagnostic_gates")
        save(self.out / "identity.json", self.report)
        save(self.out / "summary.json", result)
        return 0 if result["all_eligible"] else 2

    def summary(self, stage, selected=None):
        selected = self.plan["cases"] if selected is None else selected
        aa = self.summary("aa", selected) if stage != "aa" else None
        cases = []
        for case in selected:
            tcp = case["surface"] == "tcp"
            metrics = metrics_for(case)
            case_rows = [r for r in self.rows if r["stage"] == stage and r["case"] == case["label"]]
            pairs = []
            for pair in range(len(self.plan["aa_first" if stage == "aa" else "ab_first"])):
                rows = [r for r in self.rows if (r["stage"], r["case"], r["pair"]) == (stage, case["label"], pair)]
                require(len(rows) == 2 and {r["role"] for r in rows} == {"A", "B"}, "incomplete pair")
                arms = {r["role"]: r for r in rows}
                pairs.append(dict(pair=pair, order=[r["role"] for r in rows],
                    ordinals=[r["ordinal"] for r in rows],
                    ratios={m: arms["B"][m] / arms["A"][m] for m in metrics},
                    quality_passed=all(r["quality_passed"] for r in rows),
                    reactor_geometry_passed=all(r["reactor_geometry_passed"] for r in rows) if tcp else None,
                    client_capacity_warning=any(r["client_capacity_warning"] for r in rows) if tcp else None,
                    group_witness_passed=all(r["group_witness_passed"] for r in rows)
                        if case["mode"] != "memory" else None))
            require(len(case_rows) == 8, "case does not have all eight windows")
            medians = {m: statistics.median(p["ratios"][m] for p in pairs) for m in metrics}
            quality = all(p["quality_passed"] for p in pairs)
            gates = {m: dict(median_ratio=medians[m], bounds=b,
                             passed=b[0] <= medians[m] <= b[1])
                     for m, b in self.plan["aa_bounds"].items() if m in metrics} if stage == "aa" else {}
            prior = None if stage == "aa" else next(c for c in aa["cases"] if c["label"] == case["label"])
            aa_valid = quality and all(g["passed"] for g in gates.values()) if prior is None else prior["eligible"]
            eligible = quality and aa_valid
            limited = any(p["client_capacity_warning"] for p in pairs) if tcp else None
            aa_limited = (limited if prior is None else prior["client_capacity_warning"]) if tcp else None
            cases.append(dict(label=case["label"], surface=case["surface"], mode=case["mode"], pairs=pairs,
                median_ratios=medians, measurement_scope=scope_for(case),
                minimum_client_batches=min(r["minimum_client_batches"] for r in case_rows),
                each_client_at_least_10000_batches=all(r["each_client_at_least_10000_batches"] for r in case_rows),
                quality_passed=quality, aa_valid=aa_valid, eligible=eligible, gates=gates,
                reactor_geometry_passed=all(p["reactor_geometry_passed"] for p in pairs) if tcp else None,
                reactor_geometry_scope=reactor_model(case["mode"]) if tcp else "not_applicable",
                client_capacity_warning=limited, aa_client_capacity_warning=aa_limited,
                client_capacity_scope="Independent client processes" if tcp else "not_applicable",
                throughput_conclusion_allowed=eligible and not limited and not aa_limited,
                group_witness_passed=all(p["group_witness_passed"] for p in pairs)
                    if case["mode"] != "memory" else None,
                group_witness_scope="preflight_only" if case["mode"] != "memory" else "not_applicable",
                improved_pairs={m: sum(p["ratios"][m] > 1 if m == "commands_per_second"
                                      else p["ratios"][m] < 1 for p in pairs) for m in metrics},
                adverse_pairs={m: sum(p["ratios"][m] < 1 if m == "commands_per_second"
                                     else p["ratios"][m] > 1 for p in pairs) for m in metrics},
                classification=("eligible_resource_limited_no_throughput_conclusion" if limited or aa_limited else
                                "eligible_for_review_not_adoption") if eligible else "diagnostic_no_positive_claim",
                p99_scope="Pooled nearest-rank whole-batch latency including reply checks, not per-command latency."))
        return dict(stage=stage, ratio="B/A", arms={"A": "parent", "B": "parent" if stage == "aa" else "dispatch_id"},
                    cases=cases, all_eligible=all(c["eligible"] for c in cases),
                    automatic_performance_acceptance=False, aa_subtraction=False,
                    policy="Within each segment AA precedes AB. All pairs retained; no retries, trimming or pooling. Failed AA makes AB diagnostic.",
                    resource_policy="TCP: two physical server and two distinct client cores, maxclients16; Write main-task and Memory/Sync named-worker gates. TCP4 Memory/Sync adds a distinct-active-physical-endpoint gate, not a scheduling trace. Embedded uses one combined process on the server mask; independent-client/reactor gates are not applicable. Native aarch64 Linux only.",
                    cpu_scope="Per-case accounting: TCP all service threads plus independent clients; Embedded whole driver+service process. No cross-surface split equivalence.",
                    memory_scope="Per-case live RSS/PSS at the measured barrier before final checks; Embedded totals are not split.")


def quantile(points, percentile):
    rank = (sum(points.values()) * percentile + 99) // 100
    for ns, count in sorted(points.items()):
        rank -= count
        if rank <= 0:
            return ns / 1000
    raise RuntimeError("empty histogram")


def main():
    global DEADLINE
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--repo", type=Path)
    parser.add_argument("--work", type=Path)
    parser.add_argument("--output", type=Path)
    parser.add_argument("--candidate")
    parser.add_argument("--check-plan", action="store_true")
    parser.add_argument("--check-readers", action="store_true")
    args = parser.parse_args()
    plan = json.loads((HERE / "plan.json").read_text())
    validate_plan(plan)
    checks = reader_regression(plan)
    section_checks = elf_section_reader_regression()
    link_checks = embedded_link_reader_regression()
    reactor_checks = reactor_reader_regression()
    plan_checks = plan_scheduler_regression(plan)
    if args.check_readers:
        progress("reader-checks", **checks, elf_section_reader=section_checks, embedded_link_reader=link_checks,
                 reactor_reader=reactor_checks, plan_scheduler=plan_checks)
        return 0
    if args.check_plan:
        progress("plan-valid", cases=len(plan["cases"]),
                 windows=plan["expected_windows"], products=["parent", "dispatch_id"],
                 reader_checks=checks, elf_section_reader=section_checks, embedded_link_reader=link_checks,
                 reactor_reader=reactor_checks, plan_scheduler=plan_checks)
        return 0
    require(all((args.repo, args.work, args.output, args.candidate)), "repo/work/output/candidate required")
    require(sys.platform == "linux", "Linux process accounting is required")
    DEADLINE = time.monotonic() + plan["deadline_seconds"]

    def interrupted(signum, frame):
        raise TimeoutError(f"study interrupted by signal {signum}")

    for number in (signal.SIGALRM, signal.SIGTERM, signal.SIGINT):
        signal.signal(number, interrupted)
    signal.alarm(plan["deadline_seconds"])
    study = None
    try:
        study = Study(args, plan)
        study.report["reader_regression"] = checks
        study.report["elf_section_reader_regression"] = section_checks
        study.report["embedded_link_reader_regression"] = link_checks
        study.report["reactor_reader_regression"] = reactor_checks
        study.report["plan_scheduler_regression"] = plan_checks
        study.prepare()
        for role, commit in study.commits.items():
            study.build(role, commit)
            study.build_embedded(role)
            study.record_sections(role)
            study.oracle(role)
        return study.measure()
    except BaseException as error:
        if study is not None:
            study.report.update(complete=False, status="failed", windows=len(study.rows),
                                error=type(error).__name__ + ": " + str(error), host_after=host(),
                                traceback=traceback.format_exc(limit=8))
            save(study.out / "identity.json", study.report)
        progress("failed", error=type(error).__name__ + ": " + str(error))
        return 1
    finally:
        signal.alarm(0)
        for child in tuple(ACTIVE):
            stop(child)
        if study is not None:
            limit_logs(study.out)


if __name__ == "__main__":
    sys.exit(main())
