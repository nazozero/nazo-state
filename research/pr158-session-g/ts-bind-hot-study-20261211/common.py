"""Evidence, process and lock primitives; importing this module executes no study."""
from contextlib import contextmanager
import datetime as dt
import fcntl
import hashlib
import importlib.util
import json
import math
import os
from pathlib import Path
import selectors
import signal
import statistics
import subprocess
import sys
import time

sys.dont_write_bytecode = True
HERE = Path(__file__).resolve().parent
MEASUREMENT = "29da91b047ee113be2d4ee661a7c3764e0109b0e47e32caad89763311217f35e"
BASE = "7b434a55b2d6718453ed5857234efed7c9eda8cb"
CANDIDATE = "0a457b40439fd92f8b18e8275fc6d7bb06031ebc"


def utc():
    return dt.datetime.now(dt.timezone.utc).isoformat()


def write(path, value):
    path = Path(path)
    path.parent.mkdir(parents=True, exist_ok=True)
    temporary = path.with_name(path.name + ".writing")
    temporary.write_text(json.dumps(value, sort_keys=True, indent=2, allow_nan=False) + "\n")
    temporary.replace(path)


def digest(path):
    path = Path(path)
    with path.open("rb") as stream:
        sha = hashlib.file_digest(stream, "sha256").hexdigest()
    return {"bytes": path.stat().st_size, "sha256": sha}


def load(path):
    return json.loads(Path(path).read_text())


def require(condition, message):
    if not condition:
        raise AssertionError(message)


def contract():
    value = load(HERE / "contract.json")
    body = json.dumps(value["measurement"], sort_keys=True, separators=(",", ":")).encode()
    require(hashlib.sha256(body).hexdigest() == value["measurement_sha256"] == MEASUREMENT,
            "frozen measurement dimensions changed")
    require(value["products"]["baseline"]["sha"] == BASE and
            value["products"]["candidate"]["sha"] == CANDIDATE, "wrong product pair")
    return value


def module(name, path):
    spec = importlib.util.spec_from_file_location(name, path)
    value = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(value)
    return value


def git(repo, *args, timeout=30, raw=False):
    result = subprocess.run(["git", "-C", str(repo), *map(str, args)], check=True,
                            stdout=subprocess.PIPE, stderr=subprocess.PIPE, timeout=timeout,
                            env=os.environ | {"GIT_NO_LAZY_FETCH": "1"})
    return result.stdout if raw else result.stdout.decode().strip()


def source_receipt(root):
    """Full original tracked bytes, modes and Git blob identities, never a patch label."""
    require(not git(root, "status", "--porcelain=v1", "--untracked-files=all"), "source is dirty")
    values = []
    for entry in git(root, "ls-files", "-s", "-z", raw=True).split(b"\0"):
        if not entry:
            continue
        header, name = entry.split(b"\t", 1)
        mode, blob, stage = header.decode().split()
        path = root / os.fsdecode(name)
        require(mode in ("100644", "100755") and stage == "0" and path.is_file()
                and not path.is_symlink(), "missing/nonregular tracked source: " + str(path))
        body = path.read_bytes()
        actual = hashlib.sha1(b"blob " + str(len(body)).encode() + b"\0" + body).hexdigest()
        require(actual == blob, "source body differs from Git: " + str(path))
        values.append(dict(path=os.fsdecode(name), mode=mode, git_blob=blob,
                           bytes=len(body), sha256=hashlib.sha256(body).hexdigest()))
    ignored = []
    for raw in git(root, "ls-files", "--others", "--ignored", "--exclude-standard", "-z", raw=True).split(b"\0"):
        if raw:
            name = os.fsdecode(raw)
            path = root / name
            require(path.is_file() and not path.is_symlink(), "nonregular ignored input")
            ignored.append(dict(path=name, **digest(path)))
    return dict(sha=git(root, "rev-parse", "HEAD"), tree=git(root, "rev-parse", "HEAD^{tree}"),
                path=str(root), clean=True, files=values, ignored_files=ignored)


def kill_group(child):
    # A failed group leader can already have exited while its descendants live.
    # Always address our dedicated process group, not only a still-live leader.
    try:
        os.killpg(child.pid, signal.SIGKILL)
    except ProcessLookupError:
        pass
    child.wait(timeout=15)


