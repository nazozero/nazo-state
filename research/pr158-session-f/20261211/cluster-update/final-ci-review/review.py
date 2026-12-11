#!/usr/bin/env python3
"""Recheck retained CI logs and source snapshots without compiling or running a database."""
from __future__ import annotations

import argparse
import hashlib
import json
import lzma
from pathlib import Path
import re
import subprocess
import tomllib

BASE = "4b416d3c74691510a3a2bec69d119de93d9d2979"
HEAD = "23ccd1dd589059f5f020e56721539234f8448af0"
TREE = "e31fa42bba84e1b2ccdf7e52014a44d02f0cd57b"
RUN = 48789728251
JOBS = {"correctness": 149999279615, "release-correctness": 149999280095}
CLUSTER = "crates/nazo-state-server/src/cluster.rs"
BUS = "crates/nazo-state-server/src/cluster/bus.rs"
TEST = "crates/nazo-state-server/src/cluster/bus/update_tests.rs"
STATIC = "research/pr158-session-f/20261211/cluster-update/static-review.json"
MANIFEST = "docs/convergence/source-manifest.json"
CLIPPY = "cargo +1.100.0 clippy --workspace --all-targets --all-features --locked -- -D warnings"
WORKSPACE = "cargo +1.100.0 test --workspace --all-features --locked"
RELEASE = 'python3 tools/release_observe.py cargo +1.100.0 build --release --workspace --locked --config "$SERVICE_CGU"'
EXPECTED = {
    "unchanged_reporter_update_follows_payload_winner",
    "metadata_changed_reporter_update_follows_payload_winner",
    "payload_finishes_a_partial_header_transfer_and_becomes_the_upstream",
    "payload_reassigns_the_slot_that_header_used_to_empty_the_local_primary",
    "payload_leaves_the_final_local_slot_with_the_reporter",
    "ordinary_successor_announcement_preserves_existing_demotion",
    "same_sender_and_update_target_preserves_existing_demotion",
    "stale_update_keeps_local_primary_and_replica_target_unchanged",
    "partial_update_preserves_the_remaining_local_primary_slots",
    "unknown_or_empty_update_target_does_not_create_a_follower",
}
checks: list[str] = []


def require(condition, label):
    if not condition:
        raise AssertionError(label)
    checks.append(label)


def digest(data):
    return hashlib.sha256(data).hexdigest()


