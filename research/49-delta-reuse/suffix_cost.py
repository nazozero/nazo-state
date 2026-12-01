"""Replay the pinned-lane counterexample using a volatile EOF bookmark per lane.

python3 suffix_cost.py --output evidence/suffix.json
"""
from collections import Counter
import argparse
import json
import os
from pathlib import Path
import platform
import subprocess
import sys
import tempfile

from measure import GROUP, Meter, PROBE, storage, value


def counted(phases, meter, phase, fn):
    result, stats = meter.measure(fn)
    phases.setdefault(phase, Counter()).update(stats)
    return result


def fixture(Store, meter, root, cold_size):
    path = root / f"suffix-{cold_size}"
    phases = {}
    def charge(name, fn):
        return counted(phases, meter, name, fn)

    db = charge("create", lambda: Store.create(path, lanes=3))
    files = [path / f"lane-{lane}" for lane in range(3)]
    seeds = {}
    prefixes = []
    for lane, file in enumerate(files):
        key = lane + 1
        seeds[key] = bytes([key]) * cold_size
        charge("seed", lambda: db.commit(lane, {key: seeds[key]}))
        charge("mark", lambda: db.mark(lane))
        prefixes.append(file.read_bytes())  # Outside the measured store call.
    initial = storage(path)
    rounds = []
    for turn in range(6):
        for step in range(GROUP):
            i = 1 + turn * GROUP + step
            charge("hot", lambda: db.commit(i % 3, {0: value(i)}))
        before = storage(path)
        accepted = []
        for lane in range(3):
            outcome, stats = meter.measure(lambda: db.trim(lane))
            assert outcome is (lane != (i % 3)), (turn, lane, i, outcome)
            name = "trim_accepted" if outcome else "trim_refused"
            phases.setdefault(name, Counter()).update(stats)
            if outcome:
                accepted.append(lane)
        after = storage(path)
        rounds.append({"operations": i, "successful_trims": accepted,
                       "pre_trim_logical_bytes": before["file_logical_bytes"],
                       "post_trim_logical_bytes": after["file_logical_bytes"],
                       "pre_trim_allocated_bytes": before["file_allocated_bytes"],
                       "post_trim_allocated_bytes": after["file_allocated_bytes"]})
    end = storage(path)
    def verify(expected_hot):
        assert db.get(0) == value(expected_hot)
        assert all(db.get(k) == v for k, v in seeds.items())
        assert db.get(4) is None
    def check_prefixes():
        for file, expected in zip(files, prefixes):
            with file.open("rb") as contents:
                assert contents.read(len(expected)) == expected
    charge("close", db.close)
    check_prefixes()
    db = charge("strict_reopen", lambda: Store.open(path, lanes=3))
    charge("check_keys", lambda: verify(i))

    # The last hot owner's lane has a real suffix. After the handoff commit its
    # suffix is entirely obsolete. Only the mark disappeared across restart.
    old_lane, next_lane = i % 3, (i + 1) % 3
    old_len = files[old_lane].stat().st_size
    old_remaining = old_len - len(prefixes[old_lane])
    assert old_remaining > 0
    charge("post_restart_handoff", lambda: db.commit(next_lane, {0: value(i + 1)}))
    assert charge("trim_without_mark", lambda: db.trim(old_lane)) is False
    assert files[old_lane].stat().st_size == old_len
    charge("close", db.close)
    db = charge("second_reopen", lambda: Store.open(path, lanes=3))
    charge("recheck_keys", lambda: verify(i + 1))
    charge("close", db.close)
    check_prefixes()

    assert phases["trim_accepted"]["ftruncate"] == 12
    assert phases["trim_accepted"]["fdatasync_file"] + phases["trim_accepted"]["fsync_file"] == 12
    assert not phases["trim_refused"]["ftruncate"]
    assert not phases["trim_without_mark"]["ftruncate"]
    assert phases["hot"]["read_bytes"] == 0 and phases["hot"]["write_bytes"] == 96 * 64
    return {"cold_value_bytes": cold_size, "hot_operations": 96, "trim_attempts": 18,
            "successful_trims": 12, "declined_live_suffixes": 6,
            "verified_verbatim_cold_prefix_bytes": sum(map(len, prefixes)),
            "obsolete_positive_suffix_bytes_after_reopen": old_remaining,
            "initial": initial, "final_after_96": end, "rounds": rounds,
            "max_sampled_logical_bytes_before_trim": max(r["pre_trim_logical_bytes"] for r in rounds),
            "max_sampled_allocated_bytes_before_trim": max(r["pre_trim_allocated_bytes"] for r in rounds),
            "phase_totals": phases}


