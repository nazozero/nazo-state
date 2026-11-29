#!/usr/bin/env python3
"""Independent Q8 evidence audit. Does not import the runner or execute engines.

Usage: python3 verify_results.py CAMPAIGN [--output REPORT.json]
Raw files may remain in raw/ or be archived, with the same paths, in raw.tar.gz.
"""
import argparse
from collections import Counter, defaultdict
from functools import lru_cache
import gzip
import hashlib
import json
import math
from pathlib import Path
import subprocess
import tarfile

ROOT = Path(__file__).resolve().parents[3]
MASK = (1 << 64) - 1
MULTIPLIER = 0x9E3779B97F4A7C15
CAPACITY = ["clock_control", "construct", "grow", "peak_read", "peak_mixed50",
            "peak_churn", "delete_to_trough", "maintenance", "trough_read",
            "trough_mixed50", "regrow", "regrown_read", "regrown_mixed50",
            "final_delete", "handle_close_diagnostic"]
SWEEP = ["clock_control", "construct", "expiry_fill", "sweep", "refill",
         "post_expiry_read", "no_due_sweep", "final_delete", "handle_close_diagnostic"]
EXCLUDED = {"clock_control", "handle_close_diagnostic"}
COUNTS = Counter()


def demand(condition, message):
    if not condition:
        raise AssertionError(message)


def digest(data):
    return hashlib.sha256(data).hexdigest()


def document_bytes(path):
    path = Path(path)
    if path.is_file():
        return path.read_bytes()
    return gzip.decompress(path.with_name(path.name + ".gz").read_bytes())


def has_document(path):
    return path.is_file() or path.with_name(path.name + ".gz").is_file()


def load(path):
    return json.loads(document_bytes(path))


def same(actual, expected, context):
    """Structural equality, allowing only roundoff in derived float arithmetic."""
    if isinstance(expected, dict):
        demand(isinstance(actual, dict) and actual.keys() == expected.keys(), context + ": keys")
        for key, value in expected.items():
            same(actual[key], value, f"{context}/{key}")
    elif isinstance(expected, list):
        demand(isinstance(actual, list) and len(actual) == len(expected), context + ": length")
        for index, value in enumerate(expected):
            same(actual[index], value, f"{context}/{index}")
    elif isinstance(expected, float):
        demand(type(actual) in (int, float) and math.isfinite(actual)
               and math.isclose(actual, expected, rel_tol=1e-12, abs_tol=1e-12),
               f"{context}: {actual!r} != {expected!r}")
        COUNTS["derived_numbers_checked"] += 1
    else:
        demand(actual == expected, f"{context}: {actual!r} != {expected!r}")


def independent_schedule(plan):
    """Order by mathematical ranks, independently of runner list rotations."""
    conditions = plan["conditions"]
    demand(len(conditions) == plan["expected_conditions"] == 15, "condition count")
    demand(len({c["id"] for c in conditions}) == 15, "duplicate condition")
    demand(sum(len(c["variants"]) for c in conditions) == 38, "variant count")
    demand(plan["expected_configurations"] == 38, "declared configuration count")
    same(plan["repetitions"], {"throughput": 5, "latency": 3, "census": 1}, "repetitions")
    same(plan["phases"], {"capacity": CAPACITY, "sweep": SWEEP}, "phase contract")
    demand(set(plan["excluded_total_phases"]) == EXCLUDED, "total exclusions")
    ranked = []
    for mi, mode in enumerate(("throughput", "latency", "census")):
        for repeat in range(plan["repetitions"][mode]):
            for ci, condition in enumerate(conditions):
                variants = condition["variants"]
                for vi, variant in enumerate(variants):
                    cr = (ci - repeat - mi) % len(conditions)
                    vr = (vi - repeat - ci) % len(variants)
                    if (repeat + mi) & 1:
                        vr = len(variants) - 1 - vr
                    job = {k: v for k, v in condition.items() if k not in {"id", "variants"}}
                    job.update(variant)
                    job.update(condition=condition["id"], repeat=repeat, mode=mode,
                               seed=plan["seed_base"] + repeat * plan["seed_stride"])
                    ranked.append(((mi, repeat, cr, vr), job))
    jobs = []
    for ordinal, (_, job) in enumerate(sorted(ranked), 1):
        job["id"] = (f"{ordinal:04d}-{job['mode']}-r{job['repeat']+1}-"
                     f"{job['condition']}-{job['engine']}-{job['policy']}")
        jobs.append(job)
    demand(len(jobs) == plan["expected_processes"] == 342, "process matrix count")
    return jobs