def command(argv, cwd, env, folder, timeout, *, cpus=None, inherited_fd=None, own_group=True):
    """An outer owned group, or an inner command inheriting that same stage group.

    Inner build commands must never detach: an outer deadline must kill Cargo,
    rustc and Git descendants even if the Python build controller cannot unwind.
    On an inner failure only its direct child is reaped here; the exception is
    propagated to the outer owner, which unconditionally kills the whole group.
    """
    require(own_group or os.getpgrp() == os.getpid(), "nested build controller must own its inherited outer stage group")
    folder = Path(folder)
    folder.mkdir(parents=True, exist_ok=False)
    argv = list(map(str, argv))
    if cpus is not None:
        argv = ["taskset", "-c", ",".join(map(str, cpus)), *argv]
    record = dict(argv=argv, cwd=str(cwd), started_at=utc(), started_ns=time.monotonic_ns(),
                  timeout_seconds=timeout, affinity_cpus=cpus,
                  own_process_group=own_group, inherited_process_group=None if own_group else os.getpgrp(),
                  environment={k: v for k, v in env.items() if k.startswith(("CARGO_PROFILE_", "CARGO_BUILD_"))
                               or k in ("RUSTFLAGS", "CARGO_ENCODED_RUSTFLAGS", "RUSTC",
                                        "RUSTC_WORKSPACE_WRAPPER", "CARGO_TARGET_DIR", "G_RUSTC_RECEIPTS")})
    write(folder / "command.json", record)
    child = None
    try:
        with (folder / "stdout.log").open("wb") as stdout, (folder / "stderr.log").open("wb") as stderr:
            child = subprocess.Popen(argv, cwd=cwd, env=env, stdout=stdout, stderr=stderr,
                                     start_new_session=own_group,
                                     pass_fds=() if inherited_fd is None else (inherited_fd,))
            record["pid"] = child.pid
            write(folder / "command.json", record)
            try:
                record["exit_code"] = child.wait(timeout=timeout)
            except subprocess.TimeoutExpired:
                record["timed_out"] = True
                if own_group:
                    kill_group(child)
                else:
                    child.kill(); child.wait(timeout=15)
                record["exit_code"] = child.returncode
                raise
        require(record["exit_code"] == 0, "command failed: " + str(folder))
    finally:
        if child is not None:
            if own_group:
                kill_group(child)
            elif child.poll() is None:
                child.kill(); child.wait(timeout=15)
        record.update(ended_at=utc(), ended_ns=time.monotonic_ns())
        write(folder / "completion.json", record)
    return folder / "stdout.log"


@contextmanager
def heavy_lock(path):
    path = Path(path).resolve()
    path.parent.mkdir(parents=True, exist_ok=True)
    with path.open("a+") as lock:
        fcntl.flock(lock.fileno(), fcntl.LOCK_EX | fcntl.LOCK_NB)
        st = os.fstat(lock.fileno())
        yield lock.fileno(), dict(path=str(path), device=st.st_dev, inode=st.st_ino,
                                 mode="exclusive-nonblocking", physical_host_exclusive=False)


def inherited_lock():
    fd = int(os.environ["G_HOT_LOCK_FD"])
    path = Path(os.environ["G_HOT_LOCK_PATH"])
    a, b = os.fstat(fd), path.stat()
    require((a.st_dev, a.st_ino) == (b.st_dev, b.st_ino), "inherited lock inode mismatch")
    # The inherited open-file description shares the controller's already-held lock.
    fcntl.flock(fd, fcntl.LOCK_EX | fcntl.LOCK_NB)
    return fd


def executable_stat(path):
    st = Path(path).stat()
    return dict(device=st.st_dev, inode=st.st_ino, size=st.st_size,
                mtime_ns=st.st_mtime_ns, ctime_ns=st.st_ctime_ns)


def bind_executable(pid, binary):
    """No ELF-body hashing during sampling; bind /proc/exe to frozen prehashed inode."""
    actual = executable_stat(f"/proc/{pid}/exe")
    require(actual == binary["execution_stat"], "running ELF inode/stat differs from frozen body")
    return dict(pid=pid, proc_exe=os.readlink(f"/proc/{pid}/exe"), actual_stat=actual,
                prehashed_sha256=binary["sha256"], original_cargo_path=binary.get("original_path"))


def read_json_line(child, timeout, log):
    with selectors.DefaultSelector() as selector:
        selector.register(child.stdout, selectors.EVENT_READ)
        require(bool(selector.select(timeout)), "driver barrier timeout")
    line = child.stdout.readline()
    require(bool(line), "driver ended before required barrier")
    log.write(line)
    log.flush()
    return json.loads(line)