def pinned_after_marks(Store, meter, root):
    path = root / "live-in-every-suffix"
    db = Store.create(path, lanes=3)
    for lane in range(3):
        db.commit(lane, {lane + 1: value(lane + 1)})
        db.mark(lane)
        db.commit(lane, {lane + 4: value(lane + 4)})
    sizes = [storage(path)["file_logical_bytes"]]
    declined = Counter()
    for turn in range(2):
        for step in range(6):
            i = 1 + 6 * turn + step
            db.commit(i % 3, {0: value(i)})
        for lane in range(3):
            ok, counts = meter.measure(lambda: db.trim(lane))
            assert not ok
            declined.update(counts)
        sizes.append(storage(path)["file_logical_bytes"])
    db.close()
    db = Store.open(path, lanes=3)
    assert all(db.get(k) == value(k) for k in range(1, 7)) and db.get(0) == value(12)
    db.close()
    assert sizes == [384, 768, 1152] and not declined["ftruncate"]
    return {"hot_operations": 12, "declined_trims": 6, "seven_keys_verified": True,
            "logical_bytes_after_0_6_12_updates": sizes, "trim_totals": declined}


def child(root, control):
    from store import Store
    meter = Meter()
    try:
        self_check = meter.check(root)
        arms = {str(size): fixture(Store, meter, root, size) for size in (32, 4096)}
        negative = pinned_after_marks(Store, meter, root)
    finally:
        os.close(meter.io)
    baseline = json.loads(control.read_text())
    mount = subprocess.check_output(["findmnt", "-n", "-o", "FSTYPE", "-T", str(root)], text=True).strip()
    assert mount == baseline["mount_type"]
    prior = baseline["all_lanes_pinned"]
    assert prior["hot"] == arms["32"]["phase_totals"]["hot"]
    assert arms["32"]["phase_totals"]["hot"] == arms["4096"]["phase_totals"]["hot"]
    return {"platform": platform.platform(), "python": sys.version.split()[0],
            "mount_type": mount,
            "filesystem": subprocess.check_output(["stat", "-f", "-c", "%T (%t)", str(root)], text=True).strip(),
            "method": "Linux per-thread I/O counters and LD_PRELOAD sync/truncate counts from measure.py. "
                      "st_blocks*512 is allocated file space on this mount. Prefix comparisons and "
                      "stat sampling are test-oracle I/O outside the engine phases.",
            "instrumentation_control": self_check, "cold_size_arms": arms,
            "live_frame_after_every_bookmark": negative,
            "matched_previous_whole_lane_control": {"receipt": "evidence/" + control.name + "#all_lanes_pinned",
                "final_logical_bytes": prior["logical_bytes_after_each_16_updates"][-1],
                "hot_operations": prior["hot_operations"], "refused_reclaim_calls": prior["refused_reclaim_calls"],
                "strict_reopen_read_bytes": prior["strict_reopen"]["read_bytes"]}}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", type=Path)
    parser.add_argument("--control", type=Path, default=Path(__file__).resolve().parent / "evidence/measure.json")
    parser.add_argument("--workdir", type=Path)
    parser.add_argument("--child", type=Path, help=argparse.SUPPRESS)
    args = parser.parse_args()
    if args.child:
        print(json.dumps(child(args.child, args.control), indent=2, sort_keys=True))
        return
    with tempfile.TemporaryDirectory(dir=args.workdir) as tmp:
        root = Path(tmp).resolve()
        lib = root / "probe.so"
        subprocess.run(["cc", "-shared", "-fPIC", "-O2", "-Wall", "-Wextra", "-x", "c", "-",
                        "-o", str(lib), "-ldl"], input=PROBE, text=True, check=True)
        preload = str(lib) + (":" + os.environ["LD_PRELOAD"] if os.environ.get("LD_PRELOAD") else "")
        raw = subprocess.check_output([sys.executable, str(Path(__file__).resolve()), "--child", str(root), "--control", str(args.control.resolve())],
                                      env={**os.environ, "LD_PRELOAD": preload}, text=True)
    if args.output:
        args.output.write_text(raw)
    else:
        print(raw, end="")


if __name__ == "__main__":
    main()
