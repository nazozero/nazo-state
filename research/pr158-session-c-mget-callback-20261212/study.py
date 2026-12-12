#!/usr/bin/env python3
"""Session C: independent parent/MGET callback TCP study on the frozen e08 baseline."""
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
PREFIX = "research/pr158-session-c-mget-callback-20261212/"
ACTIVE = set()
DEADLINE = float("inf")
ANSI = re.compile(r"\x1b(?:\[[0-?]*[ -/]*[@-~]|\][^\x07\x1b]*(?:\x07|\x1b\\))")
BUILD_RESOURCE_SCOPE = (
    "A fresh Python wrapper runs only the build child, then records "
    "getrusage(RUSAGE_CHILDREN). max_rss_kib is the Linux-reported maximum for "
    "that child and its waited-for descendants, not the sum or concurrent peak "
    "RSS of the process tree. Parent compiles dependencies; MGET reuses dependency "
    "artifacts after cleaning first-party packages. Whole-build wall/CPU/RSS are "
    "resource observations, not an isolated monomorphization or build-time benefit claim."
)
METRICS = (
    "commands_per_second", "server_cpu_ns_per_command",
    "client_cpu_ns_per_command", "total_cpu_ns_per_command", "batch_p99_us",
    "server_rss_kib", "server_pss_kib", "client_rss_kib", "client_pss_kib",
    "total_rss_kib", "total_pss_kib",
)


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
    require(len(allowed) >= 2, "two disjoint CPU masks are required")
    topology = {
        str(cpu): read_optional(f"/sys/devices/system/cpu/cpu{cpu}/topology/thread_siblings_list")
        or str(cpu) for cpu in allowed
    }
    groups = {}
    for cpu in allowed:
        groups.setdefault(topology[str(cpu)], cpu)
    independent = list(groups.values())
    # Prefer one logical CPU per physical core, then use explicitly recorded SMT
    # siblings when the hosted runner has four logical CPUs on two cores.
    selected = independent + [cpu for cpu in allowed if cpu not in independent]
    raw = read_optional("/sys/fs/cgroup/cpu.max")
    quota = None
    if raw and raw.split()[0] != "max":
        limit, period = map(int, raw.split())
        quota = limit / period
    count = min(len(selected), 8, max(2, math.ceil(quota)) if quota is not None else 8)
    # Preserve the inherited CPU allocation across both arms. This sets
    # process affinity; actual reactor count and physical sharing are observations.
    if count == 5:
        count = 4
    nserver = 4 if count >= 6 else 3 if count >= 4 else 1
    server, clients = selected[:nserver], selected[nserver:count]
    require(server and clients and set(server).isdisjoint(clients), "overlapping CPU masks")
    server_physical = {topology[str(cpu)] for cpu in server}
    client_physical = {topology[str(cpu)] for cpu in clients}
    shares_physical = bool(server_physical & client_physical)
    return dict(
        allowed=allowed, server_cpus=server, client_cpus=clients,
        physical_representatives=independent, thread_siblings=topology,
        cpu_physical_cores={str(cpu): physical_cpu(cpu) for cpu in allowed},
        cacheline_bytes={str(cpu): read_optional(
            f"/sys/devices/system/cpu/cpu{cpu}/cache/index0/coherency_line_size") for cpu in allowed},
        shared_physical_core=shares_physical, server_uses_smt=len(server) > len(server_physical),
        server_client_shared_physical_groups=sorted(server_physical & client_physical),
        cpu_quota_cores=quota, server_maxclients=16,
        tcp4_clients_share_cpu=len(clients) < 4,
        interpretation="Same logical masks for every arm. SMT sharing is explicit; three logical reactor CPUs do not imply three independent physical cores. Architectures remain separate.",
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


def validate_plan(plan):
    require(plan["base"] == "e08ec3a4984c6d04eddd08bce13f3b87a95b2f20", "baseline changed")
    require(plan["schema"] == "pr158-session-c-mget-callback-v1", "study schema changed")
    require(plan["mget"] == "GITHUB_SHA", "MGET candidate must be the frozen workflow SHA")
    require(plan["mget_product"] == "5b8d62b06a495fdf238ff95356f24bc67c4725d8", "MGET product changed")
    require(plan["runner_source"] == "8f1d5b4b1f85aedf23ddc5591bc9a94ea3881b36", "runner source changed")
    require("effects" not in plan and "layout" not in plan, "unrelated product arm")
    require(plan["runner"] == "ubuntu-24.04" and plan["architecture"] == "x86_64", "first study is x86 only")
    require(plan["oracle_sha256"] == "873041c287334744333d2798e69f18b371ea46c2f280168b3d79ce13e6dfb88b",
            "common eight-case oracle changed")
    require(sha(HERE / "effects_oracle.py") == plan["oracle_sha256"], "oracle bytes changed")
    require(plan["milliseconds"] >= 3000 and plan["minimum_batches"] >= 1000, "insufficient window")
    require(plan["aa_first"] == ["A", "B", "B", "A"], "AA order changed")
    require(plan["ab_first"] == ["A", "B", "B", "A"], "AB order changed")
    cases = plan["cases"]
    fields = ("label", "protocol", "clients", "pipeline", "workload", "mget_keys")
    frozen_cases = [
        ("r2-tcp4-p16-get", 2, 4, 16, "get", 1),
        ("r2-tcp4-p16-set", 2, 4, 16, "set", 1),
        ("r2-tcp4-p16-mixed20", 2, 4, 16, "mixed20", 1),
        ("r2-tcp4-p16-mixed50", 2, 4, 16, "mixed50", 1),
        ("r2-tcp4-p16-mget4", 2, 4, 16, "mget", 4),
        ("r2-tcp4-p16-mget64", 2, 4, 16, "mget", 64),
        ("r2-tcp1-p1-get", 2, 1, 1, "get", 1),
        ("r2-tcp1-p1-set", 2, 1, 1, "set", 1),
        ("r3-tcp4-p16-get", 3, 4, 16, "get", 1),
        ("r3-tcp4-p16-set", 3, 4, 16, "set", 1),
        ("r3-tcp4-p16-mget4", 3, 4, 16, "mget", 4),
        ("r3-tcp4-p16-mget64", 3, 4, 16, "mget", 64),
    ]
    require([tuple(c[k] for k in fields) for c in cases] == frozen_cases, "frozen ordinary cases changed")
    require(plan["expected_windows"] == 192
            == len(cases) * 2 * (len(plan["aa_first"]) + len(plan["ab_first"])), "window plan changed")
    for case in cases:
        require(case["clients"] in (1, 4) and case["protocol"] in (2, 3), "case transport")
        require(case["pipeline"] in (1, 16), "case pipeline")
        require(case["workload"] in ("get", "set", "mixed20", "mixed50", "mget"), "case workload")
        require(case["mget_keys"] in (1, 4, 64), "MGET width")
    required = {(w, n) for w, n in (("get", 1), ("set", 1), ("mixed20", 1),
                                    ("mixed50", 1), ("mget", 4), ("mget", 64))}
    actual = {(c["workload"], c["mget_keys"]) for c in cases
              if (c["clients"], c["pipeline"], c["protocol"]) == (4, 16, 2)}
    require(required <= actual, "missing ordinary TCP4 path")
    require(plan["wire"]["sha256"] == "e2d42b83856e6f37f72d14ef033d10d10e4a98c1cece45b1d966e5ae7eadcb75",
            "inherited wire driver changed")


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
                "CARGO_BUILD_TARGET", "SERVICE_CGU",
            ):
                self.env.pop(key)
        self.env.update(CARGO_TARGET_DIR=str(self.target), CARGO_INCREMENTAL="0",
                        CARGO_BUILD_JOBS="1", CARGO_TERM_COLOR="never", GIT_TERMINAL_PROMPT="0")
        self.binaries, self.builds, self.rows = {}, {}, []
        self.allocation = resources()
        self.report = dict(schema="pr158-session-c-mget-callback-v1", complete=False,
                           performance_accepted=False, plan=plan, resources=self.allocation,
                           comparisons="Shared parent/parent AA; independent MGET callback/parent AB. Exactly two product arms.",
                           host_before=host(), builds=self.builds)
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
        self.commits = dict(parent=self.plan["base"], mget=candidate)
        for role, commit in (("base", self.plan["base"]), ("mget-product", self.plan["mget_product"]),
                             ("wire", self.plan["wire"]["commit"])):
            self.command("fetch-" + role, ["git", "fetch", "--no-tags", "--depth=1", "--filter=blob:none",
                                          "origin", commit], seconds=180)
        product_path = "crates/nazo-state-server/src/commands.rs"
        changed = self.git("candidate-paths", "diff", "--name-only", self.plan["base"], candidate).splitlines()
        allowed = {product_path, "docs/convergence/source-manifest.json",
                   ".github/workflows/session-c-mget-study.yml"}
        require(product_path in changed, "missing intended MGET callback delta")
        require(all(p in allowed or p.startswith(PREFIX) for p in changed), "unrelated candidate source delta")
        product_paths = self.git("product-paths", "diff", "--name-only", self.plan["base"],
                                 self.plan["mget_product"]).splitlines()
        require(set(product_paths) == {product_path, "docs/convergence/source-manifest.json",
                                      PREFIX + "CHECKPOINT.md"}, "frozen MGET leaf paths changed")
        product_commit = self.git("product-parent", "cat-file", "-p", self.plan["mget_product"])
        require(re.findall(r"(?m)^parent ([0-9a-f]{40})$", product_commit) == [self.plan["base"]],
                "MGET product must be an independent direct child of baseline")
        product_blob = self.git("product-blob", "rev-parse", self.plan["mget_product"] + ":" + product_path).strip()
        candidate_blob = self.git("candidate-product-blob", "rev-parse", candidate + ":" + product_path).strip()
        require(candidate_blob == product_blob, "candidate production source differs from frozen MGET leaf")
        production_identity = dict(path=product_path, frozen_leaf=self.plan["mget_product"],
            baseline=self.plan["base"], blob=product_blob, candidate_blob=candidate_blob,
            frozen_leaf_changed_paths=product_paths)
        frozen = {}
        for name in ("study.py", "plan.json", "effects_oracle.py", "build_resources.py"):
            path = HERE / name
            body = self.command("freeze-" + name.replace(".", "-"),
                                ["git", "show", candidate + ":" + PREFIX + name], capture=True)
            require(path.read_bytes() == body, "uncommitted common input: " + name)
            frozen[name] = dict(bytes=len(body), sha256=sha(path))
        require(frozen["effects_oracle.py"]["sha256"] == self.plan["oracle_sha256"], "oracle identity changed")
        workflow_path = ".github/workflows/session-c-mget-study.yml"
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
        wire = self.work / "wire.rs"
        wire.write_bytes(self.command("wire-source", ["git", "show",
                         self.plan["wire"]["commit"] + ":" + self.plan["wire"]["path"]], capture=True))
        require(sha(wire) == self.plan["wire"]["sha256"], "legacy wire identity mismatch")
        self.report.update(candidate=candidate, commits=self.commits,
                           changed_paths=dict(mget=changed), production_identity=production_identity, common_inputs=frozen,
                           wire_source=self.plan["wire"],
                           toolchain=self.command("rustc-version", ["rustc", "+1.100.0", "-Vv"], capture=True).decode(),
                           cargo=self.command("cargo-version", ["cargo", "+1.100.0", "-V"], capture=True).decode(),
                           source_path=str(self.source), target_path=str(self.target),
                           build_environment={k: self.env[k] for k in
                                              ("CARGO_TARGET_DIR", "CARGO_BUILD_JOBS", "CARGO_INCREMENTAL", "CARGO_TERM_COLOR")})
        targets = re.findall(r"(?m)^host: (\S+)$", self.report["toolchain"])
        require(len(targets) == 1, "missing or ambiguous rustc host target")
        require(targets[0] == "x86_64-unknown-linux-gnu", "first MGET study requires native x86_64 Linux")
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
        self.report["wire_binary"] = dict(path=str(self.work / "wire"), sha256=sha(self.work / "wire"))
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

    def oracle(self, role):
        # Fail fast after each build; every oracle completes before measurement.
        directory = self.out / "oracle" / role
        self.command("oracle-" + role, [sys.executable, str(HERE / "effects_oracle.py"),
                     "--server", str(self.binaries[role]), "--output", str(directory)],
                     seconds=self.plan["oracle_timeout_seconds"])
        require(sha(self.binaries[role]) == self.builds[role]["sha256"], "oracle changed an ELF")
        progress("oracle-passed", role=role)

    def cell(self, stage, case, pair, role):
        ordinal = len(self.rows)
        directory = self.out / "cells" / f"{ordinal:04d}-{stage}-{case['label']}-{role}"
        directory.mkdir(parents=True)
        product = "parent" if stage == "aa" or role == "A" else stage
        binary = self.binaries[product]
        require(sha(binary) == self.builds[product]["sha256"], "frozen service ELF changed")
        children, handles = [], []
        server = None
        before_host = host()
        try:
            log = (directory / "server.log").open("wb")
            handles.append(log)
            command = [str(binary), "127.0.0.1:0", str(self.allocation["server_maxclients"])]
            server = spawn(command, cpus=self.allocation["server_cpus"], cwd=self.work,
                           stdout=subprocess.PIPE, stderr=log, stdin=subprocess.DEVNULL, env=self.env)
            port = int(Pipe(server).line(90).strip().rsplit(":", 1)[1])
            require(0 < port < 65536, "invalid listening port")
            with socket.create_connection(("127.0.0.1", port), timeout=5):
                pass
            launch = dict(command=command, pid=server.pid, affinity=sorted(os.sched_getaffinity(server.pid)),
                          proc_cmdline=Path(f"/proc/{server.pid}/cmdline").read_bytes().decode().split("\0")[:-1],
                          mode="memory", product=product, clients=[])
            pipes = []
            for i in range(case["clients"]):
                env = dict(self.env, OWNER="" if case["clients"] == 1 else f"c{i}:",
                           KEYS="64", RESIDENT_KEYS="64", VALUE_BYTES="32", KEY_BYTES="8",
                           PIPELINE=str(case["pipeline"]), RESP_VERSION=str(case["protocol"]),
                           MGET_KEYS=str(case["mget_keys"]), TRACKING_STATE="disabled",
                           MAX_DRIVER_BYTES=str(64 * 1024 * 1024),
                           MIN_BATCHES=str(self.plan["minimum_batches"]), MAX_MS="15000",
                           BATCH_LIMIT="100000000", REQUEST_BYTE_LIMIT=str(2**63),
                           HISTOGRAM=str(directory / f"histogram-{i}.txt"))
                cmd = [str(self.work / "wire"), "tcp", str(port), case["workload"], str(self.plan["milliseconds"])]
                pins = [self.allocation["client_cpus"][i % len(self.allocation["client_cpus"])]]
                errors = (directory / f"client-{i}.log").open("wb")
                handles.append(errors)
                child = spawn(cmd, cpus=pins, env=env, stdin=subprocess.PIPE,
                              stdout=subprocess.PIPE, stderr=errors, bufsize=0)
                children.append(child)
                pipes.append(Pipe(child))
                launch["clients"].append(dict(command=cmd, pid=child.pid, affinity=pins,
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
            io_deltas = {}
            for tid, after in server_after["io_threads"].items():
                before = server_before["io_threads"].get(tid)
                require(before is not None and before["start_ticks"] == after["start_ticks"], "reactor identity changed")
                io_deltas[tid] = dict(name=after["name"], affinity=after["affinity"],
                    user_ticks=after["user_ticks"] - before["user_ticks"],
                    system_ticks=after["system_ticks"] - before["system_ticks"],
                    last_cpu_before=before["last_cpu"], last_cpu_after=after["last_cpu"],
                    physical_core_before=before["physical_core"], physical_core_after=after["physical_core"])
            active_reactors = sum(r["user_ticks"] + r["system_ticks"] > 0 for r in io_deltas.values())
            active_physical = {r["physical_core_after"] for r in io_deltas.values()
                               if r["user_ticks"] + r["system_ticks"] > 0 and r["physical_core_after"] is not None}
            client_capacity = client_cpu / ((end - start) * len(self.allocation["client_cpus"]))
            quality = all(r["minimum_batches_met"] and r["batches"] >= self.plan["minimum_batches"]
                          and r["seconds"] >= self.plan["milliseconds"] / 1000 for r in results)
            row = dict(ordinal=ordinal, stage=stage, case=case["label"], geometry=case, pair=pair,
                       role=role, product=product, server_sha256=self.builds[product]["sha256"],
                       wall_seconds=wall, commands=commands, batches=sum(r["batches"] for r in results),
                       commands_per_second=commands / wall, server_cpu_ns_per_command=server_cpu / commands,
                       client_cpu_ns_per_command=client_cpu / commands,
                       total_cpu_ns_per_command=(server_cpu + client_cpu) / commands,
                       batch_p99_us=quantile(histogram, 99), quality_passed=quality,
                       server_io_cpu_delta=io_deltas, actual_io_threads=len(io_deltas),
                       active_io_threads=active_reactors, active_io_physical_cores=sorted(active_physical),
                       scheduling_scope="Per-thread CPU deltas and last-CPU snapshots, not a complete scheduling trace.",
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

    def measure(self):
        require(sha(self.work / "wire") == self.report["wire_binary"]["sha256"], "wire ELF changed")
        for stage in ("aa", "mget"):
            for case in self.plan["cases"]:
                for pair, first in enumerate(self.plan["aa_first" if stage == "aa" else "ab_first"]):
                    for role in (("A", "B") if first == "A" else ("B", "A")):
                        self.cell(stage, case, pair, role)
            save(self.out / ("summary-" + stage + ".json"), self.summary(stage))
        require(len(self.rows) == self.plan["expected_windows"], "planned windows incomplete")
        comparisons = {"mget": self.summary("mget")}
        result = dict(comparisons=comparisons, shared_aa=self.summary("aa"),
                      all_eligible=all(s["all_eligible"] for s in comparisons.values()),
                      automatic_performance_acceptance=False, candidates_combined=False)
        self.report.update(complete=True, host_after=host(), windows=len(self.rows),
                           status="completed_valid_pairs" if result["all_eligible"] else "completed_diagnostic_aa")
        save(self.out / "identity.json", self.report)
        save(self.out / "summary.json", result)
        return 0 if result["all_eligible"] else 2

    def summary(self, stage):
        aa = self.summary("aa") if stage != "aa" else None
        cases = []
        for case in self.plan["cases"]:
            pairs = []
            for pair in range(len(self.plan["aa_first" if stage == "aa" else "ab_first"])):
                rows = [r for r in self.rows if (r["stage"], r["case"], r["pair"]) == (stage, case["label"], pair)]
                require(len(rows) == 2 and {r["role"] for r in rows} == {"A", "B"}, "incomplete pair")
                arms = {r["role"]: r for r in rows}
                pairs.append(dict(pair=pair, order=[r["role"] for r in rows],
                    ordinals=[r["ordinal"] for r in rows],
                    ratios={m: arms["B"][m] / arms["A"][m] for m in METRICS},
                    quality_passed=all(r["quality_passed"] for r in rows),
                    client_capacity_warning=any(r["client_capacity_warning"] for r in rows)))
            medians = {m: statistics.median(p["ratios"][m] for p in pairs) for m in METRICS}
            quality = all(p["quality_passed"] for p in pairs)
            gates = {m: dict(median_ratio=medians[m], bounds=b,
                             passed=b[0] <= medians[m] <= b[1])
                     for m, b in self.plan["aa_bounds"].items()} if stage == "aa" else {}
            aa_valid = quality and all(g["passed"] for g in gates.values()) if stage == "aa" else next(
                c["eligible"] for c in aa["cases"] if c["label"] == case["label"])
            eligible = quality and aa_valid
            limited = any(p["client_capacity_warning"] for p in pairs)
            cases.append(dict(label=case["label"], pairs=pairs, median_ratios=medians,
                quality_passed=quality, aa_valid=aa_valid, eligible=eligible, gates=gates,
                client_capacity_warning=limited,
                improved_pairs={m: sum(p["ratios"][m] > 1 if m == "commands_per_second"
                                      else p["ratios"][m] < 1 for p in pairs) for m in METRICS},
                classification=("eligible_resource_limited_no_throughput_conclusion" if limited else
                                "eligible_for_review_not_adoption") if eligible else "diagnostic_no_positive_claim",
                p99_scope="Pooled nearest-rank whole-batch latency including reply checks, not per-command latency."))
        return dict(stage=stage, ratio="B/A", arms={"A": "parent", "B": "parent" if stage == "aa" else "mget"},
                    cases=cases, all_eligible=all(c["eligible"] for c in cases),
                    automatic_performance_acceptance=False, aa_subtraction=False,
                    policy="All pairs retained; no retries, trimming or pooling across pairs/workloads. Failed AA makes AB diagnostic.",
                    resource_policy="Client saturation and SMT sharing limit throughput conclusions, including absence of benefit. Reactor CPU deltas, identities, affinities and last-CPU topology remain observations, not an eligibility gate. This frozen study runs only native x86_64 Linux.",
                    cpu_scope="All service threads plus all client processes; startup/final checks outside boundaries.",
                    memory_scope="Live server/client RSS and PSS sampled at the measured barrier before final checks.")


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
    if args.check_readers:
        progress("reader-checks", **checks)
        return 0
    if args.check_plan:
        progress("plan-valid", cases=len(plan["cases"]),
                 windows=plan["expected_windows"], products=["parent", "mget"],
                 reader_checks=checks)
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
        study.prepare()
        for role, commit in study.commits.items():
            study.build(role, commit)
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
