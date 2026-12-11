#!/usr/bin/env python3
"""Recheck retained GitHub logs and optional Git blobs; never build or run services."""
from __future__ import annotations

import argparse
import hashlib
import json
import lzma
from pathlib import Path
import re
import subprocess
import tomllib

BASE = "88bfef3ae790f79136b24277bc0185113d4b395e"
HEAD = "d32fd2cd5c33302d987ed036dec9d2d4bf345c77"
RUN = 48785969544
CLUSTER = "crates/nazo-state-server/src/cluster.rs"
TEST_FILE = "crates/nazo-state-server/src/cluster/health_tests.rs"
EXPECTED = {
    "health_ignores_replica_slot_copies_and_slotless_failed_primaries",
    "health_matches_reference_during_slot_and_role_transitions",
    "health_matches_reference_across_roles_failures_and_liveness",
    "health_matches_reference_with_five_primaries",
}
CLIPPY = "cargo +1.100.0 clippy --workspace --all-targets --all-features --locked -- -D warnings"
WORKSPACE = "cargo +1.100.0 test --workspace --all-features --locked"
RELEASE = 'python3 tools/release_observe.py cargo +1.100.0 build --release --workspace --locked --config "$SERVICE_CGU"'
checks: list[str] = []


def require(condition, name):
    if not condition:
        raise AssertionError(name)
    checks.append(name)


def digest(data):
    return hashlib.sha256(data).hexdigest()


