#!/usr/bin/env python3
"""Frozen-ref full -> reduced -> full correctness job for an isolated Linux runner.

--plan-only freezes the harness and declaration without spawning any subprocess.
Normal execution builds/links/runs serially, within an 18-minute wall budget.
It is never a performance study and does not reuse the performance build helper.
"""
import argparse
import copy
from datetime import datetime, timezone
import hashlib
import json
import os
from pathlib import Path
import platform
import re
import selectors
import shutil
import signal
import subprocess
import sys
import time
import tomllib
import traceback

sys.dont_write_bytecode = True
HERE = Path(__file__).resolve().parent
RUST_VERSION = "1.100.0"
SCHEMA = "pr158-session-e-capability-study-v1"
ORACLE_SCHEMA = "pr158-session-e-real-capability-handoff-v1"
PROFILE = {
    "name": "dev", "opt_level": 0, "debug": 0, "lto": "off",
    "codegen_units": 128, "jobs": 2, "incremental": False,
    "debug_assertions": True, "overflow_checks": True,
}
CORE_FULL = sorted(("fixed-clock", "json", "key-watch", "persistence",
                    "probabilistic", "search", "timeseries", "vector"))
CORE_REDUCED = sorted(set(CORE_FULL) - {"json", "search"})
SERVICE_REDUCED = sorted(("sentinel", "vector", "timeseries", "probabilistic"))
FEATURE_ARGUMENT = "sentinel,vector,timeseries,probabilistic"
BUDGET_SECONDS = 1080
BUILD_TIMEOUT = 480
LINK_TIMEOUT = 180
PHASE_TIMEOUT = 60
UNION_TIMEOUT = 120
MAX_LINE = 16 * 1024 * 1024
MAX_STDOUT = 64 * 1024 * 1024
MAX_EVENTS = 10000
DOCUMENTS = (b"e:h:z", b"e:h:a", b"e:j:z", b"e:j:a")
ORDINARY = b"e:ordinary"
ORIGINAL = b"ordinary-original"
REDUCED_VALUE = b"ordinary-reduced"
INPUTS = ("capability_study.py", "README-handoff.md", "embedded_handoff_oracle.rs")


def require(condition, message):
    if not condition:
        raise RuntimeError(message)


def now():
    return datetime.now(timezone.utc).isoformat()


def sha(path):
    with Path(path).open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def receipt(path):
    path = Path(path).absolute()
    return {"path": str(path), "sha256": sha(path), "bytes": path.stat().st_size}


def save(path, value):
    Path(path).write_text(json.dumps(value, indent=2, ensure_ascii=False) + "\n")


def progress(stage, **fields):
    print(json.dumps({"at": now(), "stage": stage, **fields}), flush=True)


def elf(path):
    with Path(path).open("rb") as stream:
        require(stream.read(4) == b"\x7fELF", f"Expected ELF: {path}")
    return receipt(path)


def source_identity(path):
    value = 0xcbf29ce484222325
    for byte in Path(path).read_bytes():
        value = ((value ^ byte) * 0x100000001b3) & ((1 << 64) - 1)
    return f"{value:016x}"


def host():
    def read(path):
        try:
            return Path(path).read_text().strip()
        except OSError:
            return None
    return {
        "at": now(), "uname": platform.uname()._asdict(), "python": sys.version,
        "logical_cpus": os.cpu_count(), "affinity": sorted(os.sched_getaffinity(0)),
        "boot_id": read("/proc/sys/kernel/random/boot_id"),
        "meminfo": read("/proc/meminfo"), "cgroup_cpu_max": read("/sys/fs/cgroup/cpu.max"),
        "purpose": "correctness provenance only; no throughput/latency/CPU performance result",
    }


def cargo_records(path, destination):
    """Retain raw -vv output; accept only identified prefixed Cargo directives."""
    records, non_json, invalid_lines = [], [], []
    directive = re.compile(
        r"^\[([A-Za-z0-9_-]+) ([0-9]+\.[0-9]+\.[0-9]+(?:[-+][^\]\s]+)?)\] (cargo(?:::|:).*)$"
    )
    reasons = {"compiler-artifact", "compiler-message", "build-script-executed", "build-finished"}
    for number, line in enumerate(Path(path).read_text().splitlines(), 1):
        if not line.strip():
            continue
        try:
            value = json.loads(line)
        except json.JSONDecodeError as error:
            match = directive.fullmatch(line)
            if match:
                non_json.append({"line": number, "text": line, "package": match[1],
                                 "version": match[2], "directive": match[3],
                                 "classification": "cargo-vv-prefixed-build-script-directive"})
            else:
                invalid_lines.append({"line": number, "text": line, "error": str(error),
                                      "classification": "malformed-json-or-unrecognized-stdout"})
            continue
        if not isinstance(value, dict) or value.get("reason") not in reasons:
            invalid_lines.append({"line": number, "text": line,
                                  "classification": "unrecognized-cargo-json-record"})
        else:
            records.append(value)
    save(destination / "cargo-buildscript-text.json", non_json)
    save(destination / "cargo-invalid-lines.json", invalid_lines)
    with (destination / "cargo-records.jsonl").open("x") as output:
        for record in records:
            output.write(json.dumps(record) + "\n")
    summary = {
        "raw_stdout": receipt(path), "json_records": len(records),
        "recognized_non_json_lines": len(non_json), "invalid_lines": len(invalid_lines),
        "buildscript_text": receipt(destination / "cargo-buildscript-text.json"),
        "invalid_line_receipt": receipt(destination / "cargo-invalid-lines.json"),
        "normalized_records": receipt(destination / "cargo-records.jsonl"),
        "policy": "preserve all raw stdout; only known [crate semver] cargo: or cargo:: text is separated",
    }
    save(destination / "cargo-parse.json", summary)
    require(not invalid_lines, "Cargo stdout contains malformed JSON or unrecognized text; see cargo-invalid-lines.json")
    return records, summary