def group(lines, command):
    positions = [i for i, line in enumerate(lines) if line == "##[group]Run " + command]
    require(len(positions) == 1, "unique actual step invocation: " + command)
    start = positions[0]
    end = next((i for i in range(start + 1, len(lines)) if lines[i].startswith("##[group]Run ")), len(lines))
    return start, end, lines[start:end]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--repo", type=Path, help="optional read-only Git object cross-check")
    parser.add_argument("--output", type=Path)
    args = parser.parse_args()
    root = Path(__file__).resolve().parent
    run = json.loads((root / "run.json").read_text())
    require((run["id"], run["head_sha"], run["event"], run["status"], run["conclusion"])
            == (RUN, HEAD, "push", "completed", "success"), "final successful run at exact product")
    require(run["head_commit"]["tree_id"] == TREE, "remote run identifies expected tree")
    jobs = {job["name"]: job for job in json.loads((root / "jobs.json").read_text())["jobs"]}
    require(set(jobs) == set(JOBS) | {"native-service", "optimized-correctness"}, "exact recorded job scope")
    for name, number in JOBS.items():
        job = jobs[name]
        require((job["id"], job["run_id"], job["status"], job["conclusion"])
                == (number, RUN, "completed", "success"), "required job succeeded: " + name)
        require(bool(job["steps"]) and all(step["status"] == "completed" and step["conclusion"] == "success"
                                          for step in job["steps"]), "all recorded steps succeeded: " + name)
    for name in ("native-service", "optimized-correctness"):
        require(jobs[name]["conclusion"] == "skipped" and not jobs[name]["steps"], "skipped job excluded: " + name)

    hashes = json.loads((root / "log-hashes.json").read_text())
    logs = {}
    manifest_counts = {}
    for name, number in JOBS.items():
        packed = (root / (name + ".log.xz")).read_bytes()
        raw = lzma.decompress(packed)
        record = hashes[name]
        require(record["job_id"] == number, "log job identity: " + name)
        require((len(packed), digest(packed)) == (record["xz_bytes"], record["xz_sha256"]), "compressed log identity: " + name)
        require((len(raw), digest(raw)) == (record["decoded_log_bytes"], record["decoded_log_sha256"]), "complete decoded log identity: " + name)
        cleaned = re.sub(r"\x1b\[[0-9;]*[A-Za-z]", "", raw.decode("utf-8"))
        lines = [re.sub(r"^\d{4}-\d\d-\d\dT\S+Z ", "", line) for line in cleaned.splitlines()]
        require(HEAD in lines, "checkout printed exact product: " + name)
        require(any("rustc 1.100.0 (0ef1bc386 2026-11-09)" in line for line in lines), "actual Rust compiler: " + name)
        _, _, identity = group(lines, "python3 tools/source_manifest.py check")
        require('  "passed": true,' in identity and '  "failures": []' in identity, "actual manifest check passed: " + name)
        counts = [int(match.group(1)) for line in identity
                  if (match := re.fullmatch(r'  "files": (\d+),', line))]
        require(len(counts) == 1, "one actual manifest count: " + name)
        manifest_counts[name] = counts[0]
        logs[name] = lines

    correctness = logs["correctness"]
    group(correctness, "cargo +1.100.0 fmt --all -- --check")
    _, _, clippy = group(correctness, CLIPPY)
    require(any("Finished `dev` profile" in line for line in clippy), "Clippy reached finished profile")
    require(not any(re.match(r"\s*(?:error|warning):", line) for line in clippy), "strict Clippy step has no diagnostic errors or warnings")
    group(correctness, "cargo +1.100.0 test -p nazo-state --no-default-features --locked")
    group(correctness, "cargo +1.100.0 test -p nazo-state --features persistence --locked")
    ws_start, ws_end, _ = group(correctness, WORKSPACE)
    starts = [i for i in range(ws_start, ws_end)
              if "Running unittests src/lib.rs (" in correctness[i] and "nazo-state-server/" in correctness[i]]
    require(len(starts) == 1, "one actual server lib executable inside workspace step")
    start = starts[0]
    end = next(i for i in range(start + 1, ws_end) if re.match(r"\s+Running ", correctness[i]))
    server = correctness[start:end]
    announced = [int(match.group(1)) for line in server if (match := re.fullmatch(r"running (\d+) tests", line))]
    pattern = re.compile(r"test result: ok\. (\d+) passed; (\d+) failed; (\d+) ignored; (\d+) measured; (\d+) filtered out; finished in ([0-9.]+)s")
    summaries = [(start + i + 1, [int(value) for value in match.groups()[:5]], match.group(6))
                 for i, line in enumerate(server) if (match := pattern.fullmatch(line))]
    whole = [item for item in summaries if item[1][4] == 0]
    require(len(whole) == 1 and whole[0][1][0] >= len(EXPECTED) and whole[0][1][1] == 0 and whole[0][1][3] == 0,
            "one nonzero complete server lib summary with no failures/filtering")
    total = whole[0][1][0] + whole[0][1][2]
    require(total in announced, "complete server lib counts match announced test count")
    observed = {}
    for i, line in enumerate(server):
        match = re.fullmatch(r"test cluster::bus::update_tests::(\w+) \.\.\. ok", line)
        if match:
            require(match.group(1) not in observed, "single actual result: " + match.group(1))
            observed[match.group(1)] = {"line": start + i + 1, "result": "ok"}
    require(set(observed) == EXPECTED, "ten exact UPDATE regressions really passed")
    ignored = [line for line in server if re.match(r"test .* \.\.\. ignored", line)]
    require(len(ignored) == whole[0][1][2], "all whole-suite ignored tests accounted for")

    release_log = logs["release-correctness"]
    _, _, release = group(release_log, RELEASE)
    require(any("Finished `release` profile [optimized + debuginfo]" in line for line in release), "default release build finished")
    require("release-observe command-returncode=0 shell-status=0" in release, "release command returned zero")
    require("  SERVICE_CGU: profile.release.package.nazo-state-server.codegen-units=128" in release
            and "  CARGO_BUILD_JOBS: 2" in release and "  CARGO_INCREMENTAL: 0" in release, "actual release build environment retained")
    require(not any("CARGO_PROFILE_RELEASE_LTO" in line or "RUSTFLAGS:" in line for line in release), "no logged LTO or Rustflags override")
    require("passed 27 Linux admission controls" in release_log, "actual Linux service admission count")
    release_text = "\n".join(release_log)
    for needle in ("tests/linux/ordered_pipeline.py", "tools/acceptance/check_write_contract.py",
                   "tests/linux/write_contract.py", "tools/acceptance/check_directory_sync.py",
                   "tools/acceptance/check_owned_many_faults.py"):
        require(needle in release_text, "actual release gate command: " + needle)
    for binary in ("write_contract", "owned_many_durable"):
        require("cargo +1.100.0 test --locked --features persistence --test " + binary + " --no-run" in release_text,
                "Native test ELF is built in debug profile: " + binary)

    source = json.loads((root / "source-review.json").read_text())
    require((source["base_sha"], source["head_sha"], source["head_tree"], source["head_parents"])
            == (BASE, HEAD, TREE, [BASE]), "source parent/tree identity")
    packed = (root / "source-blobs.json.xz").read_bytes()
    data = lzma.decompress(packed)
    require((len(packed), digest(packed)) == (source["source_archive_bytes"], source["source_archive_sha256"]), "compressed source archive identity")
    require((len(data), digest(data)) == (source["source_decoded_bytes"], source["source_decoded_sha256"]), "complete source archive identity")
    patch = (root / "source-delta.patch").read_bytes()
    require((len(patch), digest(patch)) == (source["patch_bytes"], source["patch_sha256"]), "exact source patch identity")
    blobs = json.loads(data)
    for path, versions in blobs.items():
        for label, item in versions.items():
            if item is None:
                continue
            raw = item["text"].encode()
            require((len(raw), digest(raw)) == (item["bytes"], item["sha256"]), "source bytes: " + label + " " + path)
            require(hashlib.sha1(b"blob " + str(len(raw)).encode() + b"\0" + raw).hexdigest() == item["git_blob"], "Git blob identity: " + label + " " + path)
    require(blobs[TEST]["base"] is None, "UPDATE test module is new in this product")
    declared = set(re.findall(r"#\[test\]\s*fn (\w+)", blobs[TEST]["head"]["text"]))
    require(declared == EXPECTED, "executed UPDATE names equal all actual declarations")
    manifest = json.loads(blobs[MANIFEST]["head"]["text"])["files"]
    require(set(manifest_counts.values()) == {len(manifest)}, "actual manifest counts match frozen source manifest")
    static = json.loads(blobs[STATIC]["head"]["text"])
    for path in (CLUSTER, BUS, TEST):
        item = blobs[path]["head"]
        require((item["bytes"], item["sha256"]) == (manifest[path]["bytes"], manifest[path]["sha256"]), "product manifest source identity: " + path)
        require(item["sha256"] == static["source_sha256"][path], "static checkpoint source identity: " + path)
    for path in ("Cargo.toml", ".github/workflows/ci.yml", "tools/release_observe.py"):
        require(blobs[path]["head"] == blobs[path]["base"], "unchanged profile/workflow: " + path)
    profile = tomllib.loads(blobs["Cargo.toml"]["head"]["text"])["profile"]["release"]
    require(profile["lto"] == "thin" and profile["debug"] == 1 and profile["codegen-units"] == 1, "default release retains ThinLTO profile")
    require("subprocess.Popen(sys.argv[1:])" in blobs["tools/release_observe.py"]["head"]["text"], "release observer forwards the actual unchanged argv")

    if args.repo:
        def git(*parts):
            return subprocess.check_output(["git", "-C", str(args.repo), *parts])
        require(git("rev-parse", HEAD + "^").decode().strip() == BASE, "live Git parent")
        for label, commit in (("base", BASE), ("head", HEAD)):
            require(git("rev-parse", commit + "^{tree}").decode().strip() == source[label + "_tree"], "live Git tree: " + label)
            for path, versions in blobs.items():
                item = versions[label]
                if item is not None:
                    require(git("show", commit + ":" + path) == item["text"].encode(), "live Git source: " + label + " " + path)
        require(git("diff", "--name-only", BASE, HEAD).decode().splitlines() == source["all_changed_files"], "live complete changed-file boundary")
        require(git("diff", "--no-ext-diff", BASE, HEAD, "--", CLUSTER, BUS, TEST) == patch, "live exact production/test patch")

    result = {
        "schema": "f-cluster-update-ci-review/v1", "passed": True, "checks": len(checks),
        "check_names": checks, "run_id": RUN, "run_url": run["html_url"], "head_sha": HEAD,
        "tree": TREE, "base_sha": BASE, "git_object_crosscheck": bool(args.repo),
        "manifest_file_counts": manifest_counts,
        "update_tests": observed,
        "server_lib": {"announced": total, "passed": whole[0][1][0], "failed": 0,
                       "ignored": whole[0][1][2], "filtered": 0, "summary_line": whole[0][0],
                       "nested_filtered_subprocess_summaries_excluded": len(summaries) - 1,
                       "ignored_tests": ignored},
        "clippy": {"command": CLIPPY, "finished": True},
        "release": {"command": RELEASE, "returncode": 0, "source_profile": profile,
                    "service_codegen_units_override": 128, "build_jobs": 2, "incremental": 0,
                    "scope": "default ThinLTO service build and recorded Linux fault gates",
                    "native_fault_test_binaries": "debug, not release"},
        "logs": hashes, "skipped_jobs": ["native-service", "optimized-correctness"],
        "limits": ["Read-only log/source review; no local build, service or performance execution.",
                   "Ten UPDATE regressions executed in the workspace all-features dev/test suite.",
                   "Skipped optimized and platform jobs are not successes.",
                   "The independent admission/fencing delta is absent from this product.",
                   "No performance, full synchronization, arbitrary crash-window or cluster-wide consistency claim.",
                   "XZ preserves complete connector-decoded UTF-8 job logs; no ELF disassembly claim."],
    }
    encoded = json.dumps(result, indent=2) + "\n"
    if args.output:
        args.output.write_text(encoded)
    print(json.dumps({key: result[key] for key in ("passed", "checks", "run_id", "server_lib", "git_object_crosscheck")}))


if __name__ == "__main__":
    main()
