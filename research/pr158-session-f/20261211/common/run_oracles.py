#!/usr/bin/env python3
"""Run exact common parent/candidate oracles; preserve every process result."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import signal
import subprocess
import time

GROUPS = {
    "cluster-save": [
        ("cluster::pending_tests::shared_configuration_prepare_failure_fences_routing", False),
        ("cluster::pending_tests::shared_configuration_rename_failure_fences_routing", False),
        ("cluster::pending_tests::private_configuration_prepare_failure_preserves_live_routing", True),
        ("cluster::pending_tests::shared_configuration_save_publishes_before_success", True),
    ],
    "sentinel-timeout": [
        ("sentinel::monitor::timeout_tests::promoted_timeout_keeps_committed_topology_and_reopen_agreement", False),
        ("sentinel::monitor::timeout_tests::promoted_timeout_save_failure_preserves_durable_recovery_target", False),
        ("sentinel::monitor::timeout_tests::unpromoted_timeout_aborts_without_publishing_candidate", True),
        ("sentinel::monitor::timeout_tests::promoted_reconfiguration_completes_before_timeout", True),
    ],
    "primary-owner": [
        ("replication::primary::tests::normal_worker_exit_releases_registration_ack_and_client", True),
        ("replication::primary::tests::spawn_failure_releases_registration_ack_and_client", True),
        ("replication::primary::tests::worker_unwind_releases_registration_ack_and_client", False),
        ("replication::primary::tests::attach_keeps_64_peer_limit_and_full_rdb_only_is_unregistered", True),
        ("replication::primary::tests::partial_rdb_only_stays_registered_until_its_transport_exits", True),
    ],
    "role-admission": [
        ("replication::follower::tests::direct_role_changes_wait_for_an_admitted_write_to_publish", False),
        ("replication::follower::tests::exec_role_changes_wait_for_an_admitted_write_to_publish", False),
        ("replication::follower::tests::ordinary_reads_keep_nonexclusive_replication_admission", True),
    ],
    "cluster-health": [
        ("cluster::health_tests::health_matches_reference_across_roles_failures_and_liveness", True),
        ("cluster::health_tests::health_matches_reference_with_five_primaries", True),
        ("cluster::health_tests::health_ignores_replica_slot_copies_and_slotless_failed_primaries", True),
        ("cluster::health_tests::health_matches_reference_during_slot_and_role_transitions", True),
    ],
}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", required=True, type=Path)
    parser.add_argument("--output", required=True, type=Path)
    parser.add_argument("--variant", choices=["parent", "candidate"], required=True)
    parser.add_argument("--started-utc", required=True)
    parser.add_argument("--group", action="append", choices=list(GROUPS))
    parser.add_argument("--timeout", type=float, default=120)
    args = parser.parse_args()
    args.output.mkdir(parents=True, exist_ok=False)
    binary = args.binary.resolve(strict=True)
    listing = subprocess.run([str(binary), "--list"], capture_output=True, text=True, check=True)
    (args.output / "test-list.txt").write_text(listing.stdout)
    known = {line.removesuffix(": test") for line in listing.stdout.splitlines() if line.endswith(": test")}
    chosen = [(group, test, expected) for group in (args.group or GROUPS) for test, expected in GROUPS[group]]
    missing = [test for _, test, _ in chosen if test not in known]
    if missing:
        raise RuntimeError(f"missing exact oracle names: {missing}")
    results = []
    receipt = dict(variant=args.variant, started_utc=args.started_utc, binary=str(binary),
                   binary_sha256=hashlib.sha256(binary.read_bytes()).hexdigest(),
                   groups=args.group or list(GROUPS), results=results)
    for group, test, parent_pass in chosen:
        command = [str(binary), test, "--exact", "--nocapture", "--test-threads=1"]
        began = time.monotonic()
        child = subprocess.Popen(command, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                                 text=True, start_new_session=True)
        timed_out = False
        try:
            stdout, _ = child.communicate(timeout=args.timeout)
        except subprocess.TimeoutExpired:
            timed_out = True
            os.killpg(child.pid, signal.SIGKILL)
            stdout, _ = child.communicate()
        elapsed = time.monotonic() - began
        name = test.replace("::", "__") + ".log"
        (args.output / name).write_text(stdout)
        actual = child.returncode == 0 and not timed_out
        expected = parent_pass if args.variant == "parent" else True
        result = dict(group=group, test=test, command=command, exit=child.returncode,
                      timeout=timed_out, seconds=elapsed, passed=actual,
                      expected_passed=expected, matches_expected=actual == expected,
                      output=name, output_sha256=hashlib.sha256(stdout.encode()).hexdigest())
        results.append(result)
        (args.output / "results.json").write_text(json.dumps(receipt, indent=2) + "\n")
        print(json.dumps(result), flush=True)
    receipt["complete"] = True
    receipt["passed"] = sum(r["passed"] for r in results)
    receipt["failed"] = len(results) - receipt["passed"]
    receipt["all_match_expected"] = all(r["matches_expected"] for r in results)
    (args.output / "results.json").write_text(json.dumps(receipt, indent=2) + "\n")
    return 0 if receipt["all_match_expected"] else 1


if __name__ == "__main__":
    raise SystemExit(main())
