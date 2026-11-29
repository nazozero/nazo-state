#!/usr/bin/env python3
"""Run the declared exploratory matrix sequentially, preserving every result."""
import argparse
import base64
import hashlib
import json
import os
from pathlib import Path
import platform
import random
import resource
import subprocess
import time
import zlib

ROOT = Path(__file__).resolve().parent.parent
REPO = ROOT.parent.parent


def encode_samples(samples):
    """Lossless varints: alternating index delta and measured ns, then zlib/base64."""
    raw = bytearray()
    previous = 0
    for index, ns in samples:
        for value in (index - previous, ns):
            if type(value) is not int or value < 0:
                raise ValueError("invalid raw latency sample")
            while value >= 128:
                raw.append((value & 127) | 128)
                value >>= 7
            raw.append(value)
        previous = index
    return {"codec": "delta-index-ns-uvarint-zlib-base64-v1", "count": len(samples),
            "uncompressed_sha256": hashlib.sha256(raw).hexdigest(),
            "payload": base64.b64encode(zlib.compress(raw, 9)).decode()}


def decode_samples(record):
    raw = zlib.decompress(base64.b64decode(record["payload"]))
    if hashlib.sha256(raw).hexdigest() != record["uncompressed_sha256"]:
        raise ValueError("latency sample checksum mismatch")
    numbers, value, shift = [], 0, 0
    for byte in raw:
        value |= (byte & 127) << shift
        if byte < 128:
            numbers.append(value)
            value, shift = 0, 0
        else:
            shift += 7
    if shift or len(numbers) != 2 * record["count"]:
        raise ValueError("invalid latency varint stream")
    result, index = [], 0
    for delta, ns in zip(numbers[::2], numbers[1::2]):
        index += delta
        result.append([index, ns])
    return result


