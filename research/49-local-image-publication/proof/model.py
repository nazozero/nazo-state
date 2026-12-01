"""Incremental checks for d7391484's unmodeled ticket/TTL and namespace boundaries."""
import json
from collections import Counter


def utc(t):
    # Monotone wall with a positive change in offset; no backward time is needed.
    return 100 + t + (2 if t >= 5 else 0)


def snapshot(record, mono, wall):
    if record is None:
        return None
    value, deadline = record
    if deadline is not None:
        if deadline <= mono:
            return None
        deadline = wall + (deadline - mono)
    return value, deadline


def visible(image, wall):
    return tuple(record if record is None or record[1] is None or wall < record[1]
                 else None for record in image)


def apply(state, frame):
    for key, record in frame.items():
        state[key] = record


def schedules(conflict):
    # Actual writes own their affected shards from before issuance until publish.
    # WAL sync follows issuance order. A completed disjoint writer can publish late.
    deps = {"I0": (), "S0": ("I0",), "P0": ("S0",),
            "I1": ("P0",) if conflict else ("I0",),
            "S1": ("I1", "S0"), "P1": ("S1",),
            "C": (), "X": ("C",), "Y": ("X",), "H": ("Y",)}
    def extend(prefix):
        if len(prefix) == len(deps):
            yield prefix
            return
        for event, pre in deps.items():
            if event not in prefix and all(e in prefix for e in pre):
                yield from extend(prefix + (event,))
    yield from extend(())


def find_cut_checks():
    counts = Counter()
    # Native deleted, never-expiring, already expired, or expiring on either side of C.
    # Renewals and cancellation each encode a complete value, even if only TTL changed.
    init = [("oldL", 5), ("oldR", 8)]
    histories = [
        ({0: ("newL", 8), 1: None}, {1: ("reinsert", None)}),
        ({1: ("newR", 7)}, {0: None, 1: ("renew", 12)}),
        ({0: ("newL", None)}, {1: ("newR", 9)}),
        ({0: None}, {1: None}),
        ({0: ("newL", 2)}, {0: ("newerL", 11), 1: ("newR", None)}),
    ]
    for frames in histories:
        conflict = not frames[0].keys().isdisjoint(frames[1].keys())
        for schedule in schedules(conflict):
            for order in ((0, 1), (1, 0)):
                stages = [0, 0]  # 1=issued, 2=synced, 3=memory published
                state = init.copy()
                local = [None, None]
                wal = []
                possible = True
                needs_exclusive = False
                for t, event in enumerate(schedule):
                    if event[0] in "ISP":
                        i = int(event[1])
                        if event[0] == "I":
                            stages[i] = 1
                            wal.append({k: snapshot(v, t, utc(t)) for k, v in frames[i].items()})
                        elif event[0] == "S":
                            stages[i] = 2
                        else:
                            stages[i] = 3
                            apply(state, frames[i])
                    elif event == "C":
                        clock = t, utc(t)
                        issued = sum(s > 0 for s in stages)
                        stages_at_cut = tuple(stages)
                        # Serial oracle uses every eventual successful issue through C,
                        # even when a holder is still inside physical I/O or publication.
                        anchor = init.copy()
                        for frame in frames[:issued]:
                            apply(anchor, frame)
                        oracle_base = [snapshot(v, *clock) for v in anchor]
                    elif event in ("X", "Y"):
                        key = order[event == "Y"]
                        if any(s in (1, 2) and key in frame for s, frame in zip(stages, frames)):
                            possible = False
                            break
                        local[key] = snapshot(state[key], *clock)
                        if local[key] is not None and local[key][1] is not None:
                            if sum(s > 0 for s in stages) != issued:
                                needs_exclusive = True
                            else:
                                # No post-C writer can mutate a held read-locked shard.
                                assert local[key] == oracle_base[key]
                    else:
                        synced = sum(s > 1 for s in stages)
                        assert issued <= synced
                        candidate = local.copy()
                        oracle = oracle_base.copy()
                        for frame in wal[issued:synced]:
                            apply(candidate, frame)
                            apply(oracle, frame)
                        assert candidate == oracle, (candidate, oracle, frames, schedule)
                        # The durable absolute deadline and the value match, hence also
                        # all later UTC comparison results, including equality and after downtime.
                        for reopen in range(100, 118):
                            assert visible(candidate, reopen) == visible(oracle, reopen)
                        counts["schedules_through_cut"] += 1
                        counts["range_guard_fallback" if needs_exclusive else "range_guard_local"] += 1
                        counts["utc_comparisons"] += 18
                        counts["issued_unsynced_at_C"] += 1 in stages_at_cut
                        counts["synced_unpublished_at_C"] += 2 in stages_at_cut
                        counts["pending_at_H"] += 1 in stages
                        counts["completed_unpublished_at_H"] += 2 in stages
                        break
                if not possible:
                    counts["excluded_by_shard_lock"] += 1
    return counts


