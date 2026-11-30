#!/usr/bin/env python3
"""Independently inspect retained U9 perf containers; never record or run a target."""
import argparse
from collections import Counter
import fcntl
import hashlib
import json
import os
from pathlib import Path
import signal
import struct

from profile import cancel, run_owned, save, sha


def inspect_container(data):
    if len(data) < 104 or data[:8] != b"PERFILE2":
        raise ValueError("expected little-endian perf file header")
    values = struct.unpack_from("<13Q", data)
    header_size, attribute_entry_size = values[1:3]
    attributes = {"offset": values[3], "size": values[4]}
    section = {"offset": values[5], "size": values[6]}
    event_types = {"offset": values[7], "size": values[8]}
    for area in (attributes, section, event_types):
        if area["offset"] + area["size"] > len(data):
            raise ValueError("perf section exceeds file bounds")
    records, pos, end = [], section["offset"], section["offset"] + section["size"]
    while pos < end:
        if pos + 8 > end:
            raise ValueError("truncated perf record header")
        kind, misc, size = struct.unpack_from("<IHH", data, pos)
        if size < 8 or pos + size > end:
            raise ValueError("invalid perf record size")
        records.append({"offset": pos, "type": kind, "misc": misc, "bytes": size})
        pos += size
    counts = Counter(r["type"] for r in records)
    return {"magic": "PERFILE2", "header_bytes": header_size,
            "attribute_entry_bytes": attribute_entry_size, "attributes_section": attributes,
            "data_section": section, "legacy_event_types_section": event_types,
            "records": records, "record_type_counts": dict(counts),
            "data_section_fully_walked": pos == end,
            "recorded_event_attributes": [] if attributes["size"] == 0 else None,
            "sample_records_type_9": counts[9], "lost_records_type_2": counts[2],
            "lost_samples_records_type_13": counts[13]}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--profiles", type=Path, required=True)
    parser.add_argument("--output-dir", type=Path, required=True)
    parser.add_argument("--perf", type=Path, required=True)
    parser.add_argument("--perf-libs", default="")
    args = parser.parse_args()
    os.sched_setaffinity(0, {8})
    manifest_path = args.profiles / "manifest.json"
    manifest = json.loads(manifest_path.read_text())
    assert manifest["planned"] == ["parent", "candidate"]
    assert [r["variant"] for r in manifest["runs"]] == manifest["planned"]
    env = dict(os.environ, PERF_CONFIG="/dev/null")
    if args.perf_libs:
        env["LD_LIBRARY_PATH"] = args.perf_libs
    signal.signal(signal.SIGTERM, cancel)
    signal.signal(signal.SIGINT, cancel)
    review = {"schema": "u9-independent-perf-container-review-v1",
              "source_manifest_sha256": sha(manifest_path), "decoder_sha256": sha(__file__),
              "executed_profile_sha256": manifest["runner_sha256"],
              "current_profile_sha256": sha(Path(__file__).with_name("profile.py")),
              "perf_sha256": sha(args.perf), "perf_libs": args.perf_libs,
              "record_or_benchmark_rerun": False, "analysis_cpu": 8, "runs": []}
    with open("/tmp/nazo-state-round5-timing.lock", "a") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        args.output_dir.mkdir(parents=True, exist_ok=False)
        assert review["perf_sha256"] == manifest["perf_sha256"]
        assert review["current_profile_sha256"] == review["executed_profile_sha256"]
        for original in manifest["runs"]:
            variant = original["variant"]
            out = args.output_dir / variant
            out.mkdir()
            retained = args.profiles / variant / "empty.perf.data"
            if retained.exists():
                data = retained.read_bytes()
            else:
                data = Path(original["raw_perf"]["path"]).read_bytes()
                assert hashlib.sha256(data).hexdigest() == original["raw_perf"]["sha256"]
                retained.write_bytes(data)
            assert sha(retained) == original["raw_perf"]["sha256"]
            container = inspect_container(data)
            entry = {"variant": variant, "original_status": original["status"],
                     "raw_perf": {"path": str(retained), "bytes": len(data), "sha256": sha(retained)},
                     "container": container, "decodes": {}}
            commands = {
                "evlist": ["evlist", "--input", str(retained.resolve()), "--verbose"],
                "raw_report": ["report", "--input", str(retained.resolve()), "--stdio", "-D"],
            }
            for name, options in commands.items():
                command = ["/usr/bin/taskset", "-c", "8", str(args.perf.resolve()), *options]
                result = run_owned(command, out/(name+".stdout"), out/(name+".stderr"), env, 15)
                result["stdout_bytes"] = (out/(name+".stdout")).stat().st_size
                result["stdout_sha256"] = sha(out/(name+".stdout"))
                result["stderr_sha256"] = sha(out/(name+".stderr"))
                entry["decodes"][name] = result
                if result["cancelled"] or not result["owned_group_gone"]:
                    raise RuntimeError("decode interrupted or owned group did not exit")
            measurement = json.loads((args.profiles/variant/"benchmark.stdout").read_text())
            original_summary = json.loads((args.profiles/variant/"samples-summary.json").read_text())
            flat_path = Path(original["raw_directory"])/"samples.txt"
            entry.update(
                status="zero_recorded_samples" if container["sample_records_type_9"] == 0 else "samples_require_further_decode",
                actual_event_attributes_observable=container["attributes_section"]["size"] != 0,
                requested_event=manifest["requested_event"], actual_event=None,
                exclude_kernel=None, exclude_user=None,
                original_flat_script_bytes=flat_path.stat().st_size if flat_path.exists() else None,
                original_unparsed_headers=original_summary["unparsed_sample_headers"],
                recorded_sample_parse_fraction=None if container["sample_records_type_9"] == 0 else 0,
                observed_thread_inventory=original["record"]["threads"],
                thread_roles_available=False, unresolved_symbol_count=None,
                lost_samples_total_established=False,
                target={"semantic_checks_pass": measurement["semantic_checks_pass"],
                        "offered": measurement["metrics"]["offered"],
                        "completed": measurement["metrics"]["completed"],
                        "process_cpu_ns": measurement["process"]["cpu_ns"],
                        "cpu_accounting_qualified": measurement["cpu_accounting_qualified"],
                        "warmup_backlog_ns": measurement["warmup_backlog_ns"],
                        "cpu_snapshot_late_ns": measurement["cpu_snapshot_late_ns"],
                        "configured_worker_cpus": measurement["config"]["worker_cpus"],
                        "configured_background_cpu": measurement["config"]["background_cpu"],
                        "measured_checkpoint_events": sum(e["kind"] == "checkpoint" and e["scheduled_ns"] >= 0
                                                          for e in measurement["background_events"])})
            assert sha(retained) == original["raw_perf"]["sha256"]
            save(out/"review.json", entry)
            review["runs"].append(entry)
        review["limits"] = [
            "Empty attributes/event lists cannot establish the actual event or exclude_kernel/exclude_user flags.",
            "Zero recorded samples and no lost records do not prove that loss accounting or sampling worked.",
            "Parse coverage and unresolved-symbol fractions have no sample denominator; they are undefined.",
            "No recorded TID inventory means configured affinities are not observed perf thread-role evidence.",
            "No CPU hotspots, off-CPU wait, scheduler contribution or coherence attribution follows.",
            "Original no_parsed_samples statuses remain unchanged; this does not replace U8 or independent CI cohorts."]
        save(args.output_dir/"review.json", review)
    print(json.dumps({"review": str(args.output_dir/"review.json"),
                      "statuses": {r["variant"]: r["status"] for r in review["runs"]}}))


if __name__ == "__main__":
    main()
