#!/usr/bin/env python3
"""Extract existing AB memory barriers, retaining all original member bytes."""
import argparse
import importlib.util
import json
from pathlib import Path
import sys

HERE = Path(__file__).resolve().parent
spec = importlib.util.spec_from_file_location(
    "immutable_typed_range_reader", HERE.parent / "pr158_typed_resume_readout/readout.py")
reader = importlib.util.module_from_spec(spec)
spec.loader.exec_module(reader)
require = reader.require


def freeze():
    value = json.loads((HERE / "frozen.json").read_bytes())
    previous = json.loads((reader.HERE / "frozen.json").read_bytes())
    require(all(value[key] == previous[key] for key in
                ("repository", "producer_head", "run_id", "run_attempt", "job_id",
                 "producer_workflow", "artifact", "prefix", "limits")),
            "fixed producer/artifact/transport limits differ from the original reader")
    require(value["selection_mode"] == "required-only" and len(value["cases"]) == 15
            and len(value["windows"]) == 120 and len(value["required"]) == 135
            and len(set(value["required"])) == 135, "frozen AB inventory differs")
    cases = {case["id"]: case for case in value["cases"]}
    require(len(cases) == 15 and value["phase"] == "ab"
            and value["roles"] == ["baseline", "candidate"] and value["blocks"] == [0, 1, 2, 3],
            "frozen case/phase/role/block identity differs")
    expected = set()
    identities = set()
    for window in value["windows"]:
        case = cases[window["cell_id"]]
        role, block = window["role"], window["block"]
        require(role in value["roles"] and block in value["blocks"]
                and window["source"] == role and window["phase"] == "ab", "window role/source differs")
        identity = (case["id"], role, block)
        require(identity not in identities, "duplicate frozen AB window")
        identities.add(identity)
        label = f"{block}-{role}-{case['surface']}-{case['mode']}-{case['workload']}"
        relative = f"measurements/measurements/ab/{case['id']}/raw/{label}/measurement.json"
        require(window["path"] == relative, "window path differs from original label rule")
        expected.add(relative)
    require(identities == {(case, role, block) for case in cases
                          for role in value["roles"] for block in value["blocks"]},
            "AB window Cartesian inventory is incomplete")
    expected.update(f"measurements/measurements/ab/{case}/metadata.json" for case in cases)
    require(set(value["required"]) == expected
            and all(not reader.selected(path) for path in expected),
            "explicit scope overlaps the old small-record selector or is incomplete")
    require(value["execute_product"] is False and value["recompute_benchmark"] is False
            and value["whole_archive_body_sha256_verified"] is False, "read-only scope changed")
    return value


def metadata(value, case, frozen):
    require(value["cell"] == case and value["roles"] == frozen["roles"] and value["blocks"] == 4
            and value["aa_eligible"] is True
            and value["plan_sha256"] == frozen["origin_evidence"]["ordinary_plan"]["sha256"]
            and value["profile"] == frozen["profile"]
            and value["topology"] == frozen["topology"], "per-cell metadata identity differs")


def measurement(value, case):
    tcp = case["surface"].startswith("tcp")
    target = "server" if tcp else "embedded"
    scopes = ({"server"} | {f"client-{i}" for i in range(4 if case["surface"] == "tcp4" else 1)}
              if tcp else {"embedded"})
    require(set(value["process_before"]) == scopes == set(value["process_after"]),
            "measurement PID scopes differ")
    require(value["before"] == value["process_before"][target]
            and value["after"] == value["process_after"][target], "target alias differs")
    require(value["requested_ms"] == case["ms"] and value["max_ms"] == case["max_ms"]
            and value["min_batches"] == case["min_batches"]
            and value["batch_cap_per_client"] == case["max_batches"]
            and value["wal_budget_bytes"] == case["max_wal_mib"] * 1024 * 1024,
            "measurement budget differs from the original case")
    pids = set()
    for scope in sorted(scopes):
        before, after = (value["process_" + boundary][scope] for boundary in ("before", "after"))
        require(type(before["pid"]) is int and before["pid"] > 0
                and type(before["start_ticks"]) is int and before["start_ticks"] >= 0
                and (before["pid"], before["start_ticks"]) == (after["pid"], after["start_ticks"]),
                "process incarnation differs across the original boundaries")
        require(before["pid"] not in pids, "one process occupies multiple resource scopes")
        pids.add(before["pid"])
        require(type(before["sample_monotonic_ns"]) is int
                and type(after["sample_monotonic_ns"]) is int
                and 0 < before["sample_monotonic_ns"] <= after["sample_monotonic_ns"],
                "memory boundary chronology differs")
        for boundary, row in (("before", before), ("after", after)):
            require(row["boundary"] == boundary and type(row["threads"]) is int and row["threads"] > 0,
                    "memory boundary/thread field differs")
            memory = row["memory_rollup_kib"]
            require(isinstance(memory, dict)
                    and {"Rss", "Pss", "Pss_Anon", "Pss_File", "Pss_Shmem"} <= memory.keys()
                    and all(isinstance(key, str) and type(amount) is int and amount >= 0
                            for key, amount in memory.items())
                    and row["pss_kib"] == memory["Pss"], "missing or inconsistent memory rollup fields")
    # No throughput, CPU, P99 or memory delta/sum is computed here.