class Processes:
    """Own only groups created with start_new_session; preserve every raw log."""

    def __init__(self, root, deadline, budget_description="18-minute study"):
        self.root = root
        root.mkdir()
        self.deadline = deadline
        self.budget_description = budget_description
        self.index = 0
        self.active = None

    def remaining(self):
        remaining = self.deadline - time.monotonic()
        require(remaining > 0, f"{self.budget_description} budget exhausted; no automatic retry/resume")
        return remaining

    @staticmethod
    def stop_group(process):
        # Never pkill, killall, or discover unrelated PIDs. This PGID was
        # created by this exact Popen with start_new_session=True.
        for sig, grace in ((signal.SIGTERM, 2), (signal.SIGKILL, 2)):
            try:
                os.killpg(process.pid, sig)
            except ProcessLookupError:
                break
            try:
                process.wait(timeout=grace)
            except subprocess.TimeoutExpired:
                pass
        try:
            process.wait(timeout=2)
        except subprocess.TimeoutExpired:
            raise RuntimeError(f"Owned child PID {process.pid} did not reap after SIGKILL")

    def close(self):
        if self.active is not None:
            self.stop_group(self.active)
            self.active = None

    def run(self, label, argv, cwd, timeout, env=None, overrides=None,
            allow_failure=False, protocol=None, expected_elf=None):
        timeout = min(timeout, self.remaining())
        directory = self.root / f"{self.index:03d}-{label}"
        self.index += 1
        directory.mkdir()
        argv = list(map(str, argv))
        record = {
            "label": label, "argv": argv, "cwd": str(cwd), "started": now(),
            "timeout_seconds": timeout, "environment_overrides": overrides or {},
            "complete": False, "process_group_scope": "this Popen only",
        }
        save(directory / "command.json", record)
        started = time.monotonic()
        progress("command-start", label=label, timeout_seconds=round(timeout, 1))
        process = None
        try:
            with (directory / "stdout").open("wb") as out, (directory / "stderr").open("wb") as err:
                process = subprocess.Popen(
                    argv, cwd=cwd, env=env, stdout=subprocess.PIPE if protocol else out,
                    stderr=err, stdin=subprocess.PIPE if protocol else subprocess.DEVNULL,
                    bufsize=0, start_new_session=True,
                )
                self.active = process
                record["pid"] = record["pgid"] = process.pid
                if expected_elf is not None:
                    # Popen has completed exec before returning. On an early
                    # process failure, continue draining logs before reporting.
                    try:
                        image = Path(f"/proc/{process.pid}/exe")
                        record["observed_process_image"] = {
                            **elf(image), "link": os.readlink(image),
                        }
                        require(record["observed_process_image"]["sha256"] == expected_elf,
                                "Observed process ELF differs from its frozen receipt")
                    except (OSError, RuntimeError) as error:
                        record["image_identity_error"] = str(error)
                end = started + timeout
                if protocol:
                    self._protocol(process, out, protocol, end, label, record)
                else:
                    heartbeat = started + 20
                    while process.poll() is None:
                        require(time.monotonic() < end, f"Command timeout: {label}")
                        if time.monotonic() >= heartbeat:
                            progress("command-running", label=label,
                                     elapsed_seconds=round(time.monotonic() - started, 1))
                            heartbeat = time.monotonic() + 20
                        time.sleep(min(0.2, max(0, end - time.monotonic())))
                record["returncode"] = process.wait(timeout=max(0.01, end - time.monotonic()))
                # Cleanup any remaining descendants of this owned command,
                # even when the direct child has already exited successfully.
                self.stop_group(process)
                self.active = None
                if protocol:
                    record["protocol"] = protocol.finish(process.returncode)
                require("image_identity_error" not in record, record.get("image_identity_error"))
                if process.returncode and not allow_failure:
                    raise RuntimeError(f"{label} exited {process.returncode}; see {directory}")
                record["complete"] = True
        except BaseException as error:
            record["error"] = {"type": type(error).__name__, "message": str(error)}
            if process is not None:
                if self.active is process:
                    try:
                        self.stop_group(process)
                        self.active = None
                    except BaseException as cleanup:
                        record["cleanup_error"] = {"type": type(cleanup).__name__, "message": str(cleanup)}
                record["returncode"] = process.returncode
                if protocol and process.stdout is not None:
                    # Bytes already received before a timeout/protocol error
                    # remain raw evidence, even though they cannot count as a
                    # successful phase. Drain the killed child's remaining pipe.
                    try:
                        trailing = 0
                        with (directory / "stdout").open("ab") as output:
                            while True:
                                data = os.read(process.stdout.fileno(), 65536)
                                if not data:
                                    break
                                output.write(data)
                                trailing += len(data)
                        record["trailing_raw_after_failure_bytes"] = trailing
                    except (OSError, ValueError) as drain:
                        record["trailing_drain_error"] = str(drain)
            raise
        finally:
            if protocol:
                record["protocol_observation"] = {
                    "started": protocol.started, "phase_ack": protocol.ack, "done": protocol.done,
                    "commands": protocol.commands, "events": protocol.sequence,
                    "observed_failures": protocol.failures,
                }
            if process is not None:
                for stream in (process.stdin, process.stdout):
                    if stream is not None:
                        stream.close()
            record["finished"] = now()
            record["elapsed_seconds"] = time.monotonic() - started
            for name in ("stdout", "stderr"):
                path = directory / name
                if path.exists():
                    record[name] = receipt(path)
            save(directory / "result.json", record)
            progress("command-finish", label=label, complete=record["complete"],
                     returncode=record.get("returncode"))
        return directory, record

    def _protocol(self, process, output, protocol, end, label, record):
        pending = bytearray()
        total = 0
        count = 0
        eof = False
        heartbeat = time.monotonic() + 20
        os.set_blocking(process.stdout.fileno(), False)
        with selectors.DefaultSelector() as ready:
            ready.register(process.stdout, selectors.EVENT_READ)
            while not eof or process.poll() is None:
                require(time.monotonic() < end, f"Protocol timeout: {label}")
                if time.monotonic() >= heartbeat:
                    progress("phase-running", label=label, events=count)
                    heartbeat = time.monotonic() + 20
                selected = ready.select(min(0.25, max(0, end - time.monotonic())))
                for key, _ in selected:
                    data = os.read(key.fd, 65536)
                    if not data:
                        ready.unregister(process.stdout)
                        eof = True
                        continue
                    # Preserve original bytes before decoding or validation.
                    output.write(data)
                    output.flush()
                    total += len(data)
                    require(total <= MAX_STDOUT, "Oracle stdout exceeded declared 64 MiB bound")
                    pending.extend(data)
                    while b"\n" in pending:
                        line, _, tail = pending.partition(b"\n")
                        pending = bytearray(tail)
                        require(len(line) <= MAX_LINE, "Oracle JSONL line exceeded 16 MiB")
                        count += 1
                        require(count <= MAX_EVENTS, "Oracle exceeded declared event count")
                        event = json.loads(line.decode("utf-8"))
                        if protocol.event(event, process.pid):
                            # Exactly one write, only after a validated phase_ack.
                            process.stdin.write(b"\n")
                            process.stdin.flush()
                            process.stdin.close()
                            record["barrier_sent_at"] = now()
                    require(len(pending) <= MAX_LINE, "Unterminated oracle line exceeded 16 MiB")
                if eof and process.poll() is None:
                    time.sleep(min(0.05, max(0, end - time.monotonic())))
        require(not pending, "Oracle stdout ended with an incomplete JSONL record")
        record["stdout_bytes"] = total
        record["event_count"] = count

    def text(self, label, argv, cwd, timeout=30, **kwargs):
        directory, result = self.run(label, argv, cwd, timeout, **kwargs)
        return (directory / "stdout").read_text().strip(), result


def metadata_key(key):
    return key == b"\xffFT" or len(key) == 8 and key[:3] in (b"\xffFD", b"\xffFC")


def rows(value):
    require(isinstance(value, list) and value, "Expected a nonempty native row array")
    result = {}
    previous = None
    for item in value:
        require(set(item) == {"key_hex", "value_hex", "no_evict", "expires_at_unix_ns", "search_metadata"},
                "Unexpected native row schema")
        key, data = bytes.fromhex(item["key_hex"]), bytes.fromhex(item["value_hex"])
        require(key.hex() == item["key_hex"] and data.hex() == item["value_hex"],
                "Native hex must use its exact canonical encoding")
        require(previous is None or previous < key, "Native rows must have distinct sorted keys")
        previous = key
        require(type(item["no_evict"]) is bool and type(item["search_metadata"]) is bool,
                "Native metadata flags must be booleans")
        require(item["search_metadata"] == metadata_key(key), "Native metadata namespace marker is wrong")
        expiry = item["expires_at_unix_ns"]
        require(expiry is None or isinstance(expiry, str) and expiry.isdecimal()
                and str(int(expiry)) == expiry, "Absolute expiry must be exact integer nanoseconds")
        result[key] = item
    return result


def load_manifest(path, phase, mode):
    require(path.is_file() and path.stat().st_size <= MAX_LINE, "Missing or oversized phase manifest")
    value = json.loads(path.read_text())
    require(value["schema"] == ORACLE_SCHEMA and value["phase"] == phase and value["mode"] == mode
            and value["shards"] == 4 and value["protocol"] == "RESP2", "Phase manifest identity differs")
    require(type(value["deadline_unix_ms"]) is int and value["deadline_unix_ms"] > 0,
            "Phase manifest lacks an exact positive millisecond deadline")
    rows(value["rows"])
    return value


