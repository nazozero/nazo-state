#!/usr/bin/env python3
"""Read archived observations only; never import or execute a study harness."""
import argparse
import collections
import hashlib
import json
import math
from pathlib import Path
import statistics

if not __debug__:
    raise RuntimeError("Run without -O: offline evidence checks use assertions.")
BASE = Path("evidence")
OUT = Path("recomputed")
SOURCE_ZIP = None
ORIGINAL_ZIP_SHA256 = "14527815d7a30ec5d2e4f1701bbea9d90cd71a6e92a461b33943af765b7a2c99"
PREFIX = "/home/runner/work/_temp/pr158-session-e-study/"


def load(path):
    return json.loads(Path(path).read_text())


def digest(path):
    with Path(path).open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def mapped(path):
    assert path.startswith(PREFIX), path
    return BASE / path.removeprefix(PREFIX)


def verify_receipt(receipt):
    path = mapped(receipt["path"])
    assert path.is_file(), path
    assert digest(path) == receipt["sha256"], path
    if "bytes" in receipt:
        assert path.stat().st_size == receipt["bytes"], path
    return str(path.relative_to(BASE))


def close(a, b):
    return math.isclose(a, b, rel_tol=1e-12, abs_tol=1e-9)


def p99(measured):
    count = measured.get("operations", measured.get("ops"))
    histogram = measured["histogram"]
    native = isinstance(histogram, dict)
    bins = histogram["nonzero_buckets"] if native else histogram
    assert sum(n for _, n in bins) == count
    assert [i for i, _ in bins] == sorted(set(i for i, _ in bins))
    rank = math.ceil(count * 99 / 100)
    accumulated = 0
    for index, n in bins:
        assert n > 0 and index >= 0
        accumulated += n
        if accumulated < rank:
            continue
        if native:
            assert index < 7424
            if index < 256:
                lo = hi = index
            else:
                exponent, fraction = divmod(index - 256, 128)
                exponent += 1
                lo = (128 + fraction) * 2**exponent
                hi = (129 + fraction) * 2**exponent - 1
            assert histogram["count"] == count
            assert (lo, hi) == (histogram["p99_ns_lower"], histogram["p99_ns_upper"])
        else:
            assert index < 65536
            exponent = max(0, index // 1024 - 1)
            lo = (index - 1024 * exponent) * 2**exponent
            hi = lo + 2**exponent - 1
            assert hi == measured["p99_ns"]
        return count, lo, hi
    raise AssertionError("missing percentile")


def observation(row, ticks_per_second):
    assert row["verified"] and row["returncode"] == 0
    measured = row["measured"]
    assert measured.get("all_replies_verified", measured.get("verified")) is True
    count, low, high = p99(measured)
    before, after = row["before"], row["after"]
    assert before["starttime_ticks"] == after["starttime_ticks"]
    assert before["stat_read_before_ns"] <= before["stat_read_after_ns"] < after["stat_read_before_ns"]
    assert after["stat_read_before_ns"] <= after["stat_read_after_ns"]
    tick_ns = 10**9 / ticks_per_second
    cpu_ticks = after["cpu_ticks"] - before["cpu_ticks"]
    result = {
        "ops_per_second": count * 10**9 / measured["elapsed_ns"],
        "cpu_ns_per_op": cpu_ticks * tick_ns / count,
        "p99_ns": high,
        "p99_ns_lower": low,
        "rss_kib": after["VmRSS"],
        "pss_kib": after["Pss"],
        "ready_rss_kib": before["VmRSS"],
        "ready_pss_kib": before["Pss"],
        "cpu_two_tick_bound_ns_per_op": 2 * tick_ns / count,
    }
    for name in ("ops_per_second", "cpu_ns_per_op", "p99_ns", "p99_ns_lower", "rss_kib", "pss_kib"):
        assert close(result[name], row[name]), (row["ordinal"], name)
    assert cpu_ticks == row["cpu_delta_ticks"] and tick_ns == row["cpu_tick_ns"]
    result["total_cpu_ns_per_op"] = result["cpu_ns_per_op"]
    result["total_rss_kib"] = result["rss_kib"]
    result["total_pss_kib"] = result["pss_kib"]
    if row["driver_before"] is not None:
        a, b = row["driver_before"], row["driver_after"]
        assert a["starttime_ticks"] == b["starttime_ticks"]
        client = (b["cpu_ticks"] - a["cpu_ticks"]) * tick_ns / count
        assert close(client, row["client_cpu_ns_per_op"])
        result["client_cpu_ns_per_op"] = client
        result["total_cpu_ns_per_op"] += client
        result["total_rss_kib"] += b["VmRSS"]
        result["total_pss_kib"] += b["Pss"]
    raw_stdout = mapped(row["stdout_path"]).read_text()
    events = [json.loads(line) for line in raw_stdout.splitlines()]
    assert events[0] == row["ready"] and events[1] == measured
    if row["case"]["kind"] in ("service", "json"):
        assert events[2] == {"event": "done", "verified": True} and len(events) == 3
    else:
        assert len(events) == 2
    assert mapped(row["stderr_path"]).read_bytes() == b""
    return {
        "ordinal": row["ordinal"], "repetition": row["repetition"],
        "case": row["case"]["label"], "role": row["role"],
        "operations": count, "elapsed_ns": measured["elapsed_ns"],
        "p99_at_least_10000_operations": count >= 10000,
        "cpu_scope": row["cpu_scope"], "metrics": result,
    }


def panel(name, roles, expected_pairs, declaration, labels):
    identity = load(BASE / "runs" / name / "identity.json")
    assert identity["config_sha256"] == digest(BASE / "configs" / (name + ".json"))
    assert identity["script_sha256"] == digest(BASE / "harness" / "run.py")
    assert identity["config"] == load(BASE / "configs" / (name + ".json"))
    for path, checksum in identity["plans"].items():
        assert digest(mapped(path)) == checksum
    rows = [json.loads(line) for line in (BASE / "runs" / name / "runs.jsonl").read_text().splitlines()]
    observations = [observation(row, identity["clock_ticks"]) for row in rows]
    assert len(rows) == len(labels) * expected_pairs * 2
    assert len({r["ordinal"] for r in rows}) == len(rows)
    assert [(r["case"]["label"], r["role"], r["repetition"]) for r in rows] == [
        (r["case"]["label"], r["role"], r["repetition"]) for r in identity["schedule"]
    ]
    groups = collections.defaultdict(dict)
    identities = {}
    for raw, observed in zip(rows, observations):
        key = (observed["case"], observed["repetition"])
        assert observed["role"] not in groups[key]
        groups[key][observed["role"]] = observed
        if raw["case"]["kind"] == "native":
            current = {k: raw["ready"].get(k) for k in ("query_digest", "response_digests", "response_counts")}
            identities.setdefault(observed["case"], current)
            assert identities[observed["case"]] == current
            if "response_digests" in raw["ready"]:
                assert raw["ready"]["response_digests"] == raw["measured"]["response_digests"]
    cases = {}
    for case in labels:
        pairs = []
        for repetition in range(expected_pairs):
            group = groups[(case, repetition)]
            assert set(group) == set(roles)
            a, b = (group[role] for role in roles)
            ratios = {key: b["metrics"][key] / a["metrics"][key]
                      for key in a["metrics"] if a["metrics"][key] > 0}
            pairs.append({
                "repetition": repetition, "order": sorted(roles, key=lambda x: group[x]["ordinal"]),
                "ratios": ratios, "first": a, "second": b,
            })
        metrics = pairs[0]["ratios"]
        medians = {key: statistics.median(pair["ratios"][key] for pair in pairs) for key in metrics}
        gates = {key: limits[0] <= medians[key] <= limits[1]
                 for key, limits in declaration["aa"]["bounds"].items()} if name.endswith("-aa") else {}
        cases[case] = {
            "pairs": pairs, "median_ratios": medians, "aa_gates": gates,
            "ratio_minmax": {key: [min(p["ratios"][key] for p in pairs), max(p["ratios"][key] for p in pairs)] for key in metrics},
            "operations_range": {role: [min(p[side]["operations"] for p in pairs), max(p[side]["operations"] for p in pairs)]
                                 for role, side in zip(roles, ("first", "second"))},
            "median_absolute": {role: {key: statistics.median(p[side]["metrics"][key] for p in pairs) for key in a["metrics"]}
                                for role, side in zip(roles, ("first", "second"))},
            "every_sample_at_least_10000_operations": all(p[side]["operations"] >= 10000 for p in pairs for side in ("first", "second")),
        }
    return {"samples": len(observations), "pairs_per_case": expected_pairs, "roles": roles, "cases": cases,
            "same_native_reply_identities": identities, "identity": identity}


def main():
    declaration = load(BASE / "declaration.json")
    result = load(BASE / "result.json")
    checked = []
    for name, entry in load(BASE / "harness-manifest.json").items():
        checked.append(verify_receipt(entry))
    build_metadata = {}
    for name in ("baseline", "knn", "json"):
        manifest = load(BASE / "builds" / name / "manifest.json")
        driver = load(BASE / "builds" / name / "drivers" / "manifest.json")
        assert manifest["complete"] and manifest["sources_unchanged"]
        assert manifest["ref"] == declaration["refs"][name]
        for key in ("source_before", "source_after", "driver_manifest", "cargo_json"):
            checked.append(verify_receipt(manifest[key]))
        checked.append(verify_receipt(result["builds"][name]))
        before = load(BASE / "builds" / name / "source-before.json")
        after = load(BASE / "builds" / name / "source-after.json")
        assert before["tracked_files"] == after["tracked_files"] and not before["dirty_status"] and not after["dirty_status"]
        assert before["head"] == after["head"] == manifest["ref"]["commit"]
        assert before["tree"] == after["tree"] == manifest["ref"]["tree"]
        assert manifest["profile"] == declaration["profile"]
        assert manifest["core_features"] == declaration["core_features_exact"]
        assert manifest["server_features"] == declaration["server_features_exact"]
        cargo_rows = [json.loads(line) for line in (BASE / "builds" / name / "cargo.jsonl").read_text().splitlines() if line.startswith("{")]
        assert [r for r in cargo_rows if r.get("reason") == "build-finished"] == [{"reason": "build-finished", "success": True}]
        actual_artifacts = {}
        for crate, expected_features in (("nazo_state", manifest["core_features"]), ("nazo_state_server", manifest["server_features"])):
            artifacts = [r for r in cargo_rows if r.get("reason") == "compiler-artifact" and r["target"]["name"] == crate and r["target"]["kind"] == ["lib"]]
            assert len(artifacts) == 1 and artifacts[0]["features"] == expected_features
            assert artifacts[0]["profile"] == {"opt_level": "3", "debuginfo": 0, "debug_assertions": False, "overflow_checks": False, "test": False}
            actual_artifacts[crate] = artifacts[0]
        for kind, item in driver["drivers"].items():
            assert digest(BASE / "harness" / (kind + "_driver.rs")) == item["source_sha256"]
        build_metadata[name] = {"ref": manifest["ref"], "worktree": manifest["worktree"],
                                "tree": before["tree"], "actual_cargo_artifacts": actual_artifacts,
                                "server": manifest["server"], "drivers": driver["drivers"],
                                "profile": manifest["profile"], "core_features": manifest["core_features"],
                                "server_features": manifest["server_features"]}
    assert len({b["worktree"] for b in build_metadata.values()}) == 1
    old = load(BASE / "builds/baseline/source-before.json")["tracked_files"]
    new = load(BASE / "builds/knn/source-before.json")["tracked_files"]
    changed = sorted(path for path in old.keys() | new.keys() if old.get(path) != new.get(path))
    reports = {}
    for name, roles, repetitions, labels in (
        ("baseline-early-aa", ("baseline_a", "baseline_b"), 3, declaration["early_aa"]),
        ("knn-aa", ("baseline_a", "baseline_b"), 3, declaration["panels"]["knn"]),
        ("knn-ab", ("baseline", "candidate"), 4, declaration["panels"]["knn"]),
        ("json-aa", ("baseline_a", "baseline_b"), 3, declaration["panels"]["json"]),
    ):
        report = panel(name, roles, repetitions, declaration, labels)
        for role, entries in report["identity"]["binaries"].items():
            build = build_metadata["knn" if role == "candidate" else "baseline"]
            assert entries["server"]["sha256"] == build["server"]["sha256"]
            for kind in ("native", "service", "json"):
                assert entries[kind]["sha256"] == build["drivers"][kind]["artifact_sha256"]
        stage = next(s for s in result["stages"] if s["name"] == name)
        for key in ("identity", "runs", "config"):
            checked.append(verify_receipt(stage[key]))
        reports[name] = report
    assert reports["knn-aa"]["same_native_reply_identities"] == reports["knn-ab"]["same_native_reply_identities"]
    observed_failures = [(case, metric) for case, entry in reports["json-aa"]["cases"].items()
                         for metric, passed in entry["aa_gates"].items() if not passed]
    assert observed_failures == [("plain-kv-tcp", "cpu_ns_per_op")]
    assert result["status"] == "failed" and "json-aa" in result["failure"]["message"]
    for name in ("json-ab", "vector-aa", "vector-ab", "refresh-aa", "refresh-ab"):
        assert not (BASE / "runs" / name).exists()
    assert not (BASE / "builds" / "vector").exists() and not (BASE / "builds" / "refresh").exists()
    zip_hash = digest(SOURCE_ZIP) if SOURCE_ZIP is not None else None
    assert zip_hash is None or zip_hash == ORIGINAL_ZIP_SHA256
    report = {
        "scope": "Independent read-only recomputation from raw histogram, process ticks, stdout and byte receipts; original paired-summary not read",
        "original_zip_declared_sha256": ORIGINAL_ZIP_SHA256,
        "original_zip_rehashed_sha256": zip_hash,
        "archive": str(BASE), "checked_receipts": checked,
        "source_changes": changed, "builds": build_metadata, "panels": reports,
        "json_aa_failure": observed_failures,
        "original_overall_status": result["status"],
        "unexecuted": ["json-ab", "vector build/aa/ab", "refresh build/aa/ab"],
        "binary_hash_scope": "ELF files are excluded from archive; build and runner hash receipts agree. Cluster receipts additionally observe /proc/PID/exe. No archived binary bytes are rehashed.",
    }
    (OUT / "recomputed.json").write_text(json.dumps(report, indent=2) + "\n")
    for name, panel_result in reports.items():
        print(name, panel_result["samples"], "samples")
        for case, data in panel_result["cases"].items():
            print(case, json.dumps({k: round(v, 5) for k, v in data["median_ratios"].items()
                  if k in ("ops_per_second", "cpu_ns_per_op", "total_cpu_ns_per_op", "p99_ns", "rss_kib", "pss_kib")}),
                  "ops", data["operations_range"], "AA", data["aa_gates"])


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--artifact", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--source-zip", type=Path)
    args = parser.parse_args()
    BASE, OUT, SOURCE_ZIP = args.artifact.resolve(), args.output.resolve(), args.source_zip
    OUT.mkdir(parents=True, exist_ok=True)
    main()
