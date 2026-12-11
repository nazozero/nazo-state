#!/usr/bin/env python3
"""Independently inspect attempt 1 ZIP bytes; no harness import/build/service/perf."""
from __future__ import annotations

import argparse
import csv
from collections import Counter, defaultdict
from datetime import datetime
import hashlib
import io
import json
import math
from pathlib import Path
import random
import statistics
import subprocess
import zipfile

BASE = "b266f875110e982443b9a03512973e52739253b2"
TREE = "fdb8ed7628d349d3f605cf721b0860a52cf4f99a"
HEAD = "c952d6644c62ab1b317c27859aa894448fc99dc4"
ZIP_SHA = "3ca62aa59efdee1d5200c7769a5e027eb1a73915a92756c478464c89bcfc6550"
ZIP_BYTES = 32856925
EMPTY_SHA = hashlib.sha256(b"").hexdigest()
LOCAL = ["probabilistic", "timeseries", "vector"]
CORE_LOCAL = ["fixed-clock", "json", "key-watch", "persistence", *LOCAL[:1], "search", *LOCAL[1:]]
FEATURES = {
    "full": {"core": sorted([*CORE_LOCAL, "replication"]),
             "service": sorted([*LOCAL, "cluster", "default", "replication", "sentinel"])},
    "reduced": {"core": CORE_LOCAL, "service": LOCAL},
}
PROFILE = {"CARGO_PROFILE_RELEASE_OPT_LEVEL": "3", "CARGO_PROFILE_RELEASE_LTO": "off",
           "CARGO_PROFILE_RELEASE_DEBUG": "0", "CARGO_PROFILE_RELEASE_CODEGEN_UNITS": "128",
           "CARGO_BUILD_JOBS": "2", "CARGO_INCREMENTAL": "0"}
METRICS = ("commands_per_second", "cpu_ns_per_command", "p99_us", "rss_kib", "pss_kib")
BOUNDS = {"commands_per_second": [0.95, 1.05], "cpu_ns_per_command": [0.95, 1.05],
          "p99_us": [0.85, 1.15]}
CHECKS = Counter()


def check(value, label, category="raw"):
    if not value:
        raise AssertionError(label)
    CHECKS[category] += 1


def same(actual, expected, label, category="recompute"):
    if isinstance(actual, (float, int)) and not isinstance(actual, bool):
        ok = isinstance(expected, (float, int)) and math.isfinite(actual) and math.isfinite(expected)
        ok = ok and math.isclose(actual, expected, rel_tol=1e-12, abs_tol=1e-9)
    else:
        ok = actual == expected
    check(ok, f"{label}: {actual!r} != {expected!r}", category)


def sha(data):
    return hashlib.sha256(data).hexdigest()


def quantile(hist, percent):
    target = (sum(hist.values()) * percent + 99) // 100
    cumulative = 0
    for ns, count in sorted(hist.items()):
        cumulative += count
        if cumulative >= target:
            return ns / 1000
    raise AssertionError("empty histogram")


def histogram(data, label):
    pairs = [tuple(map(int, line.split())) for line in data.decode().splitlines()]
    check(bool(pairs) and all(len(p) == 2 and p[0] >= 0 and p[1] > 0 for p in pairs),
          "valid positive histogram: " + label, "histogram")
    result = Counter()
    for ns, count in pairs:
        result[ns] += count
    return result


def open_archive(path):
    if path.suffix == ".json":
        manifest = json.loads(path.read_text())
        parts = []
        for part in manifest["parts"]:
            data = (path.parent / part["name"]).read_bytes()
            check(len(data) == part["bytes"] and sha(data) == part["sha256"],
                  "original ZIP chunk " + part["name"], "archive")
            parts.append(data)
        raw = b"".join(parts)
    else:
        raw = path.read_bytes()
    check(len(raw) == ZIP_BYTES and sha(raw) == ZIP_SHA, "exact original GitHub ZIP", "archive")
    return zipfile.ZipFile(io.BytesIO(raw))