def group(lines, command):
    starts = [i for i, line in enumerate(lines) if line == "##[group]Run " + command]
    require(len(starts) == 1, "one logged invocation: " + command)
    start = starts[0]
    end = next((i for i in range(start + 1, len(lines))
                if lines[i].startswith("##[group]Run ")), len(lines))
    return start, end, lines[start:end]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--repo", type=Path, help="optional read-only Git object cross-check")
    parser.add_argument("--output", type=Path)
    args = parser.parse_args()
    root = Path(__file__).resolve().parent
    run = json.loads((root / "run.json").read_text())
    require((run["id"], run["head_sha"], run["event"], run["status"], run["conclusion"])
            == (RUN, HEAD, "push", "completed", "success"), "completed successful push run at final source")
    jobs = {job["name"]: job for job in json.loads((root / "jobs.json").read_text())["jobs"]}
    require(set(jobs) == {"correctness", "release-correctness", "optimized-correctness", "native-service"},
            "exact recorded job scope")
    for name, job_id in (("correctness", 149986308192), ("release-correctness", 149986307549)):
        job = jobs[name]
        require((job["id"], job["run_id"], job["status"], job["conclusion"])
                == (job_id, RUN, "completed", "success"), "successful required job: " + name)
        require(bool(job["steps"]) and all(step["status"] == "completed" and step["conclusion"] == "success"
                                          for step in job["steps"]), "all recorded steps succeeded: " + name)
    for name in ("optimized-correctness", "native-service"):
        require(jobs[name]["conclusion"] == "skipped" and not jobs[name]["steps"],
                "explicitly excluded skipped job: " + name)

    expected_hashes = json.loads((root / "log-hashes.json").read_text())
    logs = {}
    for name in ("correctness", "release-correctness"):
        packed = (root / (name + ".log.xz")).read_bytes()
        data = lzma.decompress(packed)
        hashes = expected_hashes[name]
        require((len(packed), digest(packed)) == (hashes["xz_bytes"], hashes["xz_sha256"]),
                "full compressed log identity: " + name)
        require((len(data), digest(data)) == (hashes["decoded_log_bytes"], hashes["decoded_log_sha256"]),
                "full losslessly decoded log identity: " + name)
        # Only analysis strips ANSI/timestamps; retained bytes are untouched.
        text = re.sub(r"\x1b\[[0-9;]*[A-Za-z]", "", data.decode("utf-8"))
        lines = [re.sub(r"^\d{4}-\d\d-\d\dT\S+Z ", "", line) for line in text.splitlines()]
        logs[name] = lines
        require(HEAD in lines, "checkout printed exact final source: " + name)
        require(any("rustc 1.100.0 (0ef1bc386 2026-11-09)" in line for line in lines),
                "actual Rust compiler identity: " + name)
        _, _, manifest = group(lines, "python3 tools/source_manifest.py check")
        require('  "passed": true,' in manifest and '  "failures": []' in manifest,
                "source manifest check ran and passed: " + name)

    correctness = logs["correctness"]
    _, _, clippy = group(correctness, CLIPPY)
    require(any("Finished " + chr(96) + "dev" + chr(96) + " profile" in line for line in clippy),
            "Clippy reached finished dev profile")
    require(not any(re.match(r"\s*(?:error|warning):", line) for line in clippy),
            "no Clippy error or warning diagnostics within its own step")
    ws_start, ws_end, workspace = group(correctness, WORKSPACE)
    starts = [i for i in range(ws_start, ws_end)
              if "Running unittests src/lib.rs (" in correctness[i] and "nazo-state-server/" in correctness[i]]
    require(len(starts) == 1, "one actual server lib executable in workspace all-features step")
    start = starts[0]
    end = next(i for i in range(start + 1, ws_end) if re.match(r"\s+Running ", correctness[i]))
    server = correctness[start:end]
    require("running 169 tests" in server, "server lib announces 169 tests")
    pattern = re.compile(r"test result: ok\. (\d+) passed; (\d+) failed; (\d+) ignored; "
                         r"(\d+) measured; (\d+) filtered out; finished in ([0-9.]+)s")
    summaries = [(start + i + 1, [int(x) for x in m.groups()[:5]], m.group(6))
                 for i, line in enumerate(server) if (m := pattern.fullmatch(line))]
    overall = [item for item in summaries if item[1][4] == 0]
    require(len(overall) == 1 and overall[0][1] == [168, 0, 1, 0, 0],
            "whole server lib summary: 168 passed, 1 ignored, no failures or filtering")
    nested = [item for item in summaries if item[1][4] != 0]
    require(len(nested) == 6 and all(item[1] == [1, 0, 0, 0, 168] for item in nested),
            "six nested filtered subprocess summaries excluded from overall count")
    actual = {}
    for i, line in enumerate(server):
        if (match := re.fullmatch(r"test cluster::health_tests::(\w+) \.\.\. ok", line)):
            require(match.group(1) not in actual, "one real health test result: " + match.group(1))
            actual[match.group(1)] = {"line": start + i + 1, "result": "ok"}
    require(set(actual) == EXPECTED, "all four exact health semantic tests actually passed")
    ignored = [line for line in server if re.match(r"test .* \.\.\. ignored", line)]
    require(ignored == ["test native_io::linux::ring::tests::readiness_rearm_cancel_and_slot_reuse"
                        " ... ignored, requires an io_uring-enabled Linux kernel"],
            "single io_uring environment-dependent ignore identified")

    _, _, release = group(logs["release-correctness"], RELEASE)
    require(any("Finished " + chr(96) + "release" + chr(96) + " profile [optimized + debuginfo]" in line
                for line in release), "default-feature release build finished")
    require("release-observe command-returncode=0 shell-status=0" in release,
            "release build actual command return code is zero")
    require("  SERVICE_CGU: profile.release.package.nazo-state-server.codegen-units=128" in release
            and "  CARGO_BUILD_JOBS: 2" in release and "  CARGO_INCREMENTAL: 0" in release,
            "recorded release CGU, jobs and incremental environment")
    require(not any("CARGO_PROFILE_RELEASE_LTO" in line or "RUSTFLAGS:" in line for line in release),
            "no logged LTO or Rustflags override in release build step")
    required_release_steps = [
        "Build the default release with ThinLTO",
        "Verify Linux admission under injected syscall failures",
        "Verify grouped WAL failure prefixes and publication timing",
        "Verify Write prefix faults and service contracts",
        "Verify directory-sync failure and retry",
        "Verify bounded durable batches under WAL faults",
    ]
    require(set(required_release_steps) <= {step["name"] for step in jobs["release-correctness"]["steps"]},
            "all required release build/fault step names present")

    source = json.loads((root / "source-review.json").read_text())
    require((source["base_sha"], source["head_sha"], source["head_parent"]) == (BASE, HEAD, BASE),
            "source comparison is the final commit against its immediate parent")
    packed = (root / "source-blobs.json.xz").read_bytes()
    require(digest(packed) == source["source_archive_sha256"], "archived source snapshot identity")
    require(digest((root / "source-equivalence.patch").read_bytes()) == source["patch_sha256"],
            "recorded exact source patch identity")
    blobs = json.loads(lzma.decompress(packed))
    require(set(blobs) == {CLUSTER, TEST_FILE, "Cargo.toml", ".github/workflows/ci.yml", "tools/release_observe.py"},
            "all relevant source, oracle, profile and CI helper blobs retained")
    for path, versions in blobs.items():
        for label, item in versions.items():
            data = item["text"].encode()
            require((len(data), digest(data)) == (item["bytes"], item["sha256"]),
                    "archived source bytes: " + label + " " + path)
            require(hashlib.sha1(b"blob " + str(len(data)).encode() + b"\0" + data).hexdigest() == item["git_blob"],
                    "Git blob identity: " + label + " " + path)
        if path != CLUSTER:
            require(versions["base"] == versions["head"], "unchanged source/oracle/CI: " + path)
    before, after = (blobs[CLUSTER][label]["text"] for label in ("base", "head"))
    old, new = "        live >= primaries / 2 + 1\n", "        live > primaries / 2\n"
    require(before.count(old) == 1 and before.replace(old, new) == after,
            "entire production cluster file differs only by equivalent quorum comparison")
    declared = set(re.findall(r"#\[test\]\s*fn (\w+)", blobs[TEST_FILE]["head"]["text"]))
    require(declared == EXPECTED, "actual four test declarations match executed names")
    profile = tomllib.loads(blobs["Cargo.toml"]["head"]["text"])["profile"]["release"]
    require(profile["lto"] == "thin" and profile["debug"] == 1 and profile["codegen-units"] == 1,
            "source default release profile retains ThinLTO/debug1/global CGU1")
    require("subprocess.Popen(sys.argv[1:])" in blobs["tools/release_observe.py"]["head"]["text"],
            "release observer forwards unchanged argv")
    require(source["all_changed_files"] == [
        CLUSTER, "docs/convergence/source-manifest.json",
        "research/pr158-session-f/20261211/cluster-health/ci-followup/original-correctness-failure.log",
        "research/pr158-session-f/20261211/cluster-health/ci-followup/original-jobs.json",
        "research/pr158-session-f/20261211/cluster-health/ci-followup/receipt.json",
    ], "recorded full commit delta contains only one product source path")

    if args.repo:
        def git(*parts):
            return subprocess.check_output(["git", "-C", str(args.repo), *parts])
        require(git("rev-parse", HEAD + "^").decode().strip() == BASE, "live Git parent linkage")
        for label, commit in (("base", BASE), ("head", HEAD)):
            require(git("rev-parse", commit + "^{tree}").decode().strip() == source[label + "_tree"],
                    "live Git tree identity: " + label)
            for path, versions in blobs.items():
                require(git("show", commit + ":" + path) == versions[label]["text"].encode(),
                        "live Git source identity: " + label + " " + path)
        require(git("diff", "--no-ext-diff", "--name-only", BASE, HEAD).decode().splitlines()
                == source["all_changed_files"], "live Git full changed-file boundary")
        require(git("diff", "--no-ext-diff", BASE, HEAD, "--", CLUSTER)
                == (root / "source-equivalence.patch").read_bytes(), "live Git exact production patch")

    result = {
        "passed": True, "checks": len(checks), "check_names": checks,
        "run_id": RUN, "head_sha": HEAD, "source_base": BASE,
        "git_object_crosscheck": bool(args.repo), "health_tests": actual,
        "server_lib": {"announced": 169, "passed": 168, "failed": 0, "ignored": 1,
                       "filtered": 0, "summary_line": overall[0][0],
                       "nested_subprocess_summaries_excluded": len(nested),
                       "ignored_test": ignored[0]},
        "clippy": {"command": CLIPPY, "finished": True},
        "release": {"command": RELEASE, "returncode": 0,
                    "source_profile": profile, "service_codegen_units_override": 128,
                    "build_jobs": 2, "incremental": 0,
                    "scope": "default-feature release build and listed Linux fault gates"},
        "skipped_jobs": ["optimized-correctness", "native-service"],
        "boundaries": ["No new performance experiment or performance raw recomputation.",
                       "Four health tests ran in the workspace all-features dev/test suite.",
                       "Do not treat skipped optimized/native jobs or zero-test binaries as passes.",
                       "ThinLTO conclusion uses retained source profile, command, environment and successful build log; no ELF disassembly claim."],
    }
    text = json.dumps(result, ensure_ascii=False, indent=2) + "\n"
    if args.output:
        args.output.write_text(text)
    print(json.dumps({key: result[key] for key in ("passed", "checks", "run_id", "head_sha", "git_object_crosscheck", "server_lib")}, ensure_ascii=False))


if __name__ == "__main__":
    main()