def expected_reduced(seed):
    expected = copy.deepcopy(seed["rows"])
    by_key = rows(expected)
    by_key[ORDINARY]["value_hex"] = REDUCED_VALUE.hex()
    for key in (DOCUMENTS[0], DOCUMENTS[2]):
        by_key[key]["no_evict"] = True
    return expected


class PhaseProtocol:
    """Independently validate the oracle's barriers, full replies and raw handoff."""

    def __init__(self, phase, mode, directory, source, seed=None, reduced=None):
        self.phase, self.mode, self.directory = phase, mode, directory
        self.source = source
        self.seed, self.reduced = seed, reduced
        self.sequence = 0
        self.started = self.ack = self.done = False
        self.failures = []
        self.commands = 0
        self.snapshots = {}
        self.first_snapshot = None
        self.first_snapshot_commands = None
        self.manifest = None
        self.expiry_checks = 0

    def event(self, event, pid):
        require(isinstance(event, dict) and isinstance(event.get("event"), str), "Malformed oracle event")
        kind = event["event"]
        require(kind in {"started", "check", "command", "native", "snapshot", "checkpoint-start",
                         "checkpoint-complete", "phase_ack", "done", "error", "failed"},
                f"Unknown oracle event: {kind}")
        if kind == "failed":
            self.failures.append(event)
            return False
        require(event.get("phase") == self.phase and event.get("mode") == self.mode
                and event.get("pid") == pid and event.get("sequence") == self.sequence,
                "Oracle event phase/mode/PID/sequence identity differs")
        self.sequence += 1
        require(not self.done, "Oracle emitted an event after done")
        if event.get("verified") is False or kind == "error":
            # Keep draining normal failure output and the final native snapshot.
            self.failures.append(event)
        if kind == "started":
            require(not self.started and self.sequence == 1, "Duplicate or misplaced started event")
            flavor = "reduced" if self.phase == "reduced" else "full"
            require(event.get("flavor") == flavor and event.get("schema") == ORACLE_SCHEMA,
                    "Oracle build flavor/schema differs")
            require(event.get("source_fnv64") == source_identity(self.source),
                    "Running oracle does not embed the frozen source bytes")
            self.started = True
        else:
            require(self.started, "Oracle event arrived before started")
        if kind == "command":
            self.commands += 1
            request = bytes.fromhex(event["request_hex"])
            require(request.startswith(b"*"), "Oracle command receipt lacks a RESP request")
            if "response_hex" in event:
                actual = bytes.fromhex(event["response_hex"])
                expected = bytes.fromhex(event["expected_response_hex"])
                require((actual == expected) == event.get("verified"),
                        "Oracle reply verification flag disagrees with full raw bytes")
            else:
                require(event.get("verified") is False and "io_error" in event,
                        "Oracle omitted its actual reply without recording an I/O error")
            if event.get("label") == "exact-PEXPIRETIME" and event.get("verified") is True:
                self.expiry_checks += 1
                if self.seed:
                    require(bytes.fromhex(event["response_hex"])
                            == f':{self.seed["deadline_unix_ms"]}\r\n'.encode(),
                            "PEXPIRETIME drifted from the seed deadline")
        elif kind == "snapshot":
            label = event["label"]
            require(label not in self.snapshots or label.startswith("after-"),
                    "Unexpected duplicate snapshot label")
            if self.first_snapshot is None:
                self.first_snapshot = label
                self.first_snapshot_commands = self.commands
            # An initially empty seed store is the only empty snapshot.
            if event["rows"]:
                rows(event["rows"])
            else:
                require(self.phase == "seed" and label == "seed-empty-store",
                        "Unexpected empty native snapshot")
            self.snapshots[label] = event["rows"]
        elif kind == "phase_ack":
            require(not self.ack and not self.done and not self.failures,
                    "Duplicate phase_ack or phase_ack after an observed failure")
            require(event.get("verified") is True and event.get("checkpoint_complete") is True,
                    "Phase acknowledged without successful checkpoint verification")
            manifest_path = self.directory / f"{self.phase}.manifest.json"
            require(Path(event["manifest"]).resolve() == manifest_path.resolve(),
                    "Oracle acknowledged a different manifest path")
            self.manifest = load_manifest(manifest_path, self.phase, self.mode)
            require(event.get("deadline_unix_ms") == self.manifest["deadline_unix_ms"],
                    "Acknowledged deadline differs from the persisted manifest")
            self.validate_handoff()
            self.ack = True
            return True
        elif kind == "done":
            require(self.ack and not self.done and event.get("verified") is True
                    and event.get("store_closed") is True, "Invalid normal-shutdown acknowledgement")
            self.done = True
        return False

    def validate_handoff(self):
        observed = rows(self.manifest["rows"])
        deadline = self.manifest["deadline_unix_ms"]
        require(self.first_snapshot_commands == 0, "A query/command preceded the first raw reopen snapshot")
        if self.phase == "seed":
            require(self.first_snapshot == "seed-empty-store"
                    and self.snapshots[self.first_snapshot] == [], "Seed did not start from empty storage")
            require(self.snapshots.get("seed-raw-before-first-query") == self.manifest["rows"],
                    "First-query materialization or checkpoint changed seed native state")
            require(b"\xffFT" in observed
                    and any(key[:3] == b"\xffFD" for key in observed)
                    and any(key[:3] == b"\xffFC" for key in observed),
                    "Seed lacks real catalog/document/counter metadata")
            for key in DOCUMENTS:
                item = observed[key]
                require(item["expires_at_unix_ns"] == str(deadline * 1_000_000)
                        and item["no_evict"] == (key == DOCUMENTS[1]),
                        "Seed native document metadata differs from the declared fixture")
            require(observed[ORDINARY]["value_hex"] == ORIGINAL.hex()
                    and observed[ORDINARY]["expires_at_unix_ns"] is None
                    and observed[ORDINARY]["no_evict"] is False, "Seed ordinary row differs")
        else:
            require(deadline == self.seed["deadline_unix_ms"], "Cross-process absolute deadline changed")
            expected = expected_reduced(self.seed)
            if self.phase == "reduced":
                require(self.first_snapshot == "reduced-raw-first-on-reopen"
                        and self.snapshots[self.first_snapshot] == self.seed["rows"],
                        "Full-to-reduced raw state differs before queries")
                require(self.manifest["rows"] == expected, "Reduced changed bytes outside declared edits")
            else:
                require(self.reduced["rows"] == expected, "Reduced manifest is not the independently predicted state")
                require(self.first_snapshot == "full-raw-first-on-reopen"
                        and self.snapshots[self.first_snapshot] == expected,
                        "Reduced-to-full raw state differs before queries")
                require(self.snapshots.get("full-state-after-restored-queries") == expected,
                        "Queries repaired or changed native persisted state")
                before = rows(expected)
                require(observed.keys() == before.keys(), "Indexed updates changed the physical key set")
                for key in DOCUMENTS:
                    require(observed[key]["no_evict"] == before[key]["no_evict"]
                            and observed[key]["expires_at_unix_ns"] == before[key]["expires_at_unix_ns"],
                            "Indexed updates changed exact native metadata")
                for key in (DOCUMENTS[0], DOCUMENTS[2]):
                    require(observed[key]["value_hex"] != before[key]["value_hex"],
                            "Expected real document update did not change native bytes")
                for key in (DOCUMENTS[1], DOCUMENTS[3], ORDINARY):
                    require(observed[key] == before[key], "Untouched document/ordinary row changed")
        require(self.expiry_checks >= 4, "Phase did not verify all four absolute deadlines")

    def finish(self, returncode):
        require(returncode == 0 and self.started and self.ack and self.done and not self.failures,
                f"{self.phase}/{self.mode} failed or lacks complete phase_ack/done/exit0 protocol")
        # Detect manifest mutation after ack, including the shutdown interval.
        require(load_manifest(self.directory / f"{self.phase}.manifest.json", self.phase, self.mode)
                == self.manifest, "Phase manifest changed after acknowledgement")
        return {
            "passed": True, "phase_ack": True, "done": True, "returncode": returncode,
            "commands": self.commands, "events": self.sequence, "expiry_checks": self.expiry_checks,
            "first_snapshot": self.first_snapshot,
            "manifest": receipt(self.directory / f"{self.phase}.manifest.json"),
            "deadline_unix_ms": self.manifest["deadline_unix_ms"],
            "native_rows": len(self.manifest["rows"]),
            "failure_policy": "no tolerance, retry, repair or discarded failures",
        }