def checksum(key, version, scalar):
    if scalar:
        return (((key << 19) | (key >> 45)) & MASK) ^ version
    byte = (((key * 151) & MASK) + ((version * 17) & MASK)) & MASK
    byte = byte % 251 + 1
    rotated = ((version << 17) | (version >> 47)) & MASK
    return key ^ rotated ^ (byte * 0x0101010101010101)


@lru_cache(maxsize=None)
def logical_oracle(scenario, n, ops, seed, denom, scalar):
    """Replay values/reads, not the Rust validation or storage implementation."""
    result = {"construct": (0, 0), "handle_close_diagnostic": (0, None)}
    if scenario == "sweep":
        removed = len(range(0, n, denom))
        values = {k: int(k % denom == 0) for k in range(n)}
        whole, remainder = divmod(ops, n)
        total = whole * sum(checksum(k, v, scalar) for k, v in values.items())
        total += sum(checksum((i * MULTIPLIER + seed) % n,
                              values[(i * MULTIPLIER + seed) % n], scalar)
                     for i in range(remainder))
        result.update(expiry_fill=(n, n), sweep=(removed, n - removed),
                      refill=(removed, n), post_expiry_read=(total & MASK, n),
                      no_due_sweep=(0, n), final_delete=(n, 0))
        return result
    keep = n // 16
    model = {k: 0 for k in range(n)}

    def read_all(width, address):
        whole, remainder = divmod(ops, width)
        total = whole * sum(checksum(k, v, scalar) for k, v in model.items())
        total += sum(checksum(address((i * MULTIPLIER + seed) % width),
                              model[address((i * MULTIPLIER + seed) % width)], scalar)
                     for i in range(remainder))
        return total & MASK

    def mixed(width, address, base):
        total = 0
        for i in range(ops):
            epoch = i // width
            key = address((i * MULTIPLIER + seed + epoch) % width)
            if i & 1:
                total += checksum(key, model[key], scalar)
            else:
                model[key] = base + epoch
                total += 1
        return total & MASK

    result["grow"] = (n * (n - 1) // 2, n)
    result["peak_read"] = (read_all(n, lambda k: k), n)
    result["peak_mixed50"] = (mixed(n, lambda k: k, 1), n)
    model = {n + k: 2 for k in range(n)}
    result["peak_churn"] = (n, n)
    model = {n + k: 2 for k in range(keep)}
    result["delete_to_trough"] = (n - keep, keep)
    result["maintenance"] = (0, keep)
    result["trough_read"] = (read_all(keep, lambda k: n + k), keep)
    result["trough_mixed50"] = (mixed(keep, lambda k: n + k, 3), keep)
    model.update({2 * n + k: 4 for k in range(n - keep)})
    result["regrow"] = (n - keep, n)
    address = lambda k: n + k if k < keep else 2 * n + k - keep
    result["regrown_read"] = (read_all(n, address), n)
    result["regrown_mixed50"] = (mixed(n, address, 5), n)
    result["final_delete"] = (n, 0)
    return result


def phase_contract(job):
    n, ops, shards = job["n"], job["ops"], job["shards"]
    keep = n // 16
    contract = {
        "clock_control": (ops if job["mode"] == "latency" else 1, 0, "empty_action"),
        "construct": (1, 0, "store_constructor"),
        "handle_close_diagnostic": (1, 0, "handle_drop"),
        "final_delete": (n, n, "remove"),
    }
    if job["scenario"] == "capacity":
        contract.update(grow=(n, n, "insert"), peak_read=(ops, ops, "read"),
            peak_mixed50=(ops, ops, "read_or_replace"), peak_churn=(n, 2*n, "remove_insert_pair"),
            delete_to_trough=(n-keep, n-keep, "remove"),
            maintenance=(1, int(job["policy"] == "shrink"), "whole_store_maintenance"),
            trough_read=(ops, ops, "read"), trough_mixed50=(ops, ops, "read_or_replace"),
            regrow=(n-keep, n-keep, "insert"), regrown_read=(ops, ops, "read"),
            regrown_mixed50=(ops, ops, "read_or_replace"))
    else:
        count = len(range(0, n, job["denom"]))
        contract.update(expiry_fill=(n, n, "insert_until"), sweep=(shards, shards, "one_shard_sweep"),
            refill=(count, count, "insert"), post_expiry_read=(ops, ops, "read"),
            no_due_sweep=(shards, shards, "one_shard_sweep"))
    return contract


def check_histogram(hist, row, latency):
    if not latency:
        demand(hist is None, "non-latency process has histogram")
        return
    demand(hist["n"] == row["calls"] > 0, "histogram sample population")
    bins = hist["bins"]
    demand(bool(bins), "empty latency distribution")
    cumulative, previous, sum_ns = [], -1, 0
    for value, count in bins:
        demand(type(value) is int and value > previous and type(count) is int and count > 0,
               "non-canonical histogram bins")
        previous = value
        cumulative.append((value, count + (cumulative[-1][1] if cumulative else 0)))
        sum_ns += value * count
    demand(cumulative[-1][1] == hist["n"], "histogram sample conservation")
    demand(hist["max_ns"] == bins[-1][0], "histogram maximum")
    demand(sum_ns <= row["wall_ns"], "non-overlapping sample times exceed outer wall")
    gates = [("p50_ns", 1, 2, 2), ("p95_ns", 95, 100, 1000),
             ("p99_ns", 99, 100, 10000), ("p999_ns", 999, 1000, 100000)]
    for name, numerator, denominator, minimum in gates:
        expected = None
        if hist["n"] >= minimum:
            rank = (hist["n"] * numerator + denominator - 1) // denominator
            expected = next(value for value, end in cumulative if end >= rank)
        demand(hist[name] == expected, f"incorrect {name} or sample gate")
    COUNTS["histograms"] += 1
    COUNTS["histogram_samples"] += hist["n"]
    COUNTS["histogram_bins"] += len(bins)


def numeric_metrics(row):
    # Independently traverse only the documented numeric record fields.
    allowed = {"wall_ns", "cpu_ns", "calls", "logical_ops", "allocation",
               "memory", "geometry", "latency"}
    work = [(key, value) for key, value in row.items() if key in allowed]
    result = {}
    while work:
        path, value = work.pop()
        if isinstance(value, dict):
            work.extend((path + "." + key, child) for key, child in value.items() if key != "bins")
        elif type(value) in (int, float):
            result[path] = value
    for denominator in ("calls", "logical_ops"):
        if row.get(denominator, 0) > 0:
            result[f"derived.wall_ns_per_{denominator}"] = row["wall_ns"] / row[denominator]
            result[f"derived.cpu_ns_per_{denominator}"] = row["cpu_ns"] / row[denominator]
    if row.get("logical_ops", 0) > 0 and row["wall_ns"] > 0:
        result["derived.logical_ops_per_second"] = row["logical_ops"] * 1_000_000_000 / row["wall_ns"]
    return result


def distribution(values):
    values = sorted(values)
    n = len(values)
    middle = values[n // 2] if n & 1 else (values[n//2 - 1] + values[n//2]) / 2
    return {"n": n, "min": values[0], "max": values[-1], "median": middle}


def check_rows(rows, job):
    names = CAPACITY if job["scenario"] == "capacity" else SWEEP
    demand(rows[0]["kind"] == "start" and rows[-2]["kind"] == "total", "record order")
    start, total = rows[0], rows[-2]
    phases = [r for r in rows if r["kind"] == "phase"]
    demand(len(rows) == len(names) + 2 and [p["phase"] for p in phases] == names, "phase coverage")
    for key in ("scenario", "engine", "layout", "policy", "n", "shards", "ops", "mode", "seed"):
        demand(start[key] == job[key], f"start metadata {key}")
    demand(start["expiry_denom"] == job["denom"], "expiry denominator")
    demand(start["census_build"] == (job["mode"] == "census"), "census artifact mode")
    contract = phase_contract(job)
    oracle = logical_oracle(job["scenario"], job["n"], job["ops"], job["seed"],
                            job["denom"], job["layout"] == "scalar")
    counted, previous_geometry = [], None
    native_overheads = []
    for p in phases:
        name = p["phase"]
        demand((p["calls"], p["logical_ops"], p["unit"]) == contract[name], f"{name} unit/count")
        demand(type(p["wall_ns"]) is int and p["wall_ns"] >= 0, "wall units")
        demand(type(p["cpu_ns"]) is int and p["cpu_ns"] >= 0, "CPU units")
        expected_checksum = (p["calls"] * (p["calls"] - 1) // 2
                             if name == "clock_control" else oracle[name][0])
        demand(p["checksum"] == expected_checksum & MASK, f"{name} independent logical checksum")
        COUNTS["logical_checksums"] += 1
        check_histogram(p["latency"], p, job["mode"] == "latency")
        geometry = p["geometry"]
        if name not in EXCLUDED:
            demand(geometry["resident"] == oracle[name][1], f"{name} physical residents")
            if job["engine"] != "kevy":
                demand(geometry["insert_capacity_lower_bound"] >= geometry["resident"], "capacity below live")
                demand(geometry["table_allocation_bytes"] >= geometry["resident"] * geometry["record_size"],
                       "table smaller than live inline records")
                if name == "maintenance":
                    demand(previous_geometry is not None, "maintenance has no predecessor")
                    before = previous_geometry["table_allocation_bytes"]
                    after = geometry["table_allocation_bytes"]
                    demand(after <= before if job["policy"] == "shrink" else after == before,
                           "maintenance capacity evolution")
                previous_geometry = geometry
            counted.append(p)
            COUNTS["geometry_states"] += 1
        allocation = p["allocation"]
        demand((allocation is not None) == (job["mode"] == "census"), "allocation-build mismatch")
        if allocation is not None:
            for field in ("allocations", "deallocations", "reallocations", "requested_allocated", "requested_freed"):
                demand(type(allocation[field]) is int and allocation[field] >= 0, f"{name} allocation counter")
            demand(allocation["requested_allocated"] - allocation["requested_freed"]
                   == allocation["phase_live_delta"], f"{name} requested-byte conservation")
            if name != "handle_close_diagnostic":
                demand(allocation["phase_peak_vs_fixtures"] >= allocation["net_live_vs_fixtures"],
                       f"{name} requested peak below final requested live")
            if job["engine"] != "kevy" and geometry is not None:
                payload = {"scalar": 0, "inline4096": 0, "box4096": 4096, "owned64": 64,
                           "bytes64": 128, "bytes4096": 4160}[job["layout"]]
                known = geometry["table_allocation_bytes"] + geometry["resident"] * payload
                demand(allocation["net_live_vs_fixtures"] >= known, f"{name} known ownership footprint")
                native_overheads.append(allocation["net_live_vs_fixtures"] - known)
            COUNTS["allocation_states"] += 1
    demand(total["measured_phases"] == len(counted), "total phase count")
    for field in ("wall_ns", "cpu_ns", "logical_ops"):
        demand(total[field] == sum(p[field] for p in counted), f"total {field}")
        COUNTS["total_equations"] += 1
    if native_overheads:
        # Constant table/shard overhead checks allocator accounting independently
        # of payload lifetime and geometry movement. No RSS equality is assumed.
        demand(len(set(native_overheads)) == 1, "unexplained native census overhead drift")
        COUNTS["native_ownership_ledgers"] += 1
    return [r for r in rows if r["kind"] in {"phase", "total"}]


def verify_source(manifest, require_binaries):
    first, last = manifest["source_before"], manifest["source_after"]
    demand(last["verified_equal"] is True, "runner source verification failed")
    same(last["inputs"], first["inputs"], "before/after source hashes")
    same(last["dependencies"], first["build_receipt"]["dependencies"], "dependency source hashes")
    demand(last["git_head"] == first["git_head"] and last["git_tree"] == first["git_tree"], "source identity changed")
    for path, expected in first["inputs"].items():
        content = subprocess.check_output(["git", "show", first["git_tree"] + ":" + path], cwd=ROOT)
        demand(digest(content) == expected, "frozen source tree bytes: " + path)
    build = first["build_receipt"]
    same(build["source_before"], build["source_after"], "build source bytes")
    demand(build["compiler"].startswith("rustc 1.100.0 "), "compiler version")
    for path, expected in build["source_before"].items():
        demand(first["inputs"][path] == expected, "compiled source differs from campaign source")
    binaries = {}
    for kind, info in build["binaries"].items():
        demand(last["binaries"][kind] == info["sha256"], "ELF before/after")
        path = Path(info["path"])
        binaries[kind] = {"available": path.is_file(), "verified": False, "sha256": info["sha256"]}
        if path.is_file():
            demand(digest(path.read_bytes()) == info["sha256"], "actual ELF hash: " + kind)
            binaries[kind]["verified"] = True
        else:
            demand(not require_binaries, "actual ELF is unavailable: " + kind)
    return binaries


def audit(directory, require_binaries):
    manifest, plan = load(directory / "manifest.json"), load(directory / "plan.json")
    demand(manifest["status"] == "complete", "campaign is incomplete; no acceptance is claimed")
    expected_jobs = independent_schedule(plan)
    same(load(directory / "schedule.json"), expected_jobs, "independent schedule")
    demand(manifest["planned"] == len(manifest["runs"]) == 342, "manifest coverage")
    same([r["job"] for r in manifest["runs"]], expected_jobs, "actual schedule")
    demand(all(r["status"] == "ok" for r in manifest["runs"]), "failed/non-started observations")
    binaries = verify_source(manifest, require_binaries)
    packed_archive = {}
    archive = next((directory / p for p in ("raw.tar.gz", "raw.tar") if (directory / p).is_file()), None)
    if archive:
        with tarfile.open(archive) as stream:
            for member in stream:
                if member.isfile():
                    demand(member.name not in packed_archive, "duplicate raw archive member")
                    packed_archive[member.name] = stream.extractfile(member).read()
    expected_raw, observations = set(), []
    series, runs_by_key = defaultdict(lambda: defaultdict(list)), {}
    vmhwm_regressions = []
    for run, job in zip(manifest["runs"], expected_jobs, strict=True):
        context = job["id"]
        try:
            demand(run["exit_code"] == 0 and run["termination"] is None, "process exit")
            kind = "census" if job["mode"] == "census" else "normal"
            executable = manifest["source_before"]["build_receipt"]["binaries"][kind]["path"]
            argv = ["taskset", "-c", str(plan["cpu"]), executable]
            argv += [str(job[k]) for k in ("scenario", "engine", "layout", "policy", "n",
                                           "shards", "ops", "mode", "seed", "denom")]
            same(run["argv"], argv, "child arguments")
            decoded = {}
            for channel in ("stdout", "stderr"):
                meta = run[channel]
                relative = meta["path"]
                demand(relative not in expected_raw, "duplicate raw stream path")
                expected_raw.add(relative)
                local = directory / relative
                packed = local.read_bytes() if local.is_file() else packed_archive[relative]
                demand(len(packed) == meta["gzip_bytes"] and digest(packed) == meta["gzip_sha256"], "gzip bytes")
                raw = gzip.decompress(packed)
                demand(len(raw) == meta["bytes"] and digest(raw) == meta["sha256"], "uncompressed bytes")
                decoded[channel] = raw
                COUNTS["raw_streams"] += 1
            demand(not decoded["stderr"], "successful run emitted stderr")
            rows = [json.loads(line) for line in decoded["stdout"].splitlines() if line.strip()]
            checked = check_rows(rows, job)
            hwm = [r["memory"]["vmhwm_kib"] for r in checked if r["kind"] == "phase"
                   and r["memory"]["vmhwm_kib"] is not None]
            if any(b < a for a, b in zip(hwm, hwm[1:])):
                vmhwm_regressions.append(context)
            for row in checked:
                phase = row.get("phase", "total")
                metrics = numeric_metrics(row)
                key = (job["condition"], job["engine"], job["policy"], job["mode"], phase)
                for name, value in metrics.items():
                    series[key][name].append(value)
                paired_key = (*key, job["repeat"])
                demand(paired_key not in runs_by_key, "duplicate summary observation")
                runs_by_key[paired_key] = metrics
                observations.append({"job":context,"condition":job["condition"],"engine":job["engine"],
                    "policy":job["policy"],"mode":job["mode"],"repeat":job["repeat"],"seed":job["seed"],
                    "phase":phase,"unit":row.get("unit", "mixed lifecycle"),"metrics":metrics})
        except Exception as error:
            raise AssertionError(context + ": " + str(error)) from error
    actual_raw = {str(p.relative_to(directory)) for p in (directory / "raw").rglob("*") if p.is_file()}
    actual_raw.update(packed_archive)
    demand(actual_raw == expected_raw and len(expected_raw) == 684, "complete raw stream set")
    observations_present = has_document(directory / "observations.json")
    if observations_present:
        same(load(directory / "observations.json"), observations, "observation projection")
    summary = load(directory / "summary.json")
    demand(summary["campaign_status"] == "complete" and summary["planned"] == summary["ok"] == 342
           and summary["failed"] == summary["not_started"] == 0, "summary status")
    demand(summary["scope"] == plan["scope"] and summary["total_contract"] == plan["total_contract"], "summary scope")
    expected_cells = {}
    for key, fields in series.items():
        expected_cells[key] = {metric: distribution(values) for metric, values in fields.items()}
    actual_cells = {}
    for cell in summary["cells"]:
        key = tuple(cell[k] for k in ("condition", "engine", "policy", "mode", "phase"))
        demand(key not in actual_cells, "duplicate summary cell")
        actual_cells[key] = cell["metrics"]
    same(actual_cells, expected_cells, "summary arithmetic")
    expected_pairs = {}
    for condition in plan["conditions"]:
        variants = [tuple(v[k] for k in ("engine", "policy")) for v in condition["variants"]]
        comparisons = {(variants[0], target) for target in variants[1:]}
        if ("q8", "shrink") in variants:
            comparisons.add((("q8", "retain"), ("q8", "shrink")))
        for reference, target in comparisons:
            for mode, repeats in plan["repetitions"].items():
                for phase in (CAPACITY if condition["scenario"] == "capacity" else SWEEP) + ["total"]:
                    ratios = defaultdict(list)
                    for repeat in range(repeats):
                        left = runs_by_key[(condition["id"], *reference, mode, phase, repeat)]
                        right = runs_by_key[(condition["id"], *target, mode, phase, repeat)]
                        for metric in set(left).intersection(right):
                            if left[metric] != 0:
                                ratios[metric].append(right[metric] / left[metric])
                    if ratios:
                        expected_pairs[(condition["id"], reference, target, mode, phase)] = {
                            metric: dict(distribution(values), below_one=sum(v < 1 for v in values),
                                         equal_one=sum(v == 1 for v in values), above_one=sum(v > 1 for v in values))
                            for metric, values in ratios.items()}
    actual_pairs = {}
    for pair in summary["paired"]:
        key = (pair["condition"], tuple(pair["reference"]), tuple(pair["candidate"]), pair["mode"], pair["phase"])
        demand(key not in actual_pairs, "duplicate paired cell")
        actual_pairs[key] = pair["candidate_over_reference"]
    same(actual_pairs, expected_pairs, "paired arithmetic")
    demand(manifest["wall_seconds"] >= manifest["queued_seconds"] >= 0, "queue accounting")
    same(manifest["active_seconds"], max(0, manifest["wall_seconds"] - manifest["queued_seconds"]), "active budget accounting")
    return {"schema":1,"status":"passed","reviewer":"/root/experiment_review",
        "independent_of_runner":True,"source_tree":manifest["source_before"]["git_tree"],
        "processes":342,"observations":len(observations),"summary_cells":len(actual_cells),
        "paired_cells":len(actual_pairs),"checks":dict(COUNTS),"binaries":binaries,
        "vmhwm_regressions_preserved":vmhwm_regressions,
        "observations_file_verified":observations_present,
        "observations_reconstructed_from_raw":True,
        "artifact_sha256":{name:digest(document_bytes(directory/name)) for name in
            ("manifest.json","plan.json","schedule.json","observations.json","summary.json")
            if has_document(directory/name)},
        "archive_sha256":digest(archive.read_bytes()) if archive else None,
        "limits":["Source/model consistency is not a concurrent linearizability proof.",
                  "RSS/PSS and mapped reservations are not allocator fragmentation or equivalent synchronous close.",
                  "No durability, physical-isolation, PMU or service-tail superiority is inferred."]}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("campaign", type=Path)
    parser.add_argument("--output", type=Path)
    parser.add_argument("--require-binaries", action="store_true")
    args = parser.parse_args()
    try:
        report = audit(args.campaign.resolve(), args.require_binaries)
    except Exception as error:
        report = {"schema":1,"status":"failed","error":f"{type(error).__name__}: {error}","checks":dict(COUNTS)}
    text = json.dumps(report, indent=2, ensure_ascii=False) + "\n"
    if args.output:
        args.output.write_text(text)
    print(text, end="")
    return 0 if report["status"] == "passed" else 1


if __name__ == "__main__":
    raise SystemExit(main())
