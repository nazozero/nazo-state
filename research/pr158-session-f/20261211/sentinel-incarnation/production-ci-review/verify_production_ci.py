#!/usr/bin/env python3
"""Read-only replay of retained production CI and source identity receipts."""
import argparse
import hashlib
import json
from pathlib import Path
import re
import subprocess
import zipfile

SHA = "83d3524db8f5baa29acd6bff16f3df7a8d0da430"
TREE = "efa00016c1f4fcbe7be9f7cde11d1b1a7258e314"
BASE = "4b416d3c74691510a3a2bec69d119de93d9d2979"
RUN = 48780281489
LOGS = {
    "production-correctness.log": (149966599441, "97dda9b41d710dc5266608cd65b8e22b2ca4a2f56244e2066e9dbb360a8314c2"),
    "production-release-correctness.log": (149966599828, "9e63475b526d3e933bb2a2f417cfe9349a59bdc27cecb84cabbddfacd9b182bb"),
}
TESTS = [
    "incarnation_tests::remove_readd_between_snapshots_replaces_same_auth_peers_and_timers",
    "incarnation_tests::stale_node_quorum_and_subscription_results_cannot_enter_readded_monitor",
    "peer_identity_tests::same_address_monitors_each_receive_health_and_info",
    "peer_identity_tests::same_address_monitors_keep_auth_rename_and_connection_reuse",
    "timeout_tests::promoted_reconfiguration_completes_before_timeout",
    "timeout_tests::promoted_timeout_keeps_committed_topology_and_reopen_agreement",
    "timeout_tests::promoted_timeout_save_failure_preserves_durable_recovery_target",
    "timeout_tests::unpromoted_timeout_aborts_without_publishing_candidate",
    "transition_tests::stale_completion_cannot_replace_a_newer_master_or_decision",
    "transition_tests::stale_timeout_cannot_abort_a_later_election_or_phase",
]


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--repo", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    root = Path(__file__).resolve().parent
    checks = 0

    def check(condition, label):
        nonlocal checks
        checks += 1
        if not condition:
            raise AssertionError(label)

    def git(*argv):
        return subprocess.check_output(["git", "-C", str(args.repo), *argv])

    remote = json.loads((root / "remote-ci-and-commit.json").read_text())
    commit = remote["commit"]
    check(commit["sha"] == SHA, "remote commit SHA")
    check(commit["tree"]["sha"] == TREE, "remote tree")
    check([p["sha"] for p in commit["parents"]] == [BASE], "only expected parent")
    check(git("rev-parse", SHA + "^{tree}").decode().strip() == TREE, "local Git tree")
    check(git("rev-parse", SHA + "^").decode().strip() == BASE, "local Git parent")
    jobs = {j["id"]: j for j in remote["jobs"]}
    logs = {}
    log_receipts = {}
    for filename, (job_id, expected) in LOGS.items():
        raw = (root / filename).read_bytes()
        digest = hashlib.sha256(raw).hexdigest()
        check(digest == expected, filename + " immutable hash")
        job = jobs[job_id]
        check(job["run_id"] == RUN, filename + " run identity")
        check(job["status"] == "completed" and job["conclusion"] == "success", filename + " successful job")
        check(all(s["status"] == "completed" and s["conclusion"] == "success" for s in job["steps"]), filename + " actual steps successful")
        text = re.sub(r"\x1b\[[0-9;]*m", "", raw.decode())
        text = re.sub(r"^\d{4}-\d{2}-\d{2}T\S+Z ", "", text, flags=re.M)
        check("\n" + SHA + "\n" in text, filename + " checkout SHA in log")
        check("Run python3 tools/source_manifest.py check" in text, filename + " source check ran")
        manifest_at = text.index("Run python3 tools/source_manifest.py check")
        manifest_end = text.index("##[group]", manifest_at)
        segment = text[manifest_at:manifest_end]
        check('"passed": true' in segment and '"files": 2492' in segment and '"failures": []' in segment, filename + " 2492 source files passed")
        logs[filename] = text
        log_receipts[filename] = {"job_id": job_id, "bytes": len(raw), "sha256": digest, "steps": [s["name"] for s in job["steps"]]}
    correctness = logs["production-correctness.log"]
    for test in TESTS:
        check("test sentinel::monitor::" + test + " ... ok" in correctness, "actual passing Sentinel test " + test)
    check("test result: ok. 166 passed; 0 failed; 1 ignored; 0 measured; 0 filtered out;" in correctness, "production lib 166 passed / 1 ignored")
    check("clippy --workspace --all-targets --all-features --locked -- -D warnings" in correctness, "strict Clippy invocation")
    check("cargo +1.100.0 test --workspace --all-features --locked" in correctness, "full features invocation")
    release = logs["production-release-correctness.log"]
    check("cargo +1.100.0 build --release --workspace --locked" in release, "default release build")
    check("passed 27 Linux admission controls" in release, "27 actual service admission controls")
    for token in ["tests/linux/ordered_pipeline.py", "tools/acceptance/check_write_contract.py", "tests/linux/write_contract.py", "tools/acceptance/check_directory_sync.py", "tools/acceptance/check_owned_many_faults.py"]:
        check(token in release, "actual release gate " + token)
    check("cargo +1.100.0 test --locked --features persistence --test write_contract --no-run" in release, "Native write ELF is debug, not release")
    check("cargo +1.100.0 test --locked --features persistence --test owned_many_durable --no-run" in release, "Native batch ELF is debug, not release")
    for skipped in [149966601696, 149966602153]:
        check(jobs[skipped]["conclusion"] == "skipped", "record actual skipped job")
    archive_path = "research/pr158-session-f/20261211/sentinel-incarnation/original-run-48776336813.zip"
    import io
    with zipfile.ZipFile(io.BytesIO(git("show", SHA + ":" + archive_path))) as archive:
        source = json.loads(archive.read("candidate-build/manifest.json"))["source_sha256"]
    check(len(source) == 520, "actual research source input count")
    for path, digest in source.items():
        check(hashlib.sha256(git("show", SHA + ":" + path)).hexdigest() == digest, "production source equals tested candidate " + path)
    result = {
        "schema": "f-sentinel-production-ci-review/v1",
        "product": SHA,
        "tree": TREE,
        "parent": BASE,
        "run": RUN,
        "run_url": f"https://github.com/nazozero/nazo-state/actions/runs/{RUN}",
        "checks": checks,
        "failures": 0,
        "logs": log_receipts,
        "research_candidate_source_files_equal_product": len(source),
        "sentinel_exact_names_observed_ok": TESTS,
        "production_server_lib": {"passed": 166, "failed": 0, "ignored": 1},
        "research_o0_lib": {"passed": 166, "failed": 0, "ignored": 0},
        "skipped_jobs": ["native-service", "optimized-correctness"],
        "limits": [
            "No new build, service test or benchmark was executed during this review.",
            "The production service is default ThinLTO; Native write/batch fault binaries are debug.",
            "No throughput, P99, CPU or memory benefit is inferred from correctness.",
            "Research artifact has ELF hash receipts, not ELF bytes for a local binary rehash.",
        ],
    }
    args.output.write_text(json.dumps(result, indent=2) + "\n")
    print(json.dumps({"checks": checks, "failures": 0, "source_inputs_equal": len(source), "production_server_lib": result["production_server_lib"]}))


if __name__ == "__main__":
    main()
