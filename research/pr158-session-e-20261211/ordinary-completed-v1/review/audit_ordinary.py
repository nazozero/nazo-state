#!/usr/bin/env python3
"""Offline ordinary-study audit. Reads ZIP members; never imports a harness or runs products."""
import argparse
import hashlib
import json
import math
from pathlib import Path
import re
import shlex
import statistics
import sys
import traceback
import zipfile

PRODUCT = "ef94acbc0f3a0d877c6518db33ef724d8eb6852d"
TREE = "adcdbbdbd9aa36ae2e1d33cf00f6e5be37bd0410"
CORE = sorted("fixed-clock json key-watch persistence probabilistic search timeseries vector".split())
REDUCED = sorted(set(CORE) - {"json", "search"})
SERVICE_FULL = sorted("default json probabilistic search sentinel timeseries vector".split())
SERVICE_REDUCED = sorted("probabilistic sentinel timeseries vector".split())
PROFILE = {"name": "release", "opt_level": 3, "debug": 0, "lto": "off", "codegen_units": 128,
           "jobs": 2, "incremental": False, "debug_assertions": False, "overflow_checks": False}
CARGO_PROFILE = {"opt_level": "3", "debuginfo": 0, "debug_assertions": False,
                 "overflow_checks": False, "test": False}
BOUNDS = {"ops_per_second": [0.95, 1.05], "cpu_ns_per_op": [0.95, 1.05], "p99_ns": [0.85, 1.15]}
CASES = [f"ordinary-{surface}-{mode}" for mode in ("get", "mixed") for surface in ("native", "embedded", "tcp")]
STAGES = [f"{contrast}-{stage}" for contrast in ("reduced", "union") for stage in ("aa", "ab")]


def require(value, message):
    if not value:
        raise AssertionError(message)


def close(left, right):
    return math.isclose(left, right, rel_tol=1e-12, abs_tol=1e-9)


def hash_stream(stream):
    digest = hashlib.sha256()
    while chunk := stream.read(4 * 1024 * 1024):
        digest.update(chunk)
    return digest.hexdigest()


class Archive:
    def __init__(self, path):
        self.path = path
        self.zip = zipfile.ZipFile(path)
        self.members = {}
        for member in self.zip.infolist():
            if member.is_dir():
                continue
            require(member.filename not in self.members, "Duplicate ZIP member")
            with self.zip.open(member) as source:
                digest = hash_stream(source)
            self.members[member.filename] = {"bytes": member.file_size, "sha256": digest}
        self.root = self.json("result.json")
        self.prefix = self.root["source"]["path"].removesuffix("worktrees/source")
        require(self.prefix.endswith("/"), "Unexpected source path layout")
        self.checked_receipts = set()

    def bytes(self, path):
        return self.zip.read(path)

    def json(self, path):
        return json.loads(self.bytes(path))

    binary_scope = "All archived executable bytes independently SHA-verified; omitted rlibs use retained receipts."

    def verify_elf_magic(self, path):
        with self.zip.open(path) as source:
            require(source.read(4) == b"\x7fELF", "Archived executable is not ELF")

    def relative(self, path):
        require(path.startswith(self.prefix), "Receipt outside owned output: " + path)
        return path[len(self.prefix):]

    def receipt(self, item):
        name = self.relative(item["path"])
        require(name in self.members, "Required archived receipt missing: " + name)
        actual = self.members[name]
        require(actual["sha256"] == item["sha256"], "Receipt SHA mismatch: " + name)
        if "bytes" in item:
            require(actual["bytes"] == item["bytes"], "Receipt size mismatch: " + name)
        self.checked_receipts.add(name)
        return name


def commands(stderr):
    result = []
    # Cargo was configured to emit SGR colors even into the retained file.
    # Decode the command view only; original stderr member bytes stay untouched.
    clean = re.sub(r"\x1b\[[0-9;]*m", "", stderr.decode())
    for line in clean.splitlines():
        match = re.fullmatch(r"\s*Running `(.*)`\s*", line)
        if match:
            result.append((line, shlex.split(match[1])))
    return result


def option(words, name):
    matches = [words[i + 1] for i, value in enumerate(words[:-1]) if value == name]
    require(len(matches) <= 1, "Duplicate option: " + name)
    return matches[0] if matches else None