def expected_schedule():
    rng = random.Random(15820261211)
    result = []
    for stage, arms in (("aa", (("A1", "baseline"), ("A2", "baseline"))),
                        ("ab", (("A", "baseline"), ("B", "candidate")))):
        for block in range(6):
            cases = [(0, "get", 1), (1, "get", 4), (2, "mixed50", 1), (3, "mixed50", 4)]
            rng.shuffle(cases)
            for ordinal, workload, clients in cases:
                ordered = arms if (ordinal + block) % 2 == 0 else arms[::-1]
                for position, (arm, role) in enumerate(ordered):
                    name = f"{stage}-b{block:02d}-standalone-{workload}-c{clients}-p{position}-{arm}"
                    result.append(dict(stage=stage, block=block, surface="standalone", workload=workload,
                                       clients=clients, position=position, arm=arm, binary_role=role, name=name))
    return result


def review(z, repo):
    names = z.namelist()
    check(len(names) == len(set(names)) == 787, "exact unique ZIP members", "archive")
    check(all(not Path(n).is_absolute() and ".." not in Path(n).parts for n in names),
          "safe member names", "archive")
    names = set(names)
    read = z.read
    obj = lambda name: json.loads(read(name))
    inventory = obj("file-hashes.json")["files"]
    check(names - inventory.keys() == {"file-hashes.json"}, "only inventory is self-excluded", "archive")
    missing_dependencies = sorted(inventory.keys() - names)
    check(len(missing_dependencies) == 276 and all(
        n.startswith(("builds/full/deps/", "builds/reduced/deps/")) for n in missing_dependencies),
        "only 276 declared dependency files were omitted by uploader", "archive")
    for name in sorted(names - {"file-hashes.json"}):
        h = hashlib.sha256()
        size = 0
        with z.open(name) as stream:
            while data := stream.read(1024 * 1024):
                h.update(data)
                size += len(data)
        check(size == inventory[name]["bytes"] and h.hexdigest() == inventory[name]["sha256"],
              "actual member bytes: " + name, "archive")

    orch = obj("orchestration.json")
    check(orch["harness_source"] == [HEAD, "2cac90f3fbc564ef9a9585aecff6fd1ecfc9b042"],
          "published harness commit/tree", "identity")
    check(orch["run"]["id"] == "48788762120" and orch["run"]["attempt"] == "1"
          and orch["run"]["sha"] == HEAD, "exact attempt identity", "identity")
    steps = orch["steps"]
    check(len(steps) == 15 and all(s["complete"] and s["exit_code"] == 0 for s in steps[:14])
          and steps[14]["label"] == "paired-aa6-then-ab6" and steps[14]["exit_code"] == 1
          and not steps[14]["complete"] and not orch["complete"], "first failed step is measurement AA gate", "identity")
    for step in steps:
        for channel in ("stdout", "stderr"):
            name = "steps/" + Path(step[channel]).name
            check(sha(read(name)) == step[channel + "_sha256"], "step original log: " + name, "identity")
    static = obj("static-checks.json")
    check(static["successful"] and static["tests_run"] == 30 and static["failures"] == static["errors"] == 0,
          "actual initial static 30/30", "identity")
    check("A/A validity gate failed; no A/B cell was started" in
          read("steps/14-paired-aa6-then-ab6.stderr.log").decode(), "actual final exception", "identity")
    check(read("steps/02-source-head.stdout.log").decode().strip() == BASE
          and read("steps/03-source-status.stdout.log") == read("steps/12-final-source-status.stdout.log") == b"",
          "measured source HEAD and pre/post clean status", "identity")
    inputs = obj("inputs.json")
    for name, expected in inputs.items():
        check(sha(read("inputs/" + name)) == expected, "frozen harness input " + name, "identity")
    manifests = {arm: obj(f"builds/{arm}/manifest.json") for arm in ("full", "reduced")}
    external = {}
    builds = {}
    for arm, m in manifests.items():
        check(m["schema"] == "pr158-session-f-modularity-build-v1" and m["capability_arm"] == arm,
              "build schema/arm " + arm, "identity")
        check(m["head"] == BASE and m["head_tree"] == TREE and m["complete"] and m["sources_unchanged"]
              and m["source_status_clean"] and m["exit_code"] == 0 and m["source_diff_sha256"] == EMPTY_SHA,
              "clean same frozen source, successful build " + arm, "identity")
        check(all(m["environment"].get(k) == v for k, v in PROFILE.items()),
              "O3/off/debug0/globalCGU128/jobs2/incremental0 " + arm, "identity")
        check(set(m["environment"]) == set(PROFILE) | {"CARGO_TARGET_DIR"}, "no extra recorded profile override " + arm, "identity")
        command = ["build", "--offline", "--locked", "--release", "--message-format=json-render-diagnostics",
                   "-p", "nazo-state-server", "--bin", "nazo-state-server"]
        if arm == "reduced":
            command += ["--no-default-features", "--features", "vector,timeseries,probabilistic"]
        check(Path(m["command"][0]).name == "cargo" and m["command"][1:] == command,
              "exact build CLI " + arm, "identity")
        messages_bytes = read(f"builds/{arm}/build.jsonl")
        check(sha(messages_bytes) == m["cargo_messages_sha256"], "original Cargo JSON " + arm, "identity")
        messages = [json.loads(line) for line in messages_bytes.decode().splitlines()]
        check(any(message.get("reason") == "build-finished" and message["success"] for message in messages),
              "Cargo build-finished success " + arm, "identity")
        artifacts = [message for message in messages if message.get("reason") == "compiler-artifact"]
        selected = [a for a in artifacts if a["target"]["name"] in ("nazo_state", "nazo_state_server", "nazo-state-server")]
        check(selected == m["artifacts"] and len(selected) == 3, "three actual production artifacts " + arm, "identity")
        for target, kind, feature_kind in (("nazo_state", "lib", "core"), ("nazo_state_server", "lib", "service"),
                                            ("nazo-state-server", "bin", "service")):
            matches = [a for a in selected if a["target"]["name"] == target and a["target"]["kind"] == [kind]]
            check(len(matches) == 1, "unique production target " + arm + " " + target, "identity")
            a = matches[0]
            check(a["features"] == FEATURES[arm][feature_kind], "actual feature union " + arm + " " + target, "identity")
            check(a["profile"] == {"opt_level": "3", "debuginfo": 0, "debug_assertions": False,
                                  "overflow_checks": False, "test": False} and a["target"]["edition"] == "2024",
                  "actual production profile " + arm + " " + target, "identity")
        own_packages = {a["package_id"] for a in selected}
        deps = sorted([dict(package_id=a["package_id"], target=a["target"]["name"], kind=a["target"]["kind"],
                            features=sorted(a["features"]), profile=a["profile"])
                       for a in artifacts if a["package_id"] not in own_packages],
                      key=lambda a: json.dumps(a, sort_keys=True))
        check(deps == m["dependency_artifacts"], "actual nonproduct artifact metadata " + arm, "identity")
        output_names = {Path(m[role]["path"]).name for role in ("core_rlib", "service_rlib")}
        external[arm] = {name: value for name, value in m["frozen_dependencies"].items() if name not in output_names}
        check(len(output_names) == 2, "only core and service output libraries vary " + arm, "identity")
        for role in ("core_rlib", "service_rlib"):
            name = Path(m[role]["path"]).name
            check(m["frozen_dependencies"][name] == m[role]["sha256"]
                  == inventory[f"builds/{arm}/deps/{name}"]["sha256"], "omitted product library receipt binding " + arm + role, "identity")
        for name, value in m["frozen_dependencies"].items():
            check(inventory[f"builds/{arm}/deps/{name}"]["sha256"] == value, "omitted dependency receipt " + arm + " " + name, "identity")
        check(inventory[f"builds/{arm}/server"]["sha256"] == m["server"]["sha256"],
              "actually retained and rehashed service ELF " + arm, "identity")
        builds[arm] = {"head": m["head"], "tree": m["head_tree"], "source_paths": len(m["source_sha256"]),
                       "features": FEATURES[arm], "profile": m["environment"], "server": m["server"],
                       "server_bytes": inventory[f"builds/{arm}/server"]["bytes"],
                       "frozen_dependencies": len(m["frozen_dependencies"]),
                       "elapsed_seconds": m["elapsed_seconds"]}
    a, b = manifests["full"], manifests["reduced"]
    for field in ("source_sha256", "repo", "rustc", "environment", "boot_id", "dependency_artifacts"):
        check(a[field] == b[field], "same-source build equality: " + field, "identity")
    check(len(a["source_sha256"]) == 529 and external["full"] == external["reduced"],
          "529 equal source hashes and all other dependency byte receipts equal", "identity")
    check(steps[10]["ended_utc"] <= steps[11]["started_utc"] < steps[11]["ended_utc"]
          <= steps[13]["started_utc"] < steps[14]["started_utc"], "serial build/wire/measurement intervals", "identity")
    wire = obj("wire/receipt.json")
    check(wire["complete"] and wire["exit_code"] == 0 and wire["source_unchanged"]
          and wire["source"]["sha256"] == "3be5ffcced64ad4b5386924b9023aabd701e679c8fb6e98f8ebab8a545e478c6",
          "actual shared std wire build", "identity")
    check(wire["binary"]["sha256"] == inventory["wire/wire-driver"]["sha256"], "actual rehashed shared wire ELF", "identity")
    check(wire["rustc"] == a["rustc"], "shared actual compiler identity", "identity")
    preflight = obj("preflight-contracts.json")
    check(preflight["passed"] is True, "completed runtime preflight", "identity")
    for role, arm in (("baseline", "full"), ("candidate", "reduced")):
        identity = preflight["identities"][role]
        check(identity["receipt"] == manifests[arm]
              and identity["receipt_sha256"] == sha(read(f"builds/{arm}/manifest.json"))
              and identity["sha256"] == manifests[arm]["server"]["sha256"], "preflight original receipt binding " + role, "identity")
        expected = {str(Path(manifests[arm]["dependency_directory"]) / name): value
                    for name, value in manifests[arm]["frozen_dependencies"].items()}
        check(identity["verified_dependency_files"] == expected, "CI rehash receipts for omitted dependencies " + role, "identity")

    metadata = obj("measurement/metadata.json")
    schedule = expected_schedule()
    check(metadata["schedule"] == schedule and len(schedule) == 96, "frozen randomized case/balanced order schedule", "schedule")
    rows = [json.loads(line) for line in read("measurement/runs.jsonl").decode().splitlines()]
    check(len(rows) == 48 and [row["name"] for row in rows] == [cell["name"] for cell in schedule[:48]],
          "exact AA prefix of 48 completed cells", "schedule")
    check(not any(name.startswith("measurement/ab-") for name in names)
          and metadata["failure"]["completed_cells"] == 48 and not metadata["complete"],
          "all 48 AB cells absent because AA gate stopped before first AB", "schedule")
    check(metadata["aa_gate"]["state"] == "failed" and metadata["aa_gate"]["inclusive_bounds"] == BOUNDS,
          "unchanged frozen AA thresholds", "schedule")
    check(metadata["cpu_masks"] == {"owner": [0], "peer": [1], "client": [2, 3]}
          and metadata["cpu_placement"]["client_assignments"]["4"]["logical_cpus"] == [2, 3, 2, 3],
          "actual constrained runner affinity", "schedule")
    cell_results = []
    pids, ports = set(), set()
    for row, planned in zip(rows, schedule):
        prefix = "measurement/" + row["name"] + "/"
        check(obj(prefix + "result.json") == row and all(row[k] == v for k, v in planned.items()),
              "result/log/schedule match " + row["name"], "schedule")
        n = row["clients"]
        processes, drivers = obj(prefix + "processes.json"), obj(prefix + "drivers.json")
        events, samples = obj(prefix + "driver-events.json"), obj(prefix + "process-samples.json")
        check(len(processes) == 1 and len(drivers) == n and len(events) == 3 * n,
              "actual server/client/event counts " + row["name"], "cell")
        process = processes[0]
        check(process["command"] == [a["server"]["path"], f"127.0.0.1:{row['owner_port']}", "128"]
              and process["cpus"] == [0] and process["bus"] is None and process["owner"]
              and process["pid"] not in pids and process["port"] not in ports,
              "new serial full server, capacity and unique port " + row["name"], "cell")
        pids.add(process["pid"]); ports.add(process["port"])
        check(row["mode"] == "memory" and row["surface"] == "standalone"
              and row["binary_sha256"] == a["server"]["sha256"] and row["pipeline"] == 16
              and row["keys_per_client"] == 64 and row["value_bytes"] == 32,
              "actual measured fixture identity " + row["name"], "cell")
        capacity = obj(prefix + "connection-capacity.json")
        check(capacity["complete"] and capacity["all_opened_connections_closed"]
              and capacity["expected_maxclients"] == 128 and capacity["simultaneous_connections_per_node"] == 5
              and capacity["ping_rounds"] == 2 and len(capacity["nodes"]) == 1,
              "capacity precheck complete " + row["name"], "cell")
        cp = capacity["nodes"][0]
        check(len(cp["connections"]) == 5 and all(c["opened"] and c["closed"] for c in cp["connections"])
              and cp["requests"][0]["reply"] == ["*", [["$", "6d6178636c69656e7473"], ["$", "313238"]]]
              and len(cp["requests"]) == 11 and all(r["reply"] == ["+", "PONG"] for r in cp["requests"][1:]),
              "real CONFIG/10 PING replies " + row["name"], "cell")
        ready, measured, final = events[:n], events[n:2*n], events[2*n:]
        check(all(e["client"] == i and e["value"] == {"phase": "ready"} for i, e in enumerate(ready))
              and all(e["client"] == i and e["value"] == {"phase": "measured"} for i, e in enumerate(measured))
              and all(e["client"] == i for i, e in enumerate(final)), "ordered actual driver barriers " + row["name"], "timing")
        check(len(samples["before"]) == len(samples["after"]) == 1, "one service CPU sample pair", "timing")
        before, after = samples["before"][0], samples["after"][0]
        release, released, end = (samples[k] for k in ("release_begin_monotonic_ns", "release_end_monotonic_ns",
                                                     "measured_barriers_observed_monotonic_ns"))
        timeline = [ready[-1]["monotonic_ns"], before["sample_begin_monotonic_ns"], before["sample_end_monotonic_ns"],
                    release, released, measured[0]["monotonic_ns"], measured[-1]["monotonic_ns"], end,
                    after["sample_begin_monotonic_ns"], after["sample_end_monotonic_ns"], final[0]["monotonic_ns"]]
        check(timeline == sorted(timeline), "preparation and final verification outside measured CPU window " + row["name"], "timing")
        check(capacity["ended_utc"] <= ready[0]["observed_utc"], "capacity closes before ready " + row["name"], "timing")
        check(before["pid"] == after["pid"] == process["pid"] and after["cpu_ns"] >= before["cpu_ns"],
              "stable service PID and monotonic CPU " + row["name"], "timing")
        pooled = Counter()
        finals = []
        for i, event in enumerate(final):
            f = event["value"]
            driver = drivers[i]
            check(driver["client"] == i and driver["command"] == [wire["binary"]["path"], "tcp", str(row["owner_port"]),
                                                                row["workload"], "1000"]
                  and driver["cpus"] == [[2], [3]][i % 2], "actual client command/affinity", "cell")
            env = driver["environment"]
            check(all(env.get(k) == v for k, v in {"BATCH_LIMIT": "1000000", "KEYS": "64", "KEY_BYTES": "8",
                  "MAX_MS": "5000", "MIN_BATCHES": str(1000 // n), "PIPELINE": "16", "RESIDENT_KEYS": "64",
                  "VALUE_BYTES": "32", "OWNER": "{f-bench}:c" + str(i) + ":"}.items()), "actual client frozen budget", "cell")
            hist = histogram(read(prefix + f"client-{i}.hist"), row["name"] + "/" + str(i))
            check(sum(hist.values()) == f["batches"] and f["commands"] == f["batches"] * 16
                  and f["batches"] >= 1000 // n and 1 <= f["seconds"] <= 5 and f["minimum_batches_met"]
                  and f["final_state_verified"] and not f["debug_assertions"], "actual final sample minimum/correctness", "histogram")
            same(quantile(hist, 50), f["p50_us"], "client raw P50")
            same(quantile(hist, 99), f["p99_us"], "client raw P99")
            same(f["commands"] / f["seconds"], f["commands_per_second"], "client throughput")
            pooled.update(hist); finals.append(f)
        check(pooled == histogram(read(prefix + "pooled.hist"), row["name"] + "/pooled"),
              "exact pooled histogram equals sum of all raw clients", "histogram")
        commands, batches = sum(f["commands"] for f in finals), sum(f["batches"] for f in finals)
        wall = (end - release) / 1e9
        seconds = finals[0]["seconds"] if n == 1 else wall
        derived = dict(commands=commands, batches=batches, seconds=seconds, barrier_wall_seconds=wall,
                       commands_per_second=commands / seconds, barrier_wall_commands_per_second=commands / wall,
                       p50_us=quantile(pooled, 50), p99_us=quantile(pooled, 99),
                       cpu_ns_per_command=(after["cpu_ns"] - before["cpu_ns"]) / commands,
                       rss_kib=after["rss_kib"], pss_kib=after["pss_kib"], release_skew_ns=released-release)
        for key, value in derived.items():
            same(value, row[key], "cell raw " + key)
        same(derived["cpu_ns_per_command"], row["owner_cpu_ns_per_command"], "owner CPU")
        same(derived["rss_kib"], row["owner_rss_kib"], "owner RSS")
        same(derived["pss_kib"], row["owner_pss_kib"], "owner PSS")
        check(row["per_client"] == finals and row["reportable"] and row["final_state_verified"],
              "all actual final values retained, no partial/zero-match cell", "cell")
        node = row["per_node"][0]
        same(after["cpu_ns"] - before["cpu_ns"], node["cpu_total_ns"], "per-node CPU delta")
        same((after["sample_begin_monotonic_ns"]-before["sample_begin_monotonic_ns"])/1e9,
             node["cpu_sample_window_seconds"], "per-node CPU sample window")
        prepared = (datetime.fromisoformat(ready[-1]["observed_utc"])-datetime.fromisoformat(row["started_utc"])).total_seconds()
        cell_results.append({**planned, **derived, "started_utc": row["started_utc"], "ended_utc": row["ended_utc"],
                             "pid": process["pid"], "port": process["port"], "setup_to_ready_seconds": prepared,
                             "cpu_sample_window_seconds": node["cpu_sample_window_seconds"],
                             "client_seconds": [f["seconds"] for f in finals],
                             "client_batches": [f["batches"] for f in finals],
                             "client_p99_us": [f["p99_us"] for f in finals],
                             "first_to_last_measured_barrier_us": (measured[-1]["monotonic_ns"]-measured[0]["monotonic_ns"])/1000})
    check(all(left["ended_utc"] < right["started_utc"] for left, right in zip(rows, rows[1:])),
          "serial cell recorded time intervals", "timing")
    grouped = defaultdict(dict)
    for row in cell_results:
        grouped[(row["workload"], row["clients"], row["block"])][row["arm"]] = row
    comparisons, order_diagnostics, calculated_gates = [], [], []
    recorded_summary = {(r["workload"], r["clients"]): r for r in obj("measurement/summary.json")["comparisons"]}
    recorded_gate = obj("measurement/aa-gate.json")
    original_cases = {(r["workload"], r["clients"]): r for r in recorded_gate["cases"]}
    for workload, clients in (("get", 1), ("get", 4), ("mixed50", 1), ("mixed50", 4)):
        metrics, gates = {}, {}
        for metric in METRICS:
            pairs = []
            chronological = []
            for block in range(6):
                arms = grouped[(workload, clients, block)]
                check(set(arms) == {"A1", "A2"}, "complete exact AA pair", "pair")
                left, right = arms["A1"][metric], arms["A2"][metric]
                ratio = right / left
                first, second = sorted(arms.values(), key=lambda row: row["position"])
                pairs.append(dict(block=block, left=left, right=right, ratio=ratio,
                                  percent_change=(ratio-1)*100, first_arm=first["arm"]))
                chronological.append(second[metric] / first[metric])
            changes = [pair["percent_change"] for pair in pairs]
            metrics[metric] = dict(pairs=pairs, median_paired_ratio=statistics.median(p["ratio"] for p in pairs),
                                   median_percent_change=statistics.median(changes), min_percent_change=min(changes),
                                   max_percent_change=max(changes), max_absolute_percent_change=max(map(abs, changes)),
                                   chronological_second_over_first=chronological,
                                   median_chronological_second_over_first=statistics.median(chronological))
            original = recorded_summary[(workload, clients)]["metrics"][metric]
            for actual, recorded in zip(pairs, original["pairs"]):
                for key in ("block", "left", "right", "ratio", "percent_change"):
                    same(actual[key], recorded[key], "original pair summary " + metric)
            for key in ("median_percent_change", "min_percent_change", "max_percent_change", "max_absolute_percent_change"):
                same(metrics[metric][key], original[key], "original descriptive summary " + metric)
            if metric in BOUNDS:
                median = metrics[metric]["median_paired_ratio"]
                gates[metric] = dict(median_paired_ratio=median, inclusive_bounds=BOUNDS[metric],
                                     passed=BOUNDS[metric][0] <= median <= BOUNDS[metric][1])
                recorded = original_cases[(workload, clients)]["gates"][metric]
                for key, value in gates[metric].items():
                    same(value, recorded[key], "original AA gate " + metric)
        comparisons.append(dict(stage="aa", surface="standalone", workload=workload, clients=clients, metrics=metrics))
        calculated_gates.append(dict(workload=workload, clients=clients, gates=gates,
                                     passed=all(g["passed"] for g in gates.values())))
        order_diagnostics.append(dict(workload=workload, clients=clients,
            second_over_first={metric: {"ratios": metrics[metric]["chronological_second_over_first"],
                                       "median": metrics[metric]["median_chronological_second_over_first"]} for metric in METRICS}))
    failed = [(case["workload"], case["clients"], metric) for case in calculated_gates
              for metric, gate in case["gates"].items() if not gate["passed"]]
    check(failed == [("mixed50", 4, "p99_us")] and not recorded_gate["passed"] and not recorded_gate["errors"],
          "independently reproduced sole real gate failure", "gate")
    if repo:
        def git(*parts):
            return subprocess.check_output(["git", "-C", str(repo), *parts])
        check(git("rev-parse", BASE + "^{tree}").decode().strip() == TREE, "actual Git source tree", "git")
        paths = sorted(a["source_sha256"])
        data = subprocess.run(["git", "-C", str(repo), "cat-file", "--batch"],
                              input="".join(BASE + ":" + name + "\n" for name in paths).encode(),
                              stdout=subprocess.PIPE, check=True).stdout
        offset = 0
        for path in paths:
            newline = data.index(b"\n", offset)
            _object_id, kind, size_text = data[offset:newline].split()
            size = int(size_text); offset = newline + 1
            blob = data[offset:offset+size]; offset += size + 1
            check(kind == b"blob" and sha(blob) == a["source_sha256"][path], "actual measured Git source " + path, "git")
        check(offset == len(data), "complete Git source stream", "git")
        for name, expected in inputs.items():
            path = ".github/workflows/" + name if name.endswith(".yml") else "tools/research/pr158_session_f_modularity_perf/" + name
            check(sha(git("show", HEAD + ":" + path)) == expected, "actual published harness input " + name, "git")
    return {
        "audit_passed": True, "experiment_passed": False, "run_id": 48788762120, "attempt": 1,
        "harness_head": HEAD, "measurement_source": BASE, "archive_sha256": ZIP_SHA,
        "checks": sum(CHECKS.values()), "checks_by_category": dict(CHECKS),
        "static_tests": static, "builds": builds, "git_object_crosscheck": bool(repo),
        "counts": {"planned_cells": 96, "completed_cells": 48, "aa_cells": 48, "ab_cells": 0,
                   "missing_ab_cells": 48, "driver_finals": sum(r["clients"] for r in rows),
                   "pooled_batch_samples": sum(r["batches"] for r in cell_results),
                   "commands": sum(r["commands"] for r in cell_results), "raw_members": len(names),
                   "raw_member_bytes": sum(i.file_size for i in z.infolist()),
                   "omitted_dependency_files": len(missing_dependencies)},
        "missing_cells": schedule[48:], "gates": calculated_gates, "failed_gates": failed,
        "comparisons": comparisons, "order_diagnostics": order_diagnostics, "cells": cell_results,
        "runner": {k: metadata[k] for k in ("cpu_masks", "cpu_placement", "cpu_siblings", "original_affinity", "platform")},
        "boundaries": [
            "AA gate failed; none of the 48 planned AB cells started. No capability on/off effect can be estimated.",
            "All 787 uploaded original members, including both service ELFs and the shared wire ELF, were retained and rehashed.",
            "276 dependency binaries were omitted by the CI uploader; their receipts, original Cargo metadata and inventory agree, but offline bytes cannot be rehashed.",
            "Latency is closed-loop whole-P16-batch nearest-rank pooled histogram upper bound, without coordinated-omission correction.",
            "RSS/PSS are service process endpoints before final-state verification, not steady-state allocation or peak-memory measurements.",
            "CPU model/topology and one initial root cgroup cumulative snapshot exist; no CPU frequency/steal/load timeline was collected.",
            "Serial recorded cell intervals and retained cleanup code are not an independent after-run process census.",
            "No original harness function is imported, no compiler/service/performance experiment is run by this review.",
        ],
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    root = Path(__file__).resolve().parent
    parser.add_argument("--archive", type=Path, default=root / "raw/original.zip")
    parser.add_argument("--repo", type=Path)
    parser.add_argument("--output", type=Path, default=root / "audit-result.json")
    args = parser.parse_args()
    with open_archive(args.archive) as archive:
        result = review(archive, args.repo)
    args.output.write_text(json.dumps(result, ensure_ascii=False, indent=2) + "\n")
    csv_path = args.output.with_name("cells.csv")
    fields = [k for k, v in result["cells"][0].items() if not isinstance(v, (list, dict))]
    with csv_path.open("w", newline="") as stream:
        writer = csv.DictWriter(stream, fieldnames=fields, extrasaction="ignore")
        writer.writeheader(); writer.writerows(result["cells"])
    print(json.dumps({k: result[k] for k in ("audit_passed", "experiment_passed", "checks", "checks_by_category", "counts", "failed_gates")}, ensure_ascii=False))


if __name__ == "__main__":
    main()
