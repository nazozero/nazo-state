#!/usr/bin/env python3
"""Finite crash oracle for a two-shard epoch + manifest protocol."""

from __future__ import annotations

import argparse
import itertools
import json
from pathlib import Path


PREDECESSORS: dict[str, frozenset[str]] = {
    "write:s0": frozenset(),
    "write:s1": frozenset(),
    "sync:s0": frozenset({"write:s0"}),
    "sync:s1": frozenset({"write:s1"}),
    "manifest_write": frozenset({"sync:s0", "sync:s1"}),
    "manifest_file_sync": frozenset({"manifest_write"}),
    "manifest_rename": frozenset({"manifest_file_sync"}),
    "manifest_dir_sync": frozenset({"manifest_rename"}),
    "strong_ack": frozenset({"manifest_dir_sync"}),
    "reclaim_old": frozenset({"manifest_dir_sync"}),
}

EVENTS = tuple(PREDECESSORS)


def enumerate_schedules() -> list[tuple[str, ...]]:
    """Enumerate every linear extension of the required safe-protocol DAG."""
    result: list[tuple[str, ...]] = []

    def visit(done: tuple[str, ...]) -> None:
        if len(done) == len(EVENTS):
            result.append(done)
            return
        completed = set(done)
        ready = sorted(
            event
            for event in EVENTS
            if event not in completed and PREDECESSORS[event].issubset(completed)
        )
        for event in ready:
            visit((*done, event))

    visit(())
    return result


def crash_recovery_options(prefix: frozenset[str]) -> list[dict[str, object]]:
    """Possible manifest outcomes at a crash under ordinary fsync semantics."""
    if "manifest_dir_sync" in prefix:
        selected_generations = (1,)
    elif "manifest_rename" in prefix:
        # Rename without parent-directory fsync may recover as old or new.
        selected_generations = (0, 1)
    else:
        selected_generations = (0,)

    old_available = "reclaim_old" not in prefix
    all_shards_synced = {"sync:s0", "sync:s1"}.issubset(prefix)
    results: list[dict[str, object]] = []
    for generation in selected_generations:
        if generation == 0:
            results.append(
                {
                    "generation": 0,
                    "recoverable": old_available,
                    "reason": "old manifest selects the retained base generation",
                }
            )
        else:
            results.append(
                {
                    "generation": 1,
                    "recoverable": all_shards_synced,
                    "reason": "new manifest selects the epoch only after both shard syncs",
                }
            )
    return results


def safe_protocol_audit() -> dict[str, object]:
    schedules = enumerate_schedules()
    checkpoint_count = 0
    outcome_count = 0
    ack_cut_count = 0
    all_valid = True
    for schedule in schedules:
        for cut in range(len(schedule) + 1):
            prefix = frozenset(schedule[:cut])
            checkpoint_count += 1
            if "strong_ack" in prefix:
                ack_cut_count += 1
            options = crash_recovery_options(prefix)
            outcome_count += len(options)
            for option in options:
                if not option["recoverable"]:
                    all_valid = False
                if "strong_ack" in prefix and option["generation"] != 1:
                    all_valid = False
                if "reclaim_old" in prefix and option["generation"] != 1:
                    all_valid = False
    return {
        "safe_event_schedules": len(schedules),
        "ordered_crash_cutpoints": checkpoint_count,
        "manifest_outcomes_checked": outcome_count,
        "cutpoints_with_strong_ack": ack_cut_count,
        "all_outcomes_recoverable": all_valid,
        "no_acknowledged_epoch_lost": all_valid,
    }


SHARD_STATUSES: dict[str, tuple[int, ...]] = {
    "not_written": (0,),
    "partial_write_crc_invalid": (0,),
    "complete_write_unsynced": (0, 1),
    "sync_completed": (1,),
}


def enumerate_local_recoveries() -> list[dict[str, object]]:
    """Enumerate per-shard latest-valid-frame recovery for all status pairs."""
    outcomes: list[dict[str, object]] = []
    for status0, status1 in itertools.product(SHARD_STATUSES, repeat=2):
        for gen0, gen1 in itertools.product(
            SHARD_STATUSES[status0], SHARD_STATUSES[status1]
        ):
            outcomes.append(
                {
                    "statuses": {"s0": status0, "s1": status1},
                    "selected_generations": [gen0, gen1],
                    "selected_frames_crc_valid": True,
                    "logical_transaction_atomic": gen0 == gen1,
                }
            )
    return outcomes