def validate(output, frozen):
    receipt = json.loads((output / "receipt.json").read_bytes())
    require(receipt["status"] == "SELECTED_ORIGINAL_RECORDS_VERIFIED"
            and receipt["metadata_verified"] is True and receipt["frozen"] == frozen
            and receipt["whole_archive_body_sha256_verified"] is False,
            "original Range-reader receipt is incomplete")
    expected = {frozen["prefix"] + path for path in frozen["required"]}
    members = receipt["members"]
    require(len(members) == len(expected) and {item["name"] for item in members} == expected,
            "selected original members differ from the frozen inventory")
    root = output / "selected" / frozen["prefix"]
    # Retain all originals; these checks never rewrite measurement or metadata.
    for item in members:
        path = output / "selected" / item["name"]
        pin = frozen["selected_directory_metadata"][item["name"][len(frozen["prefix"]):]]
        require(item["crc32_verified"] is True and item["original_bytes"] is True
                and item["bytes"] == pin["bytes"] and item["crc32"] == pin["crc32"]
                and path.stat().st_size == item["bytes"] and reader.digest(path.read_bytes()) == item["sha256"],
                "selected member changed after CRC verification")
    cases = {case["id"]: case for case in frozen["cases"]}
    for case in cases.values():
        metadata(json.loads((root / f"measurements/measurements/ab/{case['id']}/metadata.json").read_bytes()),
                 case, frozen)
    for window in frozen["windows"]:
        measurement(json.loads((root / window["path"]).read_bytes()), cases[window["cell_id"]])
    return dict(schema="pr158-typed-memory-readout-validation-v1",
                status="ORIGINAL_AB_MEMORY_BARRIERS_VERIFIED", windows=120, cell_metadata=15,
                source_binding="Original immutable plan role/source mapping and ZIP member path; "
                               "measurement.json does not itself contain role, source SHA or ELF identity.",
                range_receipt_sha256=reader.digest((output / "receipt.json").read_bytes()),
                input_sha256={name: reader.digest((HERE / name).read_bytes())
                              for name in ("memory_readout.py", "frozen.json", "test_memory_readout.py")},
                raw_measurements_rewritten=False, benchmark_recomputed=False,
                memory_classification_computed=False, product_executed=False,
                whole_archive_body_sha256_verified=False, performance_accepted=False)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    output = args.output.resolve()
    state = dict(status="HOLD", performance_accepted=False, benchmark_recomputed=False,
                 whole_archive_body_sha256_verified=False)
    try:
        frozen = freeze()
        code = reader.main(["--output", str(output), "--scope-file", str(HERE / "frozen.json")])
        require(code == 0, "original Range reader stopped; no retry")
        state = validate(output, frozen)
        return 0
    except BaseException as error:
        state["failure"] = str(error) if isinstance(error, reader.Hold) else type(error).__name__
        return 1
    finally:
        if output.exists():
            reader.save(output / "memory-validation.json", state)
        print(json.dumps({key: state[key] for key in ("status", "windows", "cell_metadata", "failure")
                          if key in state}))


if __name__ == "__main__":
    sys.exit(main())
