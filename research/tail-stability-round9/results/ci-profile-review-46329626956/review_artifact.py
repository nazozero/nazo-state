#!/usr/bin/env python3
"""Read existing CI artifacts only; never build, sample, or execute the benchmark.

Fixed-layout reader for this artifact's little-endian PERF_SAMPLE mask 295.
The stable perf_event_attr/record field definitions are in linux/perf_event.h.
Reject another layout instead of silently guessing how to decode it.
"""
import collections
import hashlib
import json
from pathlib import Path
import re
import shutil
import struct
import subprocess
import sys

capture, repo, output = map(Path, sys.argv[1:])
output.mkdir(parents=True, exist_ok=True)
root = capture / "artifact/run.HdJeFU"
source = "03d81b36cfb2a50a06f1203fb84f7b0faf3116e4"
merge = "07fd285d4eb523777f9f6b5bb09caf25dc3c7a8e"
tree = "7643a2f8544d35993d8c3ae958a69ac5a4fe2759"
sha = lambda b: hashlib.sha256(b).hexdigest()
write_json = lambda name, obj: (output / name).write_text(json.dumps(obj, indent=2) + "\n")
assert json.loads((capture / "run.json").read_text())["head_sha"] == source
assert json.loads((capture / "merge.json").read_text())["tree"]["sha"] == tree
assert subprocess.check_output(["git", "rev-parse", source + "^{tree}"], cwd=repo).decode().strip() == tree
zip_hash = sha((capture / "artifact.zip").read_bytes())
assert zip_hash == "052096d80546d4b3c061797f92d8bb6a2d348dc54b350d9760c646b4bf5122ca"
files, cases, report_excerpts, sample_excerpts, benchmark_lines = {}, [], [], [], []
for case in sorted(root.glob("*-*/sudo")):
    data = (case / "perf.data").read_bytes()
    magic, header_size, attr_record_size, attr_offset, attr_bytes, data_offset, data_bytes = struct.unpack_from("<8s6Q", data)
    assert magic == b"PERFILE2" and header_size == 104 and attr_record_size == attr_bytes == 160
    typ, attr_size, config, frequency, sample_type, read_format, flags = struct.unpack_from("<II5Q", data, attr_offset)
    assert (typ, config, frequency, sample_type) == (1, 0, 99, 295)
    assert not flags & (1 << 4) and flags & (1 << 5) and flags & (1 << 10)
    counts, leaf_ips, tids = collections.Counter(), collections.Counter(), {}
    raw_samples = chains = period_sum = 0
    offset = data_offset
    while offset < data_offset + data_bytes:
        kind, misc, size = struct.unpack_from("<IHH", data, offset)
        assert size >= 8 and offset + size <= data_offset + data_bytes
        counts[kind] += 1
        if kind == 9:
            ip, pid, tid, time_ns, period, depth = struct.unpack_from("<QIIQQQ", data, offset + 8)
            assert size == 48 + depth * 8 and misc & 7 == 2
            frames = struct.unpack_from("<" + "Q" * depth, data, offset + 48)
            depth_without_context = sum(addr < (1 << 64) - 4095 for addr in frames)
            raw_samples += 1
            chains += depth_without_context >= 2
            period_sum += period
            leaf_ips[ip] += 1
            t = tids.setdefault(tid, {"pid": pid, "samples": 0, "period_sum": 0, "first_time_ns": time_ns, "last_time_ns": time_ns})
            assert t["pid"] == pid
            t["samples"] += 1
            t["period_sum"] += period
            t["first_time_ns"] = min(t["first_time_ns"], time_ns)
            t["last_time_ns"] = max(t["last_time_ns"], time_ns)
        offset += size
    text = (case / "samples.txt").read_text()
    blocks = [block for block in text.split("\n\n") if block.strip()]
    decoded_ips = collections.Counter()
    for block in blocks:
        lines = block.splitlines()
        assert lines[0].strip() == "cpu-clock:u:"
        match = re.match(r"\s*([0-9a-fA-F]+)\s", lines[1])
        assert match
        decoded_ips[int(match.group(1), 16)] += 1
    status = json.loads((case / "status.json").read_text())
    report = (case / "report.txt").read_text()
    assert raw_samples == len(blocks) == status["samples"] == status["samples_with_two_or_more_frames"] == chains
    assert decoded_ips == leaf_ips
    assert period_sum == int(re.search(r"Event count \(approx\.\): (\d+)", report)[1])
    benchmark_text = (case / "benchmark.jsonl").read_text()
    benchmark = json.loads(benchmark_text)
    assert benchmark["source_revision"] == merge and benchmark["source_dirty"] is False
    assert benchmark["measurement"]["errors"] == 0 and benchmark["measurement"]["invariant_ok"] is True
    assert benchmark["config"]["target_rate"] is None and benchmark["config"]["mode"] == "memory"
    user_status = json.loads((case.parent / "user/status.json").read_text())
    assert user_status["record_exit"] != 0 and user_status["samples"] == 0
    assert (case.parent / "user/perf.data").stat().st_size == 0
    for p in sorted(case.iterdir()):
        if p.is_file():
            files[str(p.relative_to(root))] = {"bytes": p.stat().st_size, "sha256": sha(p.read_bytes())}
    exclusive = [line for line in report.splitlines() if re.match(r"^\s*\d+\.\d+%\s+\d+\s+", line)]
    report_excerpts += ["## " + case.parent.name, *report.splitlines()[:45], *exclusive, "report.stderr:", (case / "report.stderr").read_text()]
    sample_excerpts += ["## " + case.parent.name, blocks[0]]
    benchmark_lines.append(benchmark_text.strip())
    cases.append({"case": case.parent.name, "perf_data_bytes": len(data), "raw_sample_count": raw_samples,
        "raw_multiframe_count": chains, "decoded_count_and_leaf_ip_multiset_match": True,
        "period_sum_matches_saved_report": True, "period_sum": period_sum,
        "event_attr": {"type": typ, "size": attr_size, "config": config, "sample_frequency": frequency,
            "sample_type": sample_type, "read_format": read_format, "flags_hex": hex(flags),
            "exclude_user": False, "exclude_kernel": True, "frequency_mode": True},
        "record_counts": dict(counts), "recorded_lost_record_count": counts[2] + counts[13],
        "tids_without_phase_assignment": tids, "config": benchmark["config"],
        "ci_status": status, "initial_user_attempt": user_status,
        "report_stderr": (case / "report.stderr").read_text().strip()})
    shutil.copyfile(case / "commands.txt", output / (case.parent.name + ".commands.txt"))