def enumerate_manifest_freshness_cases() -> list[dict[str, object]]:
    """CRC validity does not encode the highest generation acknowledged."""
    return [
        {
            "returned_ack_epoch": ack_epoch,
            "recovered_manifest_epoch": recovered_epoch,
            "manifest_crc_valid": True,
            "violates_strong_ack": recovered_epoch < ack_epoch,
        }
        for ack_epoch, recovered_epoch in itertools.product((0, 1), repeat=2)
    ]


def build_result() -> dict[str, object]:
    schedules = enumerate_schedules()
    audit = safe_protocol_audit()
    local_outcomes = enumerate_local_recoveries()
    mixed = next(
        outcome
        for outcome in local_outcomes
        if outcome["statuses"] == {"s0": "sync_completed", "s1": "partial_write_crc_invalid"}
        and outcome["selected_generations"] == [1, 0]
    )

    safe_schedule = next(
        schedule
        for schedule in schedules
        if schedule.index("manifest_rename") < schedule.index("manifest_dir_sync")
    )
    # A crash at this cut may recover either the old or the new manifest.
    rename_cut = safe_schedule.index("manifest_dir_sync")
    rename_prefix = frozenset(safe_schedule[:rename_cut])
    rename_outcomes = crash_recovery_options(rename_prefix)

    old_crc_rollback = next(
        case
        for case in enumerate_manifest_freshness_cases()
        if case["returned_ack_epoch"] == 1
        and case["recovered_manifest_epoch"] == 0
    )
    old_crc_rollback["scope"] = (
        "external rollback or storage violating a successful directory-sync guarantee; "
        "CRC alone cannot detect freshness rollback"
    )

    io_uring_counterexample = {
        "submitted_sqes": ["write:s0", "fsync:s0"],
        "completion_order": ["fsync_cqe:s0", "write_cqe:s0"],
        "ack_after": "fsync_cqe:s0",
        "crash_before": "write_cqe:s0",
        "recovered_epoch": 0,
        "strong_ack_lost_update": True,
        "why": "Submission order alone does not order execution/completion; the fsync can finish before the write.",
    }

    early_reclaim = {
        "completed_before_crash": [
            "write:s0",
            "write:s1",
            "sync:s0",
            "sync:s1",
            "manifest_write",
            "manifest_file_sync",
            "manifest_rename",
            "reclaim_old",
        ],
        "manifest_dir_sync_completed": False,
        "possible_manifest_after_crash": [0, 1],
        "old_generation_retained": False,
        "old_manifest_outcome_recoverable": False,
        "failure": "Rename may roll back to the CRC-valid old manifest after crash, but its referenced data was reclaimed.",
    }

    premature_ack = {
        "completed_before_ack": [],
        "ack_kind": "instant_on_enqueue",
        "possible_recovered_generation": 0,
        "acknowledged_update_survives": False,
    }
    write_complete_ack = {
        "completed_before_ack": ["write:s0", "write:s1"],
        "shard_syncs_completed": [],
        "ack_kind": "write_complete_without_sync",
        "possible_recovered_generation": 0,
        "acknowledged_update_survives_power_loss": False,
    }
    ack_before_dir_sync = {
        "completed_before_ack": [
            "write:s0",
            "write:s1",
            "sync:s0",
            "sync:s1",
            "manifest_write",
            "manifest_file_sync",
            "manifest_rename",
        ],
        "manifest_dir_sync_completed": False,
        "ack_epoch": 1,
        "possible_manifest_after_crash": [0, 1],
        "old_generation_retained": True,
        "acknowledged_update_can_be_lost": True,
    }

    dependency_counterexample = {
        "same_epoch": 1,
        "events": [
            {"id": "A", "shard": "s0", "action": "write x=1"},
            {"id": "B", "shard": "s1", "action": "read x=1; write y=1", "depends_on": ["A"]},
        ],
        "crash_state": {"s0": {"generation": 0, "crc_valid": True}, "s1": {"generation": 1, "crc_valid": True}},
        "recovered": {"x": 0, "y": 1},
        "read_from_closed": False,
        "fix_in_model": "Do not publish the epoch manifest until the durable recovery set includes every shard frame for the dependency-closed epoch.",
    }

    partial_sync_manifest = {
        "completed_before_manifest_publish": ["write:s0", "sync:s0", "write:s1"],
        "s1_state": "partial or unsynchronized; only old CRC-valid frame is guaranteed",
        "manifest_epoch": 1,
        "recovered_generations": [1, 0],
        "all_selected_frames_crc_valid": True,
        "logical_transaction_atomic": False,
    }

    return {
        "oracle": "two-shard finite crash-state model; no engine or hardware execution",
        "assumptions": {
            "unit": "one logical epoch atomically updates one record in each shard",
            "frame_integrity": "partial final frames fail CRC and are ignored; old and complete new frames can both have valid CRCs",
            "manifest_protocol": "write temp manifest, fsync temp file, atomic rename, fsync parent directory",
            "manifest_selection": "one authoritative recovery point identifies every participating shard and its committed watermark; recovery ignores newer orphan shard frames",
            "sync_model": "successful per-shard sync stabilizes its completed frame under the declared OS/device contract",
            "crash_model": "before directory sync, rename may recover old or new; after directory sync, new manifest is selected",
            "rollback_model": "external rollback after successful sync is out of the ordinary crash model and requires a freshness witness to detect",
        },
        "safe_protocol": {
            "required_order": [
                "all shard frame writes complete",
                "all participating shard syncs complete after their writes",
                "manifest temp write completes",
                "manifest temp file sync completes",
                "atomic manifest rename completes",
                "manifest parent-directory sync completes",
                "strong ACK may return",
            ],
            "old_generation_reclaim": "only after manifest directory sync; keeping it longer is safe",
            "audit": audit,
        },
        "enumerations": {
            "shard_storage_statuses_per_shard": list(SHARD_STATUSES),
            "shard_status_pairs": len(SHARD_STATUSES) ** 2,
            "per_shard_recovery_outcomes": len(local_outcomes),
            "mixed_generation_crc_valid_outcomes": sum(
                outcome["selected_frames_crc_valid"]
                and not outcome["logical_transaction_atomic"]
                for outcome in local_outcomes
            ),
            "crc_valid_ack_vs_manifest_combinations": len(enumerate_manifest_freshness_cases()),
        },
        "minimal_counterexamples": {
            "same_epoch_is_not_atomic_publish": {
                "both_shard_writes_tagged_epoch": 1,
                **mixed,
            },
            "manifest_after_partial_shard_sync": partial_sync_manifest,
            "io_uring_write_fsync_reordering": io_uring_counterexample,
            "instant_ack_can_lose_latest_update": premature_ack,
            "write_complete_ack_is_not_power_loss_durable": write_complete_ack,
            "ack_before_directory_sync_can_lose_manifest": ack_before_dir_sync,
            "rename_before_directory_sync": {
                "completed_cut": sorted(rename_prefix),
                "possible_recovered_generations": [x["generation"] for x in rename_outcomes],
                "old_generation_retained": True,
                "strong_ack_returned": False,
                "valid_outcomes": all(x["recoverable"] for x in rename_outcomes),
            },
            "premature_old_generation_reclaim": early_reclaim,
            "crc_does_not_prove_generation_freshness": old_crc_rollback,
            "read_after_write_dependency": dependency_counterexample,
        },
        "necessary_condition": "A strong ACK for epoch e is sound only after every shard frame in its dependency-closed recovery set is fully written and durably synced after the writes, then one manifest selecting e is file-synced, atomically published, and parent-directory-synced; the previous recovery base stays available until that publication is durable.",
        "not_proved": [
            "throughput or io_uring performance",
            "specific kernel/filesystem/device crash behavior",
            "power-loss behavior beyond the declared successful-sync contract",
            "anti-rollback detection without an external monotonic witness",
            "large shard counts, concurrent epoch overlap, or real engine integration",
        ],
        "sources": {
            "io_uring_order": "https://man7.org/linux/man-pages/man2/io_uring_enter.2.html",
            "fsync_directory_entry": "https://man7.org/linux/man-pages/man2/fsync.2.html",
        },
    }


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("--output", type=Path, default=None)
    args = parser.parse_args()
    result = build_result()
    rendered = json.dumps(result, ensure_ascii=False, indent=2) + "\n"
    if args.output is not None:
        args.output.write_text(rendered, encoding="utf-8")
    print(rendered, end="")


if __name__ == "__main__":
    main()