def copy_frozen(source, destination):
    source, destination = Path(source), Path(destination)
    before = sha(source)
    with source.open("rb") as incoming, destination.open("xb") as outgoing:
        shutil.copyfileobj(incoming, outgoing, 4 * 1024 * 1024)
    require(before == sha(source) == sha(destination), f"Source changed while copying: {source}")
    destination.chmod(0o444)
    return {"origin": str(source.resolve()), **receipt(destination)}


def freeze_harness(output, oracles):
    destination = output / "harness"
    destination.mkdir()
    files = {name: copy_frozen(HERE / name, destination / name) for name in INPUTS}
    for item in oracles:
        files[item["filename"]] = copy_frozen(item["source"], destination / item["filename"])
    save(output / "harness-manifest.json", files)
    return destination


class Study:
    def __init__(self, args, harness, declaration, *, build_profile=None,
                 capture_server=False, driver_specifications=None,
                 build_timeout=BUILD_TIMEOUT, link_timeout=LINK_TIMEOUT,
                 budget_description="18-minute study"):
        self.args, self.output, self.harness = args, args.output, harness
        # Defaults retain the handoff job's O0 correctness-only contract. A
        # separate caller may request a release closure and ordinary drivers;
        # both use this same Cargo selection and dependency-freezing path.
        self.profile = copy.deepcopy(PROFILE if build_profile is None else build_profile)
        require(set(self.profile) == set(PROFILE), "Unexpected closure profile fields")
        require(self.profile["name"] in ("dev", "release"), "Unsupported Cargo profile")
        require(self.profile["opt_level"] in (0, 3) and self.profile["debug"] == 0
                and self.profile["lto"] == "off" and self.profile["codegen_units"] == 128
                and self.profile["jobs"] == 2 and self.profile["incremental"] is False
                and isinstance(self.profile["debug_assertions"], bool)
                and isinstance(self.profile["overflow_checks"], bool), "Unsupported closure codegen profile")
        self.profile_directory = "debug" if self.profile["name"] == "dev" else "release"
        self.capture_server = capture_server
        self.driver_specifications = copy.deepcopy(driver_specifications)
        self.build_timeout, self.link_timeout = build_timeout, link_timeout
        self.processes = Processes(args.output / "commands", args.deadline, budget_description)
        self.worktree = self.output / "worktrees" / "source"
        self.target = self.output / "private-target"
        for name in ("worktrees", "private-target", "builds", "dependency-cas", "handoff"):
            (self.output / name).mkdir()
        self.report = {
            "schema": SCHEMA, "started": now(), "status": "running", "requested_ref": args.ref,
            "correctness_only": build_profile is None, "performance_result": False, "host_start": host(),
            "declaration": receipt(declaration), "builds": {}, "phases": [], "failures": [],
        }
        self.cargo = self.rustc = self.target_triple = None
        self.env = self.overrides = None
        self.initial_source = None
        self.executables = {}
        self.test_binaries = {}
        self.checkpoint()

    def checkpoint(self):
        save(self.output / "result.json", self.report)

    def toolchain(self):
        def resolve(supplied, name):
            found = shutil.which(supplied) if os.sep not in supplied else supplied
            require(found, f"Tool not found: {supplied}")
            path = Path(found).resolve()
            sibling = path.with_name("rustup")
            shim = (path if path.name == "rustup" else
                    sibling if sibling.is_file() and path.samefile(sibling) else None)
            if shim is not None:
                result, _ = self.processes.text(f"resolve-{name}-shim",
                    [shim, "which", "--toolchain", RUST_VERSION, name], self.args.repo)
                path = Path(result).resolve()
            require(path.is_file() and os.access(path, os.X_OK), f"Tool is not executable: {path}")
            return path
        self.cargo = resolve(self.args.cargo, "cargo")
        self.rustc = resolve(self.args.rustc, "rustc")
        version_env = {**os.environ, "RUSTUP_TOOLCHAIN": RUST_VERSION}
        rustc, _ = self.processes.text("rustc-version", [self.rustc, "-Vv"], self.args.repo, env=version_env)
        cargo, _ = self.processes.text("cargo-version", [self.cargo, "-V"], self.args.repo, env=version_env)
        require(f"release: {RUST_VERSION}" in rustc.splitlines(), "Exactly rustc 1.100.0 is required")
        require(cargo.startswith(f"cargo {RUST_VERSION} "), "Exactly Cargo 1.100.0 is required")
        targets = [line.removeprefix("host: ") for line in rustc.splitlines() if line.startswith("host: ")]
        require(len(targets) == 1 and targets[0].endswith("-unknown-linux-gnu"),
                "This fixed closure job requires a native Linux GNU Rust target")
        self.target_triple = targets[0]
        self.report["toolchain"] = {
            "rustc_version": rustc, "cargo_version": cargo, "host_and_explicit_target": targets[0],
            "rustc_executable": receipt(self.rustc), "cargo_executable": receipt(self.cargo),
        }
        self.env = os.environ.copy()
        cleared = []
        exact = {
            "RUSTFLAGS", "CARGO_ENCODED_RUSTFLAGS", "RUSTC_WRAPPER", "RUSTC_WORKSPACE_WRAPPER",
            "RUSTC_BOOTSTRAP", "CARGO_BUILD_TARGET", "CARGO_BUILD_RUSTFLAGS",
            "CARGO_BUILD_RUSTC", "CARGO_BUILD_RUSTC_WRAPPER", "CARGO_BUILD_RUSTC_WORKSPACE_WRAPPER",
        }
        for key in list(self.env):
            if key.startswith(("CARGO_PROFILE_", "CARGO_TARGET_")) or key in exact:
                cleared.append(key)
                self.env.pop(key)
        profile_prefix = "CARGO_PROFILE_" + self.profile["name"].upper()
        self.overrides = {
            "RUSTC": str(self.rustc), "RUSTUP_TOOLCHAIN": RUST_VERSION,
            "CARGO_ENCODED_RUSTFLAGS": "", "CARGO_TARGET_DIR": str(self.target),
            "CARGO_BUILD_JOBS": "2", "CARGO_INCREMENTAL": "0",
            profile_prefix + "_OPT_LEVEL": str(self.profile["opt_level"]),
            profile_prefix + "_DEBUG": str(self.profile["debug"]),
            profile_prefix + "_LTO": self.profile["lto"],
            profile_prefix + "_CODEGEN_UNITS": str(self.profile["codegen_units"]),
            profile_prefix + "_DEBUG_ASSERTIONS": str(self.profile["debug_assertions"]).lower(),
            profile_prefix + "_OVERFLOW_CHECKS": str(self.profile["overflow_checks"]).lower(),
            profile_prefix + "_BUILD_OVERRIDE_OPT_LEVEL": "0",
            profile_prefix + "_BUILD_OVERRIDE_DEBUG": "0",
            profile_prefix + "_BUILD_OVERRIDE_CODEGEN_UNITS": "128",
        }
        self.env.update(self.overrides)
        self.report["build_environment"] = {
            "overrides": self.overrides, "cleared_variable_names": sorted(cleared),
            "profile": self.profile,
            "scope": ("correctness only; O0 and enabled checks are not a performance profile"
                      if self.profile == PROFILE else "explicit caller-declared closure profile; not the handoff default"),
        }
        self.checkpoint()

    def prepare_source(self):
        _, found = self.processes.run(
            "find-exact-source", ["git", "cat-file", "-e", self.args.ref + "^{commit}"],
            self.args.repo, 30, allow_failure=True,
        )
        if found["returncode"]:
            self.processes.run(
                "fetch-exact-source",
                ["git", "fetch", "--no-tags", "--no-write-fetch-head", "origin", self.args.ref],
                self.args.repo, 120,
            )
        kind, _ = self.processes.text("source-object-kind",
            ["git", "cat-file", "-t", self.args.ref], self.args.repo)
        require(kind == "commit", "--ref must identify a commit object, not a tag object")
        self.processes.run(
            "create-owned-detached-worktree",
            ["git", "worktree", "add", "--detach", self.worktree, self.args.ref],
            self.args.repo, 120,
        )
        head, _ = self.processes.text("source-head", ["git", "rev-parse", "HEAD"], self.worktree)
        tree, _ = self.processes.text("source-tree", ["git", "rev-parse", "HEAD^{tree}"], self.worktree)
        require(head == self.args.ref, "Detached worktree HEAD differs from the exact requested SHA")
        self.report["source"] = {
            "head": head, "tree": tree, "path": str(self.worktree),
            "one_absolute_path_for_all_flavors": True, "detached": True,
        }
        self.initial_source = self.source("initial")
        save(self.output / "source-initial.json", self.initial_source)
        self.report["source_manifest"] = receipt(self.output / "source-initial.json")
        self.checkpoint()

    def source(self, label):
        head, _ = self.processes.text(f"head-{label}", ["git", "rev-parse", "HEAD"], self.worktree)
        require(head == self.args.ref, "Source SHA changed")
        status, _ = self.processes.text(f"status-{label}",
            ["git", "status", "--porcelain=v1", "--untracked-files=all"], self.worktree)
        require(not status, "Owned detached worktree became dirty; never reset or clean it")
        listing, _ = self.processes.run(f"source-files-{label}", ["git", "ls-files", "-z"],
                                       self.worktree, 30)
        files = {}
        for raw in (listing / "stdout").read_bytes().split(b"\0"):
            if not raw:
                continue
            self.processes.remaining()
            name = os.fsdecode(raw)
            path = self.worktree / name
            require(path.is_file() and not path.is_symlink(), f"Non-regular tracked source: {name}")
            files[name] = {"sha256": sha(path), "bytes": path.stat().st_size}
        if self.initial_source is not None:
            require(files == self.initial_source["tracked_files"], "Tracked source bytes changed")
        return {"head": head, "tracked_files": files, "clean": True, "at": now()}

    def freeze_dependency(self, source, destination):
        source = Path(source)
        require(source.is_file(), f"Missing Cargo dependency artifact: {source}")
        digest = sha(source)
        blob = self.output / "dependency-cas" / digest / source.name
        blob.parent.mkdir(exist_ok=True)
        if not blob.exists():
            copy_frozen(source, blob)
        require(sha(blob) == digest == sha(source), "Dependency changed during its frozen copy")
        destination.parent.mkdir(parents=True, exist_ok=True)
        if destination.exists():
            require(sha(destination) == digest, f"Conflicting frozen dependency basename: {destination}")
        else:
            os.link(blob, destination)
        require((source.stat().st_dev, source.stat().st_ino)
                != (destination.stat().st_dev, destination.stat().st_ino),
                "Frozen dependency shares a mutable target inode")
        return {"origin": str(source), "frozen": receipt(destination), "cas": str(blob)}

    def target_artifact(self, artifacts, name):
        target_root = self.target / self.target_triple / self.profile_directory
        matches = []
        for item in artifacts:
            libraries = [Path(path) for path in item["filenames"] if path.endswith(".rlib")]
            if item["target"]["name"] == name and libraries and all(
                    path.is_relative_to(target_root) for path in libraries):
                matches.append(item)
        require(len(matches) == 1, f"Expected one target (not host) {name} rlib, found {len(matches)}")
        item = matches[0]
        self.check_artifact_profile(item, name)
        return item

    def check_artifact_profile(self, item, name):
        profile = item["profile"]
        require(profile["opt_level"] == str(self.profile["opt_level"])
                and profile["debuginfo"] == self.profile["debug"]
                and profile["debug_assertions"] is self.profile["debug_assertions"]
                and profile["overflow_checks"] is self.profile["overflow_checks"]
                and profile["test"] is False, f"Unexpected target artifact profile: {name}: {profile}")

    def service_default_features(self):
        value = tomllib.loads((self.worktree / "crates/nazo-state-server/Cargo.toml").read_text())
        features = value["features"]
        pending, selected = ["default"], set()
        while pending:
            feature = pending.pop()
            if feature in selected:
                continue
            require(feature in features, f"Unknown local service feature in default closure: {feature}")
            selected.add(feature)
            pending.extend(child for child in features[feature] if child in features)
        return sorted(selected)

    def build(self, flavor):
        require(flavor in ("full", "reduced", "union"), "Unknown closure flavor")
        self.processes.remaining()
        directory = self.output / "builds" / flavor
        directory.mkdir()
        before = self.source(f"{flavor}-before")
        save(directory / "source-before.json", before)
        manifest = {
            "flavor": flavor, "ref": self.args.ref, "complete": False, "profile": self.profile,
            "worktree": str(self.worktree), "source_before": receipt(directory / "source-before.json"),
            "started": now(),
        }
        save(directory / "manifest.json", manifest)
        command = [
            self.cargo, "build", "--locked", "--jobs", "2", "-vv",
            "--message-format=json-render-diagnostics", "--target", self.target_triple,
            "-p", "nazo-state-server", "--lib",
        ]
        if self.profile["name"] == "release":
            command.append("--release")
        if self.capture_server:
            command += ["--bin", "nazo-state-server"]
        if flavor != "full":
            features = FEATURE_ARGUMENT
            if flavor == "union":
                features = "nazo-state/search," + features
            command += ["--no-default-features", "--features", features]
        cargo_log, _ = self.processes.run(f"cargo-{flavor}", command, self.worktree, self.build_timeout,
                                        env=self.env, overrides=self.overrides)
        copy_frozen(cargo_log / "stdout", directory / "cargo.jsonl")
        copy_frozen(cargo_log / "stderr", directory / "cargo.stderr")
        records, parsing = cargo_records(directory / "cargo.jsonl", directory)
        finished = [item for item in records if item.get("reason") == "build-finished"]
        require(len(finished) == 1 and finished[0].get("success") is True,
                "Cargo did not report exactly one successful build-finished")
        artifacts = [item for item in records if item.get("reason") == "compiler-artifact"]
        chosen = {name: self.target_artifact(artifacts, name)
                  for name in ("nazo_state", "nazo_state_server", "serde_json")}
        core_features = sorted(chosen["nazo_state"]["features"])
        service_features = sorted(chosen["nazo_state_server"]["features"])
        expected_core = CORE_REDUCED if flavor == "reduced" else CORE_FULL
        expected_service = self.service_default_features() if flavor == "full" else SERVICE_REDUCED
        require(core_features == expected_core,
                f"{flavor} actual core features {core_features} != required {expected_core}")
        require(service_features == expected_service,
                f"{flavor} service features {service_features} != declared {expected_service}")
        if flavor == "full":
            require({"default", "json", "search"} <= set(service_features),
                    "Full service defaults must explicitly enable json and search")
        else:
            require(not ({"json", "search"} & set(service_features)),
                    "Reduced service accidentally enables JSON/Search")
        if self.capture_server:
            servers = [item for item in artifacts
                       if item["target"]["name"] == "nazo-state-server" and item.get("executable")]
            require(len(servers) == 1, "Expected one exact server executable")
            server = servers[0]
            self.check_artifact_profile(server, "nazo-state-server")
            require(sorted(server["features"]) == service_features,
                    "Server binary and selected service library have different features")
            origin = Path(server["executable"])
            require(origin.is_relative_to(self.target / self.target_triple / self.profile_directory),
                    "Server executable is not the selected explicit target profile")
            copy_frozen(origin, directory / "server")
            (directory / "server").chmod(0o555)
            manifest["server"] = {**elf(directory / "server"), "cargo_artifact": server}
            self.executables[f"{flavor}:server"] = manifest["server"]
        dependencies = directory / "deps"
        for domain in ("target", "host"):
            (dependencies / domain).mkdir(parents=True)
        frozen = {}
        for source in sorted({Path(path) for item in artifacts for path in item["filenames"]
                              if Path(path).suffix in (".rlib", ".rmeta", ".so", ".dylib", ".dll", ".a")}):
            self.processes.remaining()
            require(source.is_relative_to(self.target), "Cargo artifact escaped the owned target directory")
            domain = "target" if source.is_relative_to(self.target / self.target_triple) else "host"
            frozen[str(source)] = self.freeze_dependency(source, dependencies / domain / source.name)
        # Most of this pure-Rust graph has no native link-search output. Retain
        # any explicit generated link directory, rather than silently linking
        # back into a mutable target after freezing the rlibs.
        native_search = []
        scripts = [item for item in records if item.get("reason") == "build-script-executed"]
        for index, specification in enumerate(sorted({path for item in scripts
                                                     for path in item.get("linked_paths", [])})):
            kind, separator, raw = specification.partition("=")
            if not separator:
                kind, raw = "all", specification
            require(kind in ("all", "native", "dependency", "crate"), "Unsupported linked path kind")
            source = Path(raw).resolve()
            require(source.is_dir() and source.is_relative_to(self.target),
                    f"Build script linked outside its owned generated outputs: {specification}")
            destination = directory / "native-link" / str(index)
            destination.mkdir(parents=True)
            for path in sorted(source.rglob("*")):
                if path.is_file():
                    require(not path.is_symlink(), "Generated native link directory contains a symlink")
                    frozen[str(path)] = self.freeze_dependency(path, destination / path.relative_to(source))
            native_search.append({"kind": kind, "origin": str(source), "frozen": str(destination)})
        libraries = {}
        for name, item in chosen.items():
            paths = [path for path in item["filenames"] if path.endswith(".rlib")]
            require(len(paths) == 1, f"Ambiguous target library: {name}")
            libraries[name] = frozen[paths[0]]["frozen"]
        manifest.update(
            cargo_json=receipt(directory / "cargo.jsonl"), cargo_stderr=receipt(directory / "cargo.stderr"),
            cargo_stdout_parsing=parsing,
            core_features=core_features, service_features=service_features,
            target_serde_json_features=chosen["serde_json"]["features"], chosen_target_artifacts=chosen,
            artifacts=artifacts, build_script_outputs=scripts, frozen_dependencies=frozen,
            libraries=libraries, native_link_search=native_search,
            host_target_selection="explicit --target; select rlibs only from target-triple/" + self.profile_directory,
        )
        save(directory / "manifest.json", manifest)
        base_link = [
            self.rustc, "--edition=2024", "--target", self.target_triple,
            "-C", f'opt-level={self.profile["opt_level"]}', "-C", f'debuginfo={self.profile["debug"]}',
            "-C", f'lto={self.profile["lto"]}', "-C", f'codegen-units={self.profile["codegen_units"]}',
            "-C", "debug-assertions=" + ("yes" if self.profile["debug_assertions"] else "no"),
            "-C", "overflow-checks=" + ("yes" if self.profile["overflow_checks"] else "no"),
            *(["--cfg", f"handoff_{flavor}"] if self.driver_specifications is None else []),
            "-L", f"dependency={dependencies / 'target'}",
            "-L", f"dependency={dependencies / 'host'}",
        ]
        for item in native_search:
            base_link += ["-L", f'{item["kind"]}={item["frozen"]}']
        for name, item in libraries.items():
            require(sha(item["path"]) == item["sha256"], "Frozen extern library changed before link")
        specifications = []
        if flavor != "union":
            specifications.append({"id": "handoff", "filename": "embedded_handoff_oracle.rs",
                                   "test": False})
        specifications += [{**item, "test": True} for item in self.args.oracles if flavor in item["flavors"]]
        if self.driver_specifications is not None:
            specifications = self.driver_specifications
        require(len({item["id"] for item in specifications}) == len(specifications), "Duplicate linked driver id")
        manifest["executables"] = {}
        for specification in specifications:
            oracle_id = specification["id"]
            source = self.harness / specification["filename"]
            suffix = "oracle" if self.driver_specifications is None else "driver"
            binary = directory / f"{oracle_id}-{suffix}"
            link = [*base_link]
            for name in specification.get("crates", libraries):
                require(name in libraries, f"Unknown frozen driver dependency: {name}")
                link += ["--extern", f'{name}={libraries[name]["path"]}']
            link += ["--crate-name", oracle_id.replace("-", "_")]
            if specification["test"]:
                link += ["--test"]
                for feature in service_features:
                    link += ["--cfg", f'feature="{feature}"']
                for feature in core_features:
                    link += ["--cfg", f'core_feature="{feature}"']
            link += [source, "-o", binary]
            self.processes.run(f"link-{flavor}-{oracle_id}", link, self.worktree, self.link_timeout,
                               env=self.env, overrides=self.overrides)
            binary.chmod(0o555)
            image = {**elf(binary), "source": receipt(source), "link_argv": list(map(str, link)),
                     "flavor": flavor, "oracle_id": oracle_id, "test_harness": specification["test"]}
            manifest["executables"][oracle_id] = image
            self.executables[f"{flavor}:{oracle_id}"] = image
            if specification["test"]:
                self.test_binaries[(oracle_id, flavor)] = image
        after = self.source(f"{flavor}-after")
        save(directory / "source-after.json", after)
        manifest.update(complete=True, source_after=receipt(directory / "source-after.json"),
                        sources_unchanged=True, finished=now())
        save(directory / "manifest.json", manifest)
        self.report["builds"][flavor] = receipt(directory / "manifest.json")
        self.checkpoint()
        return manifest

    def handoff(self, mode):
        directory = self.output / "handoff" / mode
        directory.mkdir()
        store, evidence = directory / "store", directory / "evidence"
        seed = reduced = None
        for ordinal, phase in enumerate(("seed", "reduced", "verify")):
            flavor = "reduced" if phase == "reduced" else "full"
            item = self.executables[f"{flavor}:handoff"]
            require(sha(item["path"]) == item["sha256"], "Frozen handoff executable changed")
            protocol = PhaseProtocol(phase, mode, evidence, self.harness / "embedded_handoff_oracle.rs",
                                     seed=seed, reduced=reduced)
            stage = {
                "mode": mode, "phase": phase, "flavor": flavor, "started": now(), "complete": False,
                "executable": item, "store": str(store), "evidence": str(evidence),
            }
            self.report["phases"].append(stage)
            self.checkpoint()
            try:
                log, record = self.processes.run(
                    f"handoff-{mode}-{phase}", [item["path"], phase, mode, store, evidence],
                    self.output, PHASE_TIMEOUT, env=self.env, overrides=self.overrides,
                    protocol=protocol, expected_elf=item["sha256"],
                )
                stage.update(complete=True, passed=True, result=receipt(log / "result.json"),
                             protocol=record["protocol"], finished=now())
                if phase == "seed":
                    seed = protocol.manifest
                elif phase == "reduced":
                    reduced = protocol.manifest
            except Exception as error:
                if isinstance(error, InterruptedError) or time.monotonic() >= self.args.deadline:
                    raise
                stage.update(passed=False, finished=now(),
                             error={"type": type(error).__name__, "message": str(error)})
                self.report["failures"].append({"mode": mode, "phase": phase, "error": str(error)})
                for skipped in ("seed", "reduced", "verify")[ordinal + 1:]:
                    self.report["phases"].append({
                        "mode": mode, "phase": skipped, "skipped": True,
                        "reason": f"predecessor {phase} failed; do not continue a damaged handoff chain",
                    })
                self.checkpoint()
                return False
            self.checkpoint()
        return True

    def shared_oracle(self, specification, flavor):
        oracle_id = specification["id"]
        item = self.test_binaries[(oracle_id, flavor)]
        binary = Path(item["path"])
        require(sha(binary) == item["sha256"], "Frozen shared oracle ELF changed")
        directory = self.output / "shared-oracles" / oracle_id / flavor
        directory.mkdir(parents=True)
        (directory / "data").mkdir()
        temporary = self.output / "owned-test-dirs" / oracle_id / flavor
        temporary.mkdir(parents=True)
        overrides = {**self.overrides, "TMPDIR": str(temporary),
                     "NAZO_CAPABILITY_OUTPUT": str(directory / "data")}
        environment = {**self.env, **overrides}
        stage = {
            "oracle_id": oracle_id, "flavor": flavor, "started": now(), "complete": False,
            "source": item["source"], "executable": item, "counterexample_candidate": False,
            "scope": "common public test source; no expected-failure masking",
        }
        self.report.setdefault("shared_oracles", []).append(stage)
        self.checkpoint()
        try:
            listing, listed = self.processes.run(
                f"{oracle_id}-{flavor}-list", [binary, "--list", "--format", "terse", "--color", "never"], directory, 30,
                env=environment, overrides=overrides, allow_failure=True,
            )
            stage["listing"] = receipt(listing / "result.json")
            tests = [line.removesuffix(": test") for line in (listing / "stdout").read_text().splitlines()
                     if line.endswith(": test")]
            require(listed["returncode"] == 0 and tests and len(tests) == len(set(tests)),
                    "Shared oracle listing failed, contained zero tests or duplicate names")
            stage["tests"] = tests
            require(sha(binary) == item["sha256"], "Shared oracle ELF changed after discovery")
            log, result = self.processes.run(
                f"{oracle_id}-{flavor}-run", [binary, "--nocapture", "--test-threads=1", "--color", "never"],
                directory, UNION_TIMEOUT, env=environment, overrides=overrides, allow_failure=True,
            )
            stage.update(result=receipt(log / "result.json"), returncode=result["returncode"])
            require(sha(binary) == item["sha256"], "Shared oracle ELF changed after execution")
            stdout = (log / "stdout").read_text()
            stderr = (log / "stderr").read_text()
            summaries = re.findall(
                r"test result: (ok|FAILED)\. (\d+) passed; (\d+) failed; (\d+) ignored; (\d+) measured; (\d+) filtered out",
                stdout,
            )
            complete = False
            passed = False
            counterexample = False
            if len(summaries) == 1:
                outcome, *counts = summaries[0]
                succeeded, failed, ignored, measured, filtered = map(int, counts)
                complete = (succeeded + failed == len(tests)
                            and ignored == measured == filtered == 0)
                passed = complete and outcome == "ok" and failed == 0 and result["returncode"] == 0
                counterexample = (complete and outcome == "FAILED" and failed > 0
                                  and result["returncode"] == 101 and "panicked at" in stdout + stderr)
            stage.update(
                complete=complete, passed=passed, counterexample_candidate=counterexample,
                libtest_summaries=summaries, finished=now(),
                classification=("passed" if passed else
                                "observed_test_assertion_or_panic" if counterexample else
                                "process_or_oracle_failure_not_counterexample"),
                attribution="Inspect the unchanged common test source, exact refs and original panic; no automatic product-regression verdict",
            )
            if not passed:
                self.report["failures"].append({"oracle_id": oracle_id, "flavor": flavor,
                                                "classification": stage["classification"],
                                                "counterexample_candidate": counterexample})
        except Exception as error:
            if isinstance(error, InterruptedError) or time.monotonic() >= self.args.deadline:
                raise
            stage.update(passed=False, complete=False, finished=now(),
                         classification="incomplete_or_invalid_oracle_not_counterexample",
                         error={"type": type(error).__name__, "message": str(error)})
            self.report["failures"].append({"oracle_id": oracle_id, "flavor": flavor,
                                            "classification": stage["classification"], "error": str(error)})
        self.checkpoint()

    def execute(self):
        self.toolchain()
        self.prepare_source()
        self.build("full")
        self.build("reduced")
        if any("union" in item["flavors"] for item in self.args.oracles):
            self.build("union")
        # All shared tests execute before handoff, one source/closure per run.
        # An assertion/panic is retained without suppressing the other oracle.
        for item in self.args.oracles:
            for flavor in item["flavors"]:
                self.shared_oracle(item, flavor)
        # Two independent small chains, not a Cartesian feature/protocol matrix.
        # A failed mode is retained; the other fresh mode still runs if budget remains.
        self.handoff("write")
        self.handoff("sync")
        for item in self.executables.values():
            require(sha(item["path"]) == item["sha256"], "A frozen executable changed after execution")
        final_source = self.source("final")
        save(self.output / "source-final.json", final_source)
        self.report["source_final"] = receipt(self.output / "source-final.json")
        self.report["status"] = "passed" if not self.report["failures"] else "failed_correctness"
        self.report["passed"] = not self.report["failures"]
        self.checkpoint()
        return self.report["passed"]