def main():
    p = argparse.ArgumentParser()
    p.add_argument("--rounds", type=int, default=3)
    p.add_argument("--operations", type=int, default=131072)
    p.add_argument("--cpu", type=int, default=4)
    p.add_argument("--output", type=Path, default=ROOT / "evidence/screen.jsonl")
    a = p.parse_args()
    binary = ROOT / "prototype/target/release/screen"
    manifest_path = a.output.with_suffix(".manifest.json")
    samples_path = a.output.with_suffix(".samples.jsonl")
    if any(path.exists() for path in (a.output, manifest_path, samples_path)):
        raise SystemExit("Refusing to overwrite an existing evidence file")
    if a.cpu not in os.sched_getaffinity(0):
        raise SystemExit("Requested CPU is outside the allowed affinity mask")
    jobs = []
    for repetition in range(a.rounds):
        for k, d in [(2, 1), (3, 1), (4, 2)]:
            for read_pct in (100, 95, 50, 0):
                variants = ["direct", "eager", "pair", "lazy8", "lazy64", "nazo"]
                if (k, d) == (3, 1):
                    variants.append("group")
                for variant in variants:
                    jobs.append((repetition, k, d, read_pct, variant))
    random.Random(20261129).shuffle(jobs)
    build = json.loads((ROOT / "evidence/build-screen.json").read_text())
    head = subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=REPO, text=True).strip()
    binary_hash = hashlib.sha256(binary.read_bytes()).hexdigest()
    if build["status"] != "built" or build["source_commit"] != head or build["binary_sha256"] != binary_hash:
        raise SystemExit("Build manifest/source/binary mismatch; rebuild from the published source")
    for path, expected in build["source_sha256"].items():
        if hashlib.sha256((REPO / path).read_bytes()).hexdigest() != expected:
            raise SystemExit("Source changed since controlled build: " + path)
    manifest = {
        "classification": "exploratory_shared_host",
        "formal_hardware_admission": False,
        "source_commit": head,
        "binary_sha256": binary_hash,
        "build_manifest_sha256": hashlib.sha256((ROOT / "evidence/build-screen.json").read_bytes()).hexdigest(),
        "rustc": build["rustc"],
        "build_command": build["command"],
        "RUSTFLAGS": build["RUSTFLAGS"],
        "python": platform.python_version(),
        "platform": platform.platform(),
        "affinity_before": sorted(os.sched_getaffinity(0)),
        "cpu": a.cpu,
        "rounds": a.rounds,
        "operations": a.operations,
        "order_seed": 20261129,
        "jobs": jobs,
        "started_utc": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime()),
        "process_cpu_scope": "entire child including preparation, oracle, warmup and validation; not isolated hot-loop CPU",
        "pmu_status": "unavailable; see environment.json",
        "status": "prepared",
    }
    manifest_path.write_text(json.dumps(manifest, indent=2) + "\n")
    checksums = {}
    with a.output.open("x") as out, samples_path.open("x") as samples_out:
        for position, (rep, k, d, read_pct, variant) in enumerate(jobs):
            seed = 0x26C01129 + rep * 4099 + k * 131 + d * 17 + read_pct
            command = ["taskset", "-c", str(a.cpu), str(binary), variant, str(k), str(d), str(read_pct), str(a.operations), str(seed), "exploratory"]
            before = resource.getrusage(resource.RUSAGE_CHILDREN)
            started = time.monotonic_ns()
            failure = None
            try:
                result = subprocess.run(command, capture_output=True, text=True, timeout=45)
                stdout, stderr, exit_code = result.stdout, result.stderr, result.returncode
                if exit_code:
                    failure = f"child_exit_{exit_code}"
            except subprocess.TimeoutExpired as error:
                def as_text(value):
                    return value.decode(errors="replace") if isinstance(value, bytes) else (value or "")
                stdout, stderr, exit_code = as_text(error.stdout), as_text(error.stderr), None
                failure = "child_timeout_45_seconds"
            except OSError as error:
                stdout, stderr, exit_code = "", repr(error), None
                failure = "child_launch_error"
            after = resource.getrusage(resource.RUSAGE_CHILDREN)
            row = {
                "position": position, "repetition": rep, "command": command,
                "exit_code": exit_code,
                "child_wall_ns": time.monotonic_ns() - started,
                "child_user_seconds": after.ru_utime - before.ru_utime,
                "child_system_seconds": after.ru_stime - before.ru_stime,
                "child_minor_faults": after.ru_minflt - before.ru_minflt,
                "child_major_faults": after.ru_majflt - before.ru_majflt,
                "child_voluntary_context_switches": after.ru_nvcsw - before.ru_nvcsw,
                "child_involuntary_context_switches": after.ru_nivcsw - before.ru_nivcsw,
                "stderr": stderr,
            }
            if failure is None:
                try:
                    row.update(json.loads(stdout))
                    requested = {"variant": variant, "k": k, "d": d, "read_pct": read_pct,
                                 "operations": a.operations, "seed": seed}
                    if any(row[key] != value for key, value in requested.items()) or row["reads"] + row["writes"] != a.operations:
                        raise ValueError("request/response identity or operation-count mismatch")
                    samples = row.pop("latency_samples")
                    if len(samples) != (a.operations + 31) // 32:
                        raise ValueError("raw latency sample count mismatch")
                    packed = encode_samples(samples)
                    if decode_samples(packed) != samples:
                        raise ValueError("raw sample encoding did not round-trip")
                    samples_out.write(json.dumps({"position": position, **packed}, separators=(",", ":")) + "\n")
                    samples_out.flush()
                    os.fsync(samples_out.fileno())
                    row["raw_samples_file"] = samples_path.name
                    row["raw_samples_position"] = position
                    row["active_and_drain_ns"] = row["active_ns"] + row["drain_ns"]
                    key = (rep, k, d, read_pct)
                    signatures = (row["read_digest"], row["final_digest"], row["reads"], row["writes"])
                    if key in checksums and checksums[key] != signatures:
                        failure = "cross_backend_outcome_mismatch"
                        row["expected_signature"] = checksums[key]
                        row["actual_signature"] = signatures
                    else:
                        checksums[key] = signatures
                except (ValueError, KeyError, TypeError) as error:
                    failure = "invalid_child_json_or_schema"
                    row["parse_error"] = repr(error)
            if failure is not None:
                row["stdout"] = stdout
                row["failure"] = failure
            out.write(json.dumps(row, separators=(",", ":")) + "\n")
            out.flush()
            os.fsync(out.fileno())
            if failure is not None:
                manifest.update(status="failed", failed_position=position, failure=failure,
                                retained_rows=position+1, all_cross_backend_checksums_match=False)
                manifest_path.write_text(json.dumps(manifest, indent=2) + "\n")
                raise SystemExit(f"failed row {position}: {failure}; evidence retained")
            if (position + 1) % 20 == 0:
                print(f"{position+1}/{len(jobs)} exploratory runs preserved", flush=True)
    manifest["completed_utc"] = time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime())
    manifest["complete_rows"] = len(jobs)
    manifest["status"] = "complete"
    manifest["all_cross_backend_checksums_match"] = True
    manifest_path.write_text(json.dumps(manifest, indent=2) + "\n")
    print(json.dumps({"rows": len(jobs), "all_cross_backend_checksums_match": True}), flush=True)


if __name__ == "__main__":
    main()