for name in ("status.json", "environment.txt", "binary-notes.txt", "commands.txt"):
    shutil.copyfile(root / name, output / name)
for name in ("run.json", "merge.json", "jobs.json", "artifacts.json"):
    shutil.copyfile(capture / name, output / name)
job_lines = (capture / "job.log").read_text().splitlines()
log_markers = ("Current runner version", "Region:", "Cloud:", "Image:", "Version: 20261122", "HEAD is now", "07fd285d4eb523777f9f6b5bb09caf25dc3c7a8e", "Uploaded bytes", "SHA256 digest", "Artifact ID 15336963870")
(output / "job-log-excerpts.txt").write_text("\n".join(line for line in job_lines if any(marker in line for marker in log_markers)) + "\n")
for p in sorted(root.iterdir()):
    if p.is_file():
        files[str(p.relative_to(root))] = {"bytes": p.stat().st_size, "sha256": sha(p.read_bytes())}
for p in sorted(root.glob("*-*/user/*")):
    if p.is_file() and p.name in ("perf.data", "record.stderr", "status.json", "commands.txt"):
        files[str(p.relative_to(root))] = {"bytes": p.stat().st_size, "sha256": sha(p.read_bytes())}
(output / "benchmark.jsonl").write_text("\n".join(benchmark_lines) + "\n")
(output / "report-excerpts.txt").write_text("\n".join(report_excerpts) + "\n")
(output / "sample-excerpts.txt").write_text("\n\n".join(sample_excerpts) + "\n")
shutil.copyfile(root / "nazo-read/user/record.stderr", output / "user-rejection-example.txt")
bindings = {}
for path in (".github/workflows/profile.yml", "benchmarks/scripts/profile.sh", "Cargo.lock", "benchmarks/Cargo.lock", "benchmarks/src/runner.rs", "benchmarks/src/backend.rs", "src/store.rs", "src/durable.rs", "src/commit.rs", "src/journal.rs"):
    content = subprocess.check_output(["git", "show", source + ":" + path], cwd=repo)
    bindings[path] = {"git_blob": subprocess.check_output(["git", "rev-parse", source + ":" + path], cwd=repo).decode().strip(), "sha256": sha(content)}
write_json("source-binding.json", {"run_id": 46329626956, "job_id": 141556194472, "artifact_id": 15336963870,
    "head_sha": source, "checkout_merge_sha": merge, "identical_tree": tree,
    "artifact_sha256": zip_hash, "artifact_expires_at": "2026-12-14T00:36:03Z",
    "elf_sha256_recorded_in_ci": "e98fb0fe65ac62042ffc8535bc864c1a499c51cb5e31edada00dd9279c0c5be8",
    "elf_build_id_recorded_in_ci": "2545c2249e9ffc4ac1cf3f3e62b87de936e267ff",
    "elf_bytes_in_artifact": False, "source_files": bindings,
    "captured_api_files": {name: sha((capture / name).read_bytes()) for name in ("run.json", "merge.json", "jobs.json", "artifacts.json", "job.log")}})
write_json("independent-validation.json", {"review": "offline fixed-layout raw-data and saved-text comparison; no profiler execution",
    "case_count": len(cases), "sample_count": sum(c["raw_sample_count"] for c in cases), "cases": cases})
write_json("artifact-file-hashes.json", files)
print(json.dumps({"case_count": len(cases), "sample_count": sum(c["raw_sample_count"] for c in cases),
    "files_written": len(list(output.iterdir())), "saved_bytes": sum(p.stat().st_size for p in output.iterdir() if p.is_file())}))