def flags(words, expected_features=None):
    codegen = {}
    for index, word in enumerate(words[:-1]):
        if word == "-C":
            key, _, value = words[index + 1].partition("=")
            codegen.setdefault(key, []).append(value)
    for key, value in (("opt-level", "3"), ("lto", "off"), ("codegen-units", "128")):
        require(codegen.get(key) == [value], "Actual compiler setting differs: " + key)
    require(codegen.get("debuginfo", []) in ([], ["0"]), "Debug info differs")
    require(option(words, "--target") == "x86_64-unknown-linux-gnu", "Actual target differs")
    require("--test" not in words, "Test executable entered benchmark")
    if expected_features is not None:
        features = [words[i + 1][9:-1] for i, word in enumerate(words[:-1])
                    if word == "--cfg" and words[i + 1].startswith('feature="') and words[i + 1].endswith('"')]
        require(sorted(features) == expected_features, "Actual feature cfg differs")
    return codegen


def audit_builds(archive):
    root = archive.root
    require(root["source"]["head"] == PRODUCT and root["source"]["tree"] == TREE, "Wrong product identity")
    require(root["toolchain"]["host_and_explicit_target"] == "x86_64-unknown-linux-gnu", "Wrong host")
    require("release: 1.100.0" in root["toolchain"]["rustc_version"].splitlines(), "Wrong rustc")
    require(root["toolchain"]["cargo_version"].startswith("cargo 1.100.0 "), "Wrong Cargo")
    require(root["build_environment"]["profile"] == PROFILE, "Wrong requested profile")
    archive.receipt(root["source_manifest"])
    result, manifests = {}, {}
    remembered = {}
    compiler = root["toolchain"]["rustc_executable"]["path"]
    for flavor in ("full", "reduced", "union"):
        name = f"builds/{flavor}/manifest.json"
        if name not in archive.members:
            break
        manifest = archive.json(name)
        require(manifest["ref"] == PRODUCT and manifest["profile"] == PROFILE, "Build identity/profile differs")
        archive.receipt(manifest["source_before"])
        if not manifest.get("complete"):
            result[flavor] = {"complete": False, "manifest": manifest}
            break
        archive.receipt(root["builds"][flavor])
        for key in ("source_after", "cargo_json", "cargo_stderr"):
            archive.receipt(manifest[key])
        before = archive.json(archive.relative(manifest["source_before"]["path"]))
        after = archive.json(archive.relative(manifest["source_after"]["path"]))
        require(before["head"] == after["head"] == PRODUCT and before["clean"] and after["clean"], "Dirty/wrong source")
        require(before["tracked_files"] == after["tracked_files"] and manifest["sources_unchanged"], "Source changed during build")
        require(manifest["worktree"] == root["source"]["path"], "Different absolute source path")
        if manifests:
            first = archive.json("builds/full/source-before.json")
            require(first["tracked_files"] == before["tracked_files"], "Product bytes differ across closures")
        core = REDUCED if flavor == "reduced" else CORE
        service = SERVICE_FULL if flavor == "full" else SERVICE_REDUCED
        require(manifest["core_features"] == core and manifest["service_features"] == service, "Closure differs")
        cargo = [json.loads(line) for line in archive.bytes(f"builds/{flavor}/cargo-records.jsonl").splitlines()]
        require([r for r in cargo if r.get("reason") == "build-finished"] == [{"reason": "build-finished", "success": True}], "Cargo build did not finish")
        raw_commands = commands(archive.bytes(f"builds/{flavor}/cargo.stderr"))
        actual_profiles = []
        for target, kind, features in (("nazo_state", "lib", core), ("nazo_state_server", "lib", service),
                                       ("nazo-state-server", "bin", service)):
            artifacts = [r for r in cargo if r.get("reason") == "compiler-artifact" and r["target"]["name"] == target
                         and r["target"]["kind"] == [kind]]
            require(len(artifacts) == 1, "Missing/ambiguous target: " + flavor + "/" + target)
            artifact = artifacts[0]
            require(artifact["profile"] == CARGO_PROFILE and sorted(artifact["features"]) == features, "Actual Cargo profile/features differ")
            if kind == "lib":
                require(manifest["chosen_target_artifacts"][target] == artifact, "Selected library is not the actual Cargo artifact")
                rlibs = [path for path in artifact["filenames"] if path.endswith(".rlib")]
                require(len(rlibs) == 1 and manifest["frozen_dependencies"][rlibs[0]]["frozen"] == manifest["libraries"][target], "Frozen extern receipt differs from target artifact")
            else:
                require(manifest["server"]["cargo_artifact"] == artifact, "Server receipt differs from target artifact")
            selected = [(raw, words) for raw, words in raw_commands if option(words, "--crate-name") == target.replace("-", "_")
                        and option(words, "--crate-type") == kind and "--test" not in words]
            reused = None
            key = (target, kind, tuple(features), tuple(artifact["filenames"]))
            if not selected:
                require(artifact.get("fresh") is True and key in remembered, "Missing uncached compile command")
                selected = [remembered[key][1]]
                reused = remembered[key][0]
            require(len(selected) == 1, "Ambiguous compile command")
            raw, words = selected[0]
            require(compiler in words, "Compiler executable differs")
            actual_profiles.append({"target": target, "kind": kind, "features": features, "profile": artifact["profile"],
                                    "codegen": flags(words, features), "cargo_fresh": artifact.get("fresh"),
                                    "command_reused_from_flavor": reused, "command": raw})
            remembered[key] = (flavor, selected[0])
        images = {"server": manifest["server"], **manifest["executables"]}
        for kind, image in images.items():
            path = archive.receipt(image)
            archive.verify_elf_magic(path)
            if kind != "server":
                archive.receipt(image["source"])
                require(image["test_harness"] is False and image["flavor"] == flavor, "Driver identity differs")
                require(image["link_argv"][0] == compiler, "Driver compiler differs")
                flags(image["link_argv"])
                externs = {word.split("=", 1)[0]: word.split("=", 1)[1]
                           for i, word in enumerate(image["link_argv"]) if i and image["link_argv"][i - 1] == "--extern"}
                expected = {"nazo_state", "serde_json"} | ({"nazo_state_server"} if kind == "service" else set())
                require(set(externs) == expected, "Driver extern set differs")
                for crate, path in externs.items():
                    require(path == manifest["libraries"][crate]["path"], "Driver linked wrong frozen dependency")
        manifests[flavor] = manifest
        result[flavor] = {"complete": True, "ref": manifest["ref"], "core_features": core,
                          "service_features": service, "actual_profiles": actual_profiles,
                          "images": {k: {n: v[n] for n in ("path", "sha256", "bytes")} for k, v in images.items()},
                          "core_rlib": manifest["libraries"]["nazo_state"]}
    natural = None
    if "union" in manifests:
        natural = {"core_features_identical": manifests["full"]["core_features"] == manifests["union"]["core_features"],
                   "core_rlib_sha256_identical": manifests["full"]["libraries"]["nazo_state"]["sha256"] == manifests["union"]["libraries"]["nazo_state"]["sha256"],
                   "native_ELF_sha256_identical": manifests["full"]["executables"]["native"]["sha256"] == manifests["union"]["executables"]["native"]["sha256"]}
        for key, value in natural.items():
            require(root["full_union_natural_control"][key] == value, "Natural control differs")
        natural["binary_scope"] = archive.binary_scope
    if "source_final" in root:
        final = archive.json(archive.receipt(root["source_final"]))
        initial = archive.json(archive.relative(root["source_manifest"]["path"]))
        require(final["head"] == initial["head"] == PRODUCT and final["clean"] and initial["clean"]
                and final["tracked_files"] == initial["tracked_files"], "Source changed over complete study")
    return result, manifests, natural


