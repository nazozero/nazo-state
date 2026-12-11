#!/usr/bin/env python3
"""Read archived observations only; never import or execute a study harness."""
import collections
import hashlib
import json
import math
from pathlib import Path
import statistics

BASE = None  # Configured by the read-only archive reviewer before use.
PREFIX = None  # Inferred from the preserved declaration receipt.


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
    if row["case"]["kind"] == "service":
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


def panel(name, roles, expected_pairs, declaration):
    identity = load(BASE / "runs" / name / "identity.json")
    assert identity["config_sha256"] == digest(BASE / "configs" / (name + ".json"))
    assert identity["script_sha256"] == digest(BASE / "harness" / "run.py")
    assert identity["config"] == load(BASE / "configs" / (name + ".json"))
    for path, checksum in identity["plans"].items():
        assert digest(mapped(path)) == checksum
    rows = [json.loads(line) for line in (BASE / "runs" / name / "runs.jsonl").read_text().splitlines()]
    observations = [observation(row, identity["clock_ticks"]) for row in rows]
    assert len(rows) == len(declaration["panels"]["knn"]) * expected_pairs * 2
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
    for case in declaration["panels"]["knn"]:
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