def samples(sampler, processes):
    values = {}
    began = time.monotonic_ns()
    for role, (child, binary) in processes.items():
        require(child.poll() is None, "sampled process has exited: " + role)
        start = time.monotonic_ns()
        value = sampler.sample(child.pid)
        require(all(k in value for k in ("cpu_ns", "rss_kib", "pss_kib", "peak_rss_kib")),
                "missing required process metric")
        values[role] = dict(pid=child.pid, sample_begin_ns=start, sample_end_ns=time.monotonic_ns(),
                            **value, executable=bind_executable(child.pid, binary))
    return dict(sample_begin_ns=began, sample_end_ns=time.monotonic_ns(), processes=values,
                scope="same phase, sequential PID snapshots; not an instantaneous or lifetime PSS peak")


def metrics(surface, before, after, count, rate, p99):
    a, b = before["processes"], after["processes"]
    require(a.keys() == b.keys(), "process role set changed")
    cpu = {}
    for key in a:
        require(a[key]["pid"] == b[key]["pid"], "PID changed inside interval")
        cpu[key] = b[key]["cpu_ns"] - a[key]["cpu_ns"]
        require(cpu[key] >= 0, "negative process CPU delta")
    if surface in ("native", "commands"):
        require(set(cpu) == {"embedded"}, "embedded has a fictitious separate client")
        return dict(commands_per_second=rate, cpu_ns_per_command=cpu["embedded"] / count,
                    p99_us=p99, rss_kib=b["embedded"]["rss_kib"], pss_kib=b["embedded"]["pss_kib"])
    services = ["service"] if surface == "tcp" else ["coordinator", "peer"]
    require(set(cpu) == set(services) | {"client"}, "network process roles are incomplete")
    suffix = "command" if surface == "tcp" else "op"
    result = {"commands_per_second" if surface == "tcp" else "requests_per_second": rate,
              "p99_us": p99}
    for role in services + ["client"]:
        result[f"{role}_cpu_ns_per_{suffix}"] = cpu[role] / count
    result[f"service_cpu_ns_per_{suffix}"] = sum(cpu[x] for x in services) / count
    result[f"total_cpu_ns_per_{suffix}"] = sum(cpu.values()) / count
    for unit in ("rss_kib", "pss_kib"):
        for role in services + ["client"]:
            result[role + "_" + unit] = b[role][unit]
        result["service_" + unit] = sum(b[x][unit] for x in services)
        result["total_" + unit] = sum(b[x][unit] for x in b)
    return result


def comparison(rows, cell, phase, frozen):
    required = frozen["gate_metrics_by_surface"][cell["surface"]]
    pairs, unknown, medians = {}, {}, {}
    indexed = {(r["pair"], r["role"]): r for r in rows}
    require(len(indexed) == len(rows), "duplicate observation identity")
    complete = len(rows) == 12 and set(indexed) == {(p, r) for p in range(6) for r in ("control", "candidate")}
    for metric in required:
        values, misses = [], []
        for pair in range(6):
            a, b = indexed.get((pair, "control")), indexed.get((pair, "candidate"))
            ratio, reason = None, None
            if a is None or b is None:
                reason = "missing_pair_member"
            else:
                x, y = a.get("metrics", {}).get(metric), b.get("metrics", {}).get(metric)
                if any(not isinstance(v, (int, float)) or not math.isfinite(v) or v <= 0 for v in (x, y)):
                    reason = "missing_nonpositive_or_nonfinite_metric"
                else:
                    ratio = y / x
                    if not math.isfinite(ratio):
                        ratio, reason = None, "nonfinite_ratio"
            values.append(ratio)
            if reason:
                misses.append(dict(pair=pair, reason=reason))
        pairs[metric], unknown[metric] = values, misses
        medians[metric] = statistics.median(values) if not misses else None
    functional = complete and all(r.get("valid_observation") is True for r in rows)
    limits = {k: frozen["thresholds_inclusive"]["p99_us" if k == "p99_us" else
                "throughput" if k.endswith("per_second") else
                "cpu_per_command_or_query" if "cpu_ns" in k else
                "rss_kib" if k.endswith("rss_kib") else "pss_kib"] for k in required}
    stable = functional and all(v is not None and limits[k][0] <= v <= limits[k][1] for k, v in medians.items())
    adverse = {k: v for k, v in medians.items() if v is not None and
               (v < limits[k][0] if k.endswith("per_second") else v > limits[k][1])}
    return dict(cell=cell, phase=phase, complete_pairs=complete, valid_observations=functional,
                ratios=pairs, unknown=unknown, medians=medians, inclusive_limits=limits,
                aa_stable=stable if phase == "aa" else None,
                adverse=adverse, conclusion="unresolved" if not functional or any(unknown.values()) else
                "aa_stable" if phase == "aa" and stable else "aa_unstable" if phase == "aa" else
                "valid_adverse" if adverse else "valid_no_declared_adverse", adopt=False)