def declaration(args):
    return {
        "schema": SCHEMA, "declared_at": now(), "correctness_only": True,
        "performance_result": False, "requested_ref": args.ref,
        "source_selection": "one exact 40-hex commit, never a moving branch/tag; resolved only on execution",
        "repo": str(args.repo), "source_worktree": str(args.output / "worktrees" / "source"),
        "one_source_path_for_all_builds": True, "profile": PROFILE,
        "toolchain": {"rust_version": RUST_VERSION, "cargo_requested": args.cargo,
                      "rustc_requested": args.rustc,
                      "target": "explicit native Linux GNU triple from validated rustc -Vv"},
        "builds": {
            "full": {"cargo_features": "service defaults",
                     "core_features_exact": CORE_FULL, "service_features": "committed default closure"},
            "reduced": {"cargo_features": "--no-default-features --features " + FEATURE_ARGUMENT,
                        "core_features_exact": CORE_REDUCED, "service_features_exact": SERVICE_REDUCED},
            **({"union": {
                "cargo_features": "--no-default-features --features nazo-state/search," + FEATURE_ARGUMENT,
                "core_features_exact": CORE_FULL, "service_features_exact": SERVICE_REDUCED,
            }} if any("union" in item["flavors"] for item in args.oracles) else {}),
        },
        "build_target": "nazo-state-server library; execute linked embedded/native oracles, no service listener",
        "dependency_identity": "Cargo JSON target-triple path disambiguation; copied CAS rlibs/proc-macros/native link dirs before linking",
        "handoff_order": [{"mode": mode, "phase": phase, "flavor": "reduced" if phase == "reduced" else "full"}
                          for mode in ("write", "sync") for phase in ("seed", "reduced", "verify")],
        "protocol": "phase_ack -> one stdin newline -> done(store_closed) -> process exit 0 -> next opener",
        "fixture": {"hash_documents": 2, "json_documents": 2, "indexes": 2, "ordinary_strings": 1,
                    "shards": 4, "resp": 2, "deadline": "seed wall now + 48 hours, exact UNIX milliseconds"},
        "native_scope": "all physical bytes, real FT/FD/FC, no_evict and exact absolute expiry before queries on reopen",
        "failure_policy": "all raw logs/rows retained; no retries, tolerance, repair, trimming or deletion",
        "failed_mode": "stop that dependent chain; try the other fresh mode if the fixed wall budget remains",
        "durability_scope": "normal checkpoint and clean-process handoff; no crash/SIGKILL/power-loss guarantee",
        "shared_oracles": [{
            "id": item["id"], "input": receipt(item["source"]), "frozen_filename": item["filename"],
            "flavors": item["flavors"], "self_contained_rust_test": True,
            "cfg": "handoff_reduced or handoff_union; feature=actual service features; core_feature=actual core features",
        } for item in args.oracles],
        "shared_oracle_execution": {
            "order": "before handoff, source order then reduced/union order; discovery then all tests serially",
            "failure": "retain assertion/panic and continue other common tests; final status still fails",
            "counterexample": "only complete libtest FAILED+101+actual panic is a candidate for manual attribution",
            "invalid": "build/link/timeout/zero/ignored/filtered/incomplete outputs never establish a counterexample",
            "data_environment": "TMPDIR=output/owned-test-dirs/<oracle>/<flavor>; NAZO_CAPABILITY_OUTPUT per run",
        },
        "budgets_seconds": {"whole_job": BUDGET_SECONDS, "one_build": BUILD_TIMEOUT,
                            "one_link": LINK_TIMEOUT, "one_handoff_phase": PHASE_TIMEOUT,
                            "union_tests": UNION_TIMEOUT},
        "workflow": "20-minute correctness job; always upload output even on failure; never add to perf results",
        "cleanup": "only child process groups started by this script; keep all files and the owned detached worktree",
        "artifact_upload": {
            "include": ["root JSON receipts", "harness", "commands", "builds/*/manifest.json",
                        "builds/*/cargo*", "builds/*/source-*.json",
                        "handoff", "shared-oracles", "owned-test-dirs"],
            "exclude": ["private-target", "dependency-cas", "builds/*/deps", "builds/*/native-link", "worktrees"],
            "note": "the runner retains all files; workflow uploads focused receipts/data, not mutable targets or dependency copies",
        },
        "plan_only": args.plan_only,
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--repo", required=True, type=Path, help="Existing Git checkout with an origin remote")
    parser.add_argument("--ref", required=True, help="Exactly 40 hexadecimal commit characters")
    parser.add_argument("--output", required=True, type=Path, help="New runner-owned directory outside source checkouts")
    parser.add_argument("--cargo", required=True, help="Cargo executable or rustup shim; must resolve to 1.100.0")
    parser.add_argument("--rustc", required=True, help="Rustc executable or rustup shim; must resolve to 1.100.0")
    parser.add_argument("--admission-oracle", type=Path, action="append", default=[],
                        help="Repeatable common .rs test source; run independently in reduced and union closures")
    parser.add_argument("--reduced-oracle", type=Path, action="append", default=[],
                        help="Repeatable .rs test source for service-off/core-Search-off closure only")
    parser.add_argument("--union-oracle", type=Path, action="append", default=[],
                        help="Repeatable .rs test source for service-off/core-Search-on closure only")
    parser.add_argument("--plan-only", action="store_true",
                        help="Validate parameters/paths and freeze plan/harness; no subprocess, Git, compile, link or experiment")
    args = parser.parse_args()
    args.started = time.monotonic()
    args.deadline = args.started + BUDGET_SECONDS
    if re.fullmatch(r"[0-9a-fA-F]{40}", args.ref) is None:
        parser.error("--ref must be a full 40-character hexadecimal commit SHA")
    args.ref = args.ref.lower()
    args.repo, args.output = args.repo.resolve(), args.output.resolve()
    if sys.platform != "linux":
        parser.error("This fixed job requires Linux process groups and /proc process-image observation")
    if not args.repo.is_dir() or not (args.repo / ".git").exists():
        parser.error("--repo must be an existing Git checkout")
    if args.output.exists() or args.output.is_relative_to(args.repo) or args.output.is_relative_to(HERE.parents[1]):
        parser.error("--output must be new and outside both product and harness source checkouts")
    for name in ("cargo", "rustc"):
        supplied = getattr(args, name)
        found = shutil.which(supplied) if os.sep not in supplied else supplied
        if not found or not Path(found).is_file() or not os.access(found, os.X_OK):
            parser.error(f"--{name} is not an existing executable: {supplied}")
        # Preserve a shim's requested path; execution resolves and hashes the
        # real compiler, whereas plan-only deliberately runs no version command.
        setattr(args, name, str(Path(found).absolute()))
    selected = {}
    for option, flavors in (("admission_oracle", ("reduced", "union")),
                            ("reduced_oracle", ("reduced",)), ("union_oracle", ("union",))):
        for supplied in getattr(args, option):
            path = supplied.resolve()
            if not path.is_file() or path.suffix != ".rs":
                parser.error(f"--{option.replace('_', '-')} requires an existing standalone .rs test file")
            selected.setdefault(path, set()).update(flavors)
    if len(selected) > 8:
        parser.error("This bounded correctness job accepts at most eight unique shared oracle sources")
    args.oracles = []
    for index, (path, flavors) in enumerate(selected.items()):
        stem = re.sub(r"[^a-zA-Z0-9_]", "_", path.stem)
        args.oracles.append({
            "id": f"admission-{index:03d}", "source": path,
            "filename": f"oracle-{index:03d}-{stem}.rs",
            "flavors": [flavor for flavor in ("reduced", "union") if flavor in flavors],
        })
    args.output.mkdir(parents=True, exist_ok=False)
    study = None
    exit_code = 1
    initial = {
        "schema": SCHEMA, "started": now(), "status": "preparing", "plan_only": args.plan_only,
        "requested_ref": args.ref, "correctness_only": True, "performance_result": False,
    }
    save(args.output / "result.json", initial)
    try:
        save(args.output / "declaration.json", declaration(args))
        harness = freeze_harness(args.output, args.oracles)
        if args.plan_only:
            save(args.output / "result.json", {
                **initial, "status": "planned_only", "finished": now(),
                "declaration": receipt(args.output / "declaration.json"),
                "harness": receipt(args.output / "harness-manifest.json"),
                "not_executed": ["Git source resolution", "toolchain version validation", "build", "link", "handoff", "union tests"],
            })
            progress("planned-only", output=str(args.output), ref=args.ref)
            return 0
        study = Study(args, harness, args.output / "declaration.json")
        exit_code = 0 if study.execute() else 1
    except BaseException as error:
        report = study.report if study else initial
        report.update(status="failed", passed=False, finished=now(), failure={
            "type": type(error).__name__, "message": str(error), "traceback": traceback.format_exc(),
            "classification": "infrastructure_build_or_harness_failure_not_counterexample",
            "counterexample_candidate": False,
        })
        save(args.output / "result.json", report)
        progress("failed-preserved", output=str(args.output), error=str(error))
        exit_code = 1
    finally:
        if study:
            try:
                study.processes.close()
            except BaseException as error:
                study.report.update(status="failed_cleanup", passed=False,
                                    cleanup_error={"type": type(error).__name__, "message": str(error)})
                exit_code = 1
            study.report.update(finished=now(), host_finish=host())
            study.checkpoint()
    return exit_code


if __name__ == "__main__":
    def interrupted(signum, _frame):
        raise InterruptedError(f"Received signal {signum}; stop only this script's owned process group")
    signal.signal(signal.SIGTERM, interrupted)
    signal.signal(signal.SIGINT, interrupted)
    raise SystemExit(main())