def namespace_checks():
    # Durable old and new inode contents both recover the two committed keys at H.
    # The old representation has a different history. Temp names are never candidates.
    # An unsynced same-directory replacement permits either coherent binding here.
    stages = {
        "partial_temp": ("old",), "base_ready": ("old",),
        "suffix_partial": ("old",), "replacement_synced": ("old",),
        "renamed": ("old", "new"), "directory_synced": ("new",),
        "adopted": ("new",)
    }
    # On the second crash explicitly exercise first recovery before admitting writes.
    # Prior to the reopen-directory fsync no ACK depends on the transient selection.
    counts = Counter()
    forms = {"old": (((0, "v0"), (1, "v0")), ((0, "v1"), (1, "v1"))),
             "new": (((0, "v0"), (1, "v1")), ((0, "v1"), (1, "v1")))}
    recovery = ("read", "short_tail_truncated", "wal_fsynced", "directory_fsynced",
                "append_header_part", "append_payload_part", "append_complete_unsynced",
                "synced_before_ack", "acked")
    def replay(frames):
        values = [None, None]
        for f in frames:
            apply(values, dict(f))
        return tuple(values)
    for stage, first_choices in stages.items():
        for first in first_choices:
            assert replay(forms[first]) == ("v1", "v1")
            for j, step in enumerate(recovery):
                # Conservative overapproximation: before the reopen-directory fence,
                # a second crash may show any first-crash-eligible binding.
                names = first_choices if j < 3 else (first,)
                for second in names:
                    for tail in (("none", "short") if j in (4, 5) else
                                 ("none", "short", "complete", "bad_crc") if j == 6 else
                                 ("complete",) if j >= 7 else ("none",)):
                        if tail == "bad_crc":
                            # Permissible torn write of a fully sized, unacknowledged frame.
                            # Existing recovery must fail closed, not return the old state.
                            counts["complete_bad_crc_fatal_outcomes"] += 1
                            continue
                        extra = (((0, "v2"), (1, "v2")),) if tail == "complete" else ()
                        state = replay(forms[second] + extra)
                        assert state == (("v2", "v2") if tail == "complete" else ("v1", "v1"))
                        if j >= 7:
                            assert state == ("v2", "v2")
                        counts["double_crash_states"] += 1
                        counts["short_final_unacked"] += tail == "short"
    return counts


def counterexamples():
    # Both native keys have the same deadline. Wall time advances 9,999 ticks
    # while monotonic advances 10,002 ticks. Both clocks move forward.
    pair = (0, 100_000)
    close_to_deadline = ("v", 10_000)
    before = snapshot(close_to_deadline, *pair)
    reopen = 109_999
    assert visible([before, before], reopen) == (before, before)
    assert visible([before, None], reopen) == (before, None)
    # Applying a delta to an expired newer Put by merely skipping it revives an old value.
    prior = ("stale", None)
    update = ("expired", 104)
    assert visible([update], 104) == (None,)
    assert visible([prior], 104) == (prior,)
    # Finite analog of SystemTime/Instant upper representability bound.
    limit = 1023
    d = 1010
    anchor_m, anchor_w = 100, 110
    put_m, put_w = 105, 111
    reopen_m, reopen_w = 117, 112
    encoded_at_anchor = anchor_w + d - anchor_m
    encoded_in_suffix = put_w + d - put_m
    assert 0 <= encoded_in_suffix <= encoded_at_anchor <= limit
    assert reopen_m + encoded_at_anchor - reopen_w > limit
    assert reopen_m + encoded_in_suffix - reopen_w <= limit
    # If this was a new post-C Put, the first-live-TTL guard must fall back;
    # when it is instead a pre-C Put deleted before capture, no TTL is emitted.
    # The latter can remove a historical range error of the serial C reference.
    old_through_h = ("v1", "v1")
    new_after_ack = ("v2", "v2")
    unfenced_name_states = {old_through_h, new_after_ack}
    assert any(s != new_after_ack for s in unfenced_name_states)
    return {
      "range_guard": {"finite_limit": limit, "put_after_C_native_deadline": d,
        "C_mono_wall": [anchor_m, anchor_w], "issue_mono_wall": [put_m, put_w],
        "reopen_mono_wall": [reopen_m, reopen_w],
        "dirty_base_recovered_mono": reopen_m + encoded_at_anchor - reopen_w,
        "suffix_recovered_mono": reopen_m + encoded_in_suffix - reopen_w,
        "dirty_base_action": "fallback before encoding live TTL when next_ticket differs",
        "reverse_error": "a deleted pre-C extreme deadline can disappear before local sampling"},
      "clock_without_sweep_exclusion": {
        "anchor_mono_wall": pair, "equal_native_deadlines": [10_000, 10_000],
        "capture_first_mono": 9_999, "sweep_both_mono": 10_001,
        "capture_second_mono": 10_002, "reopen_wall": reopen,
        "one_cut_outcomes": ["both live", "both absent"],
        "split_without_sweep_exclusion": ["live", "absent"]},
      "using_each_capture_time_even_without_sweep": "same split if second snapshot filters its elapsed deadline",
      "expired_put_at_exact_reopen_utc": "must delete prior incarnation",
      "early_adopt": "rename succeeds, then data sync+ACK on new before directory fence; old name may return without ACKed transaction",
      "reopen_before_directory_fence": "first crash exposes new name at unsynced rename; ACK a new transaction; second crash can select old binding in the model",
    }


if __name__ == "__main__":
    print(json.dumps({"ticket_ttl": find_cut_checks(), "publication": namespace_checks(),
                      "witnesses": counterexamples()}, indent=2))
