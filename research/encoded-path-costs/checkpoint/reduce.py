"""Summarize one completed Linux checkpoint study. Pass its extracted artifact directory."""

import argparse
import csv
from collections import defaultdict
from pathlib import Path
from statistics import median


def read_rows(directory, filename):
    with (directory / filename).open(newline="") as stream:
        return list(csv.DictReader(stream))


def table(headers, rows):
    print("| " + " | ".join(headers) + " |")
    print("| " + " | ".join("---" for _ in headers) + " |")
    for row in rows:
        print("| " + " | ".join(str(cell) for cell in row) + " |")
    print()


def panel(rows, keys, arms):
    """study.py rotates each arm through each slot, then reverses every order."""
    groups = defaultdict(lambda: defaultdict(dict))
    for row in rows:
        key = tuple(row[field] for field in keys)
        arm = row["arm"]
        samples = groups[key][arm]
        index = int(row["round"])
        if index in samples:
            raise ValueError(f"duplicate sample for {key}, {arm}, round {index}")
        samples[index] = row
    expected = set(range(2 * len(arms)))
    for key, samples_by_arm in groups.items():
        if set(samples_by_arm) != set(arms):
            raise ValueError(f"incomplete arm set for {key}")
        for arm in arms:
            samples = samples_by_arm[arm]
            if set(samples) != expected:
                raise ValueError(f"incomplete rounds for {key}, {arm}")
            yield key, arm, samples.values()


def checkpoint_rows(directory, arms):
    rows = read_rows(directory, "rounds.csv")
    for key, arm, group in panel(rows, ["shape", "keys", "width"], arms):
        elapsed = median(int(r["elapsed_ns"]) for r in group) / 1_000_000
        cpu = median(int(r["cpu_ns"]) for r in group) / 1_000_000
        peak = median(int(r["rss_max_kib"]) - int(r["rss_before_kib"]) for r in group)
        yield [*key, arm, len(group), f"{elapsed:.3f}", f"{cpu:.3f}", f"{peak:g}"]


def overlap_rows(directory, arms):
    rows = read_rows(directory, "overlap.csv")
    for (mode,), arm, group in panel(rows, ["mode"], arms):
        durations, during = [], []
        before = after = 0
        for row in group:
            cut_start, cut_end, start, end = (
                int(row[k]) for k in (
                    "checkpoint_start_ns", "checkpoint_end_ns", "call_start_ns", "call_end_ns"
                )
            )
            if cut_end < cut_start or end < start:
                raise ValueError(f"invalid timestamps for {mode}, {arm}, round {row['round']}")
            duration = (end - start) / 1_000
            durations.append(duration)
            if start < cut_start:
                before += 1
            elif start < cut_end:
                during.append(duration)
            else:
                after += 1
        yield [
            mode, arm, before, len(during), after, f"{median(durations):.3f}",
            f"{median(during):.3f}" if during else "—",
        ]


def fault_rows(directory, arms):
    groups = defaultdict(list)
    for row in read_rows(directory, "faults.csv"):
        groups[row["arm"], row["mode"]].append(row)
    for arm in arms:
        if arm == "A2":  # study.py reuses A's executable and skips repeated fault injection.
            continue
        for mode in ["write", "sync"]:
            group = groups[arm, mode]
            if sorted(r["fault"] for r in group) != ["eio", "exit"]:
                raise ValueError(f"incomplete or repeated fault cases for {arm}, {mode}")
            injected = [r for r in group if int(r["exit"]) == 77]
            controls = sum(int(r["exit"]) == 0 for r in group)
            if len(injected) + controls != len(group):
                raise ValueError(f"unexpected process exit for {arm}, {mode}")
            preserved = sum(r["original_wal_unchanged"] == "True" for r in injected)
            reopened = sum(r["cross_reopened"] == "True" for r in group)
            yield [
                arm, mode, len(group), controls, len(injected),
                f"{preserved}/{len(injected)}" if injected else "—",
                f"{reopened}/{len(group)}",
            ]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path, help="directory containing study.py result CSVs")
    directory = parser.parse_args().directory
    identities = read_rows(directory, "identities.csv")
    arms = ["A", "A2", *(row["arm"] for row in identities if row["arm"] != "A")]

    print("## Checkpoint phase medians\n")
    print("Peak increase is each process's VmHWM after checkpoint minus its pre-checkpoint VmRSS.\n")
    table(["Shape", "Keys", "Value B", "Arm", "Processes", "Wall ms", "CPU ms", "Peak increase KiB"],
          checkpoint_rows(directory, arms))

    print("## Concurrent call arrivals and median duration\n")
    print("Arrival uses the call's start within the half-open checkpoint interval. "
          "The writer mode times a read after launching a writer.\n")
    table(["Mode", "Arm", "Before", "During", "After", "All calls µs", "During only µs"],
          overlap_rows(directory, arms))

    print("## Durability fault outcomes\n")
    print("Each mode exercises EIO and abrupt exit at header backfill. An exit of 77 identifies "
          "a triggered hook. A control completes its ordinary checkpoint.\n")
    table(["Arm", "Mode", "Cases", "Controls", "Triggered", "Old WAL preserved / triggered",
           "Cross-version reopened / cases"], fault_rows(directory, arms))


if __name__ == "__main__":
    main()