def p99(measured):
    n = measured.get("operations", measured.get("ops"))
    require(isinstance(n, int) and n > 0, "Invalid operations")
    hist = measured["histogram"]
    native = isinstance(hist, dict)
    bins = hist["nonzero_buckets"] if native else hist
    require(sum(count for _, count in bins) == n and [i for i, _ in bins] == sorted(set(i for i, _ in bins)), "Bad histogram")
    require(all(0 <= index < (7424 if native else 65536) and count > 0 for index, count in bins), "Invalid histogram bucket")
    rank = (99 * n + 99) // 100
    for index, count in bins:
        require(count > 0 and index >= 0, "Bad histogram bucket")
        rank -= count
        if rank > 0:
            continue
        if native:
            require(index < 7424 and hist["count"] == n, "Invalid native histogram")
            if index < 256:
                low = high = index
            else:
                exponent, mantissa = divmod(index - 256, 128)
                low = (mantissa + 128) * 2 ** (exponent + 1)
                high = (mantissa + 129) * 2 ** (exponent + 1) - 1
            require((low, high) == (hist["p99_ns_lower"], hist["p99_ns_upper"]), "Native percentile differs")
        else:
            require(index < 65536, "Invalid service histogram")
            exponent = max(0, index // 1024 - 1)
            low = (index - 1024 * exponent) * 2 ** exponent
            high = low + 2 ** exponent - 1
            require(high == measured["p99_ns"], "Service percentile differs")
        return n, low, high
    raise AssertionError("No percentile sample")


def audit_panels(archive, manifests):
    result, stopped = {}, False
    stages = archive.root["stages"]
    require([stage["name"] for stage in stages] == STAGES[:len(stages)], "Study stage order is not the fixed prefix")
    for previous, current in zip(stages, stages[1:]):
        require(previous.get("complete") and previous.get("passed") is True
                and previous["finished"] <= current["started"], "Next stage began before previous completion/gate")
    for stage in STAGES:
        base = f"runs/{stage}"
        if base + "/identity.json" not in archive.members:
            continue
        require(not stopped, "A panel ran after failed AA")
        config = archive.json(f"configs/{stage}.json")
        identity = archive.json(base + "/identity.json")
        require(identity["config"] == config and identity["config_sha256"] == archive.members[f"configs/{stage}.json"]["sha256"], "Panel config changed")
        require(identity["script_sha256"] == archive.members["harness/run.py"]["sha256"], "Runner identity differs")
        require(identity["repetitions"] == 4 and identity["milliseconds"] == 5000, "Window dimensions differ")
        require(identity["boot_id"] == archive.root["host_start"]["boot_id"], "Runner changed")
        require([c["label"] for c in config["cases"]] == CASES, "Case set/order differs")
        roles = list(config["roles"])
        contrast, kind = stage.split("-")
        expected_roles = ["full-first", "full-second"] if kind == "aa" else ["full", contrast]
        require(roles == expected_roles, "Role order differs")
        schedule = [{"repetition": rep, "case": case, "role": role} for rep in range(4)
                    for offset, case in enumerate(config["cases"])
                    for role in (roles if (rep + offset) % 2 == 0 else roles[::-1])]
        require(len(schedule) == 48 and schedule == identity["schedule"], "Expected alternating schedule differs")
        for role, binaries in identity["binaries"].items():
            flavor = "full" if role.startswith("full") else role
            images = {"server": manifests[flavor]["server"], **manifests[flavor]["executables"]}
            for name, image in binaries.items():
                require(image["path"] == images[name]["path"] and image["sha256"] == images[name]["sha256"], "Measured ELF differs")
        for path, digest in identity["plans"].items():
            require(archive.members[archive.relative(path)]["sha256"] == digest, "Measured plan differs")
        rows = [json.loads(line) for line in archive.bytes(base + "/runs.jsonl").splitlines()]
        observations = []
        for ordinal, row in enumerate(rows):
            require(row["ordinal"] == ordinal and all(row[key] == value for key, value in schedule[ordinal].items()), "Run schedule differs")
            if row.get("verified") is not True or row.get("returncode") != 0 or "error" in row:
                observations.append({"ordinal": ordinal, "failed_raw_row": row})
                break
            measured, ready = row["measured"], row["ready"]
            n, low, high = p99(measured)
            require(measured.get("all_replies_verified", measured.get("verified")) is True, "Unverified replies")
            plan = archive.json(archive.relative(row["case"]["ordinary_plan"]))
            cycle = 4096 if row["case"]["workload"] == "get" else 16384
            require(len(plan["queries"]) == cycle and n % cycle == 0 and measured["elapsed_ns"] >= 5_000_000_000, "Incomplete/short cycle")
            require(ready["label"] == measured["label"] == plan["label"] and ready["queries"] == cycle and ready["preflight_verified_ops"] == cycle * 8, "Warmup/label differs")
            require(ready["oracle"] == plan["oracle"] and ready["verified_fields"] == plan["verified_fields"], "Verification contract differs")
            before, after = row["before"], row["after"]
            require(before["starttime_ticks"] == after["starttime_ticks"], "Process changed")
            require(before["stat_read_after_ns"] < after["stat_read_before_ns"], "Counter order differs")
            ticks = after["cpu_ticks"] - before["cpu_ticks"]
            tick_ns = 1e9 / identity["clock_ticks"]
            metrics = {"ops_per_second": n * 1e9 / measured["elapsed_ns"], "cpu_ns_per_op": ticks * tick_ns / n,
                       "p99_ns": high, "p99_ns_lower": low, "rss_kib": after["VmRSS"], "pss_kib": after["Pss"]}
            require(ticks >= 0 and ticks == row["cpu_delta_ticks"] and tick_ns == row["cpu_tick_ns"], "CPU counter differs")
            require(close(2 * tick_ns / n, row["cpu_two_sample_resolution_ns_per_op"]), "CPU counter resolution differs")
            for key, value in metrics.items():
                require(close(value, row[key]), "Raw recomputation mismatch: " + key)
            metrics.update(total_cpu_ns_per_op=metrics["cpu_ns_per_op"], process_pss_sum_kib=metrics["pss_kib"],
                           process_rss_sum_kib=metrics["rss_kib"])
            if row["case"]["surface"] == "tcp":
                left, right = row["driver_before"], row["driver_after"]
                require(left["starttime_ticks"] == right["starttime_ticks"], "Client process changed")
                client = (right["cpu_ticks"] - left["cpu_ticks"]) * tick_ns / n
                require(client > 0 and close(client, row["client_cpu_ns_per_op"]), "Client CPU differs")
                require(right["Pss"] == row["client_pss_kib"] and right["VmRSS"] == row["client_rss_kib"], "Client memory differs")
                metrics.update(client_cpu_ns_per_op=client)
                metrics["total_cpu_ns_per_op"] += client
                metrics["process_pss_sum_kib"] += right["Pss"]
                metrics["process_rss_sum_kib"] += right["VmRSS"]
            events = [json.loads(line) for line in archive.bytes(archive.relative(row["stdout_path"])).splitlines()]
            require(len(events) == 3 and events[:2] == [ready, measured], "Raw stdout differs")
            done = events[2]
            require(done["event"] == "done" and done["verified"] is True, "Missing completion")
            require([json.loads(line) for line in row["tail"].splitlines()] == [done], "Tail differs")
            require(archive.bytes(archive.relative(row["stderr_path"])) == b"", "Driver stderr is nonempty")
            if row["case"]["kind"] == "native":
                require(ready["program_verified"] is True and ready["ordinary_contract"] == plan["ordinary_contract"], "Native plan validation differs")
                require(done["operations"] == n and done["whole_dataset_verified"] is True and done["post_verified_commands"] == 4096, "Native final state unverified")
            observations.append({"ordinal": ordinal, "case": row["case"]["label"], "role": row["role"],
                                 "repetition": row["repetition"], "operations": n, "elapsed_ns": measured["elapsed_ns"],
                                 "metrics": metrics, "cpu_two_tick_resolution_ns_per_op": 2 * tick_ns / n})
        complete = len(rows) == len(observations) == 48 and all("failed_raw_row" not in r for r in observations)
        report = {"complete": complete, "observed_runs": len(rows), "expected_runs": 48, "observations": observations}
        if complete:
            stored = archive.json(base + "/paired-summary.json")
            extras = archive.json(base + "/ordinary-verification.json")
            for row, extra in zip(observations, extras, strict=True):
                require(row["ordinal"] == extra["ordinal"] and row["operations"] == extra["operations"], "Verification row differs")
                for metric in ("total_cpu_ns_per_op", "process_pss_sum_kib", "process_rss_sum_kib"):
                    require(close(row["metrics"][metric], extra[metric]), "Extra metric differs")
            cases, passed = {}, True
            for label in CASES:
                pairs = []
                for rep in range(4):
                    selected = [r for r in observations if r["case"] == label and r["repetition"] == rep]
                    by_role = {r["role"]: r for r in selected}
                    require(len(selected) == 2 and set(by_role) == set(roles), "Pair incomplete")
                    left, right = [by_role[role] for role in roles]
                    ratios = {k: right["metrics"][k] / v for k, v in left["metrics"].items() if v > 0}
                    pairs.append({"repetition": rep, "order": [r["role"] for r in selected], "ratios": ratios})
                medians = {k: statistics.median(p["ratios"][k] for p in pairs) for k in pairs[0]["ratios"]}
                gates = {k: low <= medians[k] <= high for k, (low, high) in BOUNDS.items()} if kind == "aa" else {}
                original = next(c for c in stored["cases"] if c["label"] == label)
                for expected, actual in zip(pairs, original["pairs"], strict=True):
                    require(expected["repetition"] == actual["repetition"] and expected["order"] == actual["order"], "Stored pair order differs")
                    for metric, value in actual["ratios"].items():
                        require(close(value, expected["ratios"][metric]), "Stored pair ratio differs")
                for metric, value in original["median_ratios"].items():
                    require(close(value, medians[metric]), "Stored paired median differs")
                total = next(c for c in stored["total_costs"] if c["label"] == label)
                for expected, actual in zip(pairs, total["paired_ratios"], strict=True):
                    for metric, value in actual.items():
                        require(close(value, expected["ratios"][metric]), "Stored combined pair ratio differs")
                for metric, value in total["median_ratios"].items():
                    require(close(value, medians[metric]), "Stored combined median differs")
                for metric, gate in original["gates"].items():
                    require(gate["passed"] == gates[metric] and gate["inclusive_bounds"] == BOUNDS[metric], "Stored AA gate differs")
                passed &= all(gates.values())
                cases[label] = {"median_ratios": medians, "pairs": pairs, "AA_gates": gates,
                                "ratio_minmax": {metric: [min(p["ratios"][metric] for p in pairs), max(p["ratios"][metric] for p in pairs)] for metric in medians},
                                "median_absolute": {role: {metric: statistics.median(r["metrics"][metric] for r in observations if r["case"] == label and r["role"] == role) for metric in medians} for role in roles},
                                "sample_counts": {role: [r["operations"] for r in observations if r["case"] == label and r["role"] == role] for role in roles},
                                "all_samples_at_least_10000": all(r["operations"] >= 10000 for r in observations if r["case"] == label)}
            require(stored["passed"] == passed, "Stored panel gate differs")
            report.update(cases=cases, passed=passed)
            stopped = kind == "aa" and not passed
        else:
            stopped = True
        result[stage] = report
    if archive.root["status"] == "complete_verified_paired_data":
        require(list(result) == STAGES and all(r["complete"] and r["passed"] for r in result.values()), "Successful study lacks full 192-window gate")
    if archive.root["status"] == "stopped_AA_gate":
        require(stopped and next(reversed(result)).endswith("-aa"), "Reported AA stop lacks rejected gate")
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("archive", type=Path)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    args.output.mkdir(parents=True, exist_ok=True)
    try:
        archive = Archive(args.archive)
        declaration = archive.json("declaration.json")
        require(declaration["requested_ref"] == PRODUCT and declaration["profile"] == PROFILE and declaration["AA_bounds"] == BOUNDS, "Declaration differs")
        for item in archive.json("harness-manifest.json").values():
            archive.receipt(item)
        for item in archive.json("plans-manifest.json").values():
            archive.receipt(item)
        builds, manifests, natural = audit_builds(archive)
        panels = audit_panels(archive, manifests)
        with args.archive.open("rb") as source:
            digest = hash_stream(source)
        result = {"independent_audit_passed": True, "archive": str(args.archive), "archive_sha256": digest,
                  "archive_bytes": args.archive.stat().st_size, "source": archive.root["source"],
                  "study_status": archive.root["status"], "study_failure": archive.root.get("failure"),
                  "raw_runs_checked": sum(p["observed_runs"] for p in panels.values()), "expected_full_schedule_windows": 192,
                  "builds": builds, "natural_control": natural, "panels": panels,
                  "verified_archive_members": archive.members, "checked_receipts": sorted(archive.checked_receipts),
                  "auditor": {"sha256": hashlib.sha256(Path(__file__).read_bytes()).hexdigest(), "python": sys.version},
                  "scope": "Offline independent arithmetic, scheduling, raw stdout/counters, actual compiler commands and streamed ELF SHA; no product invocation."}
        (args.output / "audit.json").write_text(json.dumps(result, indent=2) + "\n")
        print(json.dumps({k: result[k] for k in ("independent_audit_passed", "study_status", "raw_runs_checked", "archive_sha256")}))
        return 0
    except BaseException as error:
        detail = {"independent_audit_passed": False, "error": str(error), "traceback": traceback.format_exc()}
        (args.output / "audit-error.json").write_text(json.dumps(detail, indent=2) + "\n")
        print(json.dumps(detail))
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
