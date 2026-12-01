#!/usr/bin/env python3
"""Run process-death and injected syscall failure cases on Linux tmpfs."""
import argparse
from collections import Counter
import hashlib
import json
import os
from pathlib import Path
import shutil
import signal
import struct
import subprocess
import tempfile
import zlib


NAMES = tuple(f"lane-{i}" for i in range(3))
STAGES = tuple(f".fold-{i}" for i in range(3))
EXPECTED_TRACE = [("fdatasync", i, "ok") for i in range(1, 4)] + [
    ("rename", i, "ok") for i in range(1, 4)] + [("fsync", 1, "ok")]


def execute(probe, store, mode, extra=None, success=True):
    env = os.environ.copy()
    for name in ("FOLD_ARMED", "FOLD_TRACE", "FOLD_SYSCALL", "FOLD_ORDINAL", "FOLD_INJECT"):
        env.pop(name, None)
    env.update(extra or {})
    proc = subprocess.run([probe, store, mode], env=env, capture_output=True, text=True, timeout=30)
    if success and proc.returncode:
        raise RuntimeError(f"failed {mode} exit={proc.returncode}: {proc.stderr[-800:]}")
    return proc


def trace(process):
    events = []
    for line in process.stderr.splitlines():
        if line.startswith("NAZOFAULT "):
            _, op, number, action = line.split()
            events.append((op, int(number), action))
    return events


def frozen_files(store):
    return {path.name: path.read_bytes() for path in store.iterdir() if path.is_file()}


def read_lanes(store):
    """Independent frame walker for ordinary, clean images in this probe format."""
    histories = {}
    records = 0
    for number, name in enumerate(NAMES):
        data = (store / name).read_bytes()
        pos = 0
        while pos < len(data):
            size, hdr_crc, crc = struct.unpack_from("<III", data, pos)
            assert zlib.crc32(data[pos:pos+4]) == hdr_crc
            body = data[pos+12:pos+12+size]
            assert len(body) == size and zlib.crc32(body) == crc
            rank, = struct.unpack_from("<Q", body)
            offset = 8
            while offset < len(body):
                flags, = struct.unpack_from("<I", body, offset)
                offset += 4
                key_len = 8
                if flags >> 31:
                    key_len, = struct.unpack_from("<I", body, offset)
                    offset += 4
                key = body[offset:offset+key_len]
                offset += key_len
                value_len = flags & ((1 << 30) - 1)
                value = None if flags & (1 << 30) else body[offset:offset+value_len]
                offset += value_len
                histories.setdefault(key, []).append((rank, number, value))
                records += 1
            assert offset == size
            pos += 12 + size
        assert pos == len(data)
    winners = {}
    crossover_deleted = 0
    for key, versions in histories.items():
        rank = max(row[0] for row in versions)
        current = [row for row in versions if row[0] == rank]
        assert len(current) == 1
        _, lane, value = current[0]
        if value is not None:
            winners[key] = value
        elif any(other != lane and payload is not None for _, other, payload in versions):
            crossover_deleted += 1
    return winners, crossover_deleted, records


def cycle(probe, store, expected):
    # Process-level reopens seal the chosen names and previously adopted tails.
    execute(probe, store, "verify-fault")
    assert not any((store / name).exists() for name in STAGES)
    assert read_lanes(store)[0] == expected
    execute(probe, store, "verify-fault")
    for _ in range(2):
        execute(probe, store, "fold-once")
        execute(probe, store, "verify-fault")
    final, crossover, records = read_lanes(store)
    assert final == expected and crossover == 0 and records == len(expected)
    assert not any((store / name).exists() for name in STAGES)


def injected_cases(probe, fixture, root, shim, expected, expected_trace):
    env = {"LD_PRELOAD": str(shim), "FOLD_TRACE": "1"}
    sample = root / "calibration"
    shutil.copytree(fixture, sample)
    baseline = execute(probe, sample, "fold-once", env)
    events = trace(baseline)
    assert events == expected_trace, (events, baseline.stderr)
    if read_lanes(sample)[1] != 0:
        raise AssertionError("first replacement left a value under a winning tombstone")
    cycle(probe, sample, expected)
    result = []
    for index, (op, number, _) in enumerate(events):
        for mode in ("kill-after", "eio-before"):
            store = root / f"case-{index}-{mode}"
            shutil.copytree(fixture, store)
            options = env | {"FOLD_SYSCALL": op, "FOLD_ORDINAL": str(number), "FOLD_INJECT": mode}
            failure = execute(probe, store, "fold-once", options, success=False)
            assert trace(failure) == events[:index] + [(op, number, mode)], failure.stderr
            if mode == "kill-after":
                assert failure.returncode == -signal.SIGKILL, failure
            else:
                assert failure.returncode > 0, failure
            staged = sum((store / name).exists() for name in STAGES)
            assert read_lanes(store)[0] == expected
            cycle(probe, store, expected)
            result.append([op, number, mode, staged])
            shutil.rmtree(store)
    return result


def trim_fixture(path, expected, mixed):
    # Byte-encode an alternate legal serial history with the same six final
    # K/V pairs as the Rust fixture. Generations increase exactly per key.
    # The lane-1 old value precedes the lane-0 overwrite, which in turn
    # precedes the lane-2 overwrite of lane 0's stale suffix.
    path.mkdir()
    for name in NAMES:
        (path / name).touch()
    def append(lane, number, rank, stale=False):
        key = number.to_bytes(8, "little")
        value = b"old" if stale else expected[key]
        body = struct.pack("<QI", rank, len(value)) + key + value
        length = struct.pack("<I", len(body))
        with (path / NAMES[lane]).open("ab") as handle:
            handle.write(length + struct.pack("<II", zlib.crc32(length), zlib.crc32(body)) + body)
    append(1, 11, 1)
    if not mixed:
        append(1, 23, 1)
    append(1, 22, 1, stale=True)
    if mixed:
        append(1, 23, 1)
    append(0, 10, 1)
    append(0, 22, 2)
    append(0, 21, 1, stale=True)
    append(2, 12, 1)
    append(2, 21, 2)
    assert read_lanes(path) == (expected, 0, 8)


def damage_cases(probe, fixture, root, expected):
    store = root / "short-tail"
    shutil.copytree(fixture, store)
    filename = store / NAMES[0]
    initial = filename.read_bytes()
    with filename.open("ab") as handle:
        handle.write(b"cut!")
    execute(probe, store, "verify-fault")
    assert filename.read_bytes() == initial
    cycle(probe, store, expected)

    store = root / "bad-body"
    shutil.copytree(fixture, store)
    (store / STAGES[1]).write_bytes((store / NAMES[1]).read_bytes())
    with (store / NAMES[0]).open("ab") as handle:
        handle.write(b"cut!")
    last = store / NAMES[2]
    data = bytearray(last.read_bytes())
    data[-1] ^= 1
    last.write_bytes(data)
    before = frozen_files(store)
    failed = execute(probe, store, "verify-fault", success=False)
    assert failed.returncode > 0 and "bad body crc" in failed.stderr, failed
    assert frozen_files(store) == before

    store = root / "alias"
    store.mkdir()
    (store / NAMES[0]).write_bytes(b"cut!")
    (store / NAMES[1]).touch()
    os.link(store / NAMES[1], store / NAMES[2])
    before = frozen_files(store)
    failed = execute(probe, store, "verify-fault", success=False)
    assert failed.returncode > 0 and "lane identity" in failed.stderr, failed
    assert frozen_files(store) == before

    store = root / "missing"
    shutil.copytree(fixture, store)
    (store / NAMES[2]).unlink()
    with (store / NAMES[0]).open("ab") as handle:
        handle.write(b"cut!")
    before = frozen_files(store)
    failed = execute(probe, store, "verify-fault", success=False)
    assert failed.returncode > 0
    assert frozen_files(store) == before
    return {"short_tail_repaired": True, "complete_bad_crc_other_short_tail_and_stage_preserved": True,
            "alias_rejected_before_any_truncation": True, "missing_lane_rejected_before_truncation": True}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("probe", type=Path)
    parser.add_argument("--output", type=Path)
    args = parser.parse_args()
    probe = args.probe.resolve(strict=True)
    source = Path(__file__).resolve().with_name("fault_shim.c")
    with tempfile.TemporaryDirectory(prefix="nazo49-shim-") as build, tempfile.TemporaryDirectory(
            prefix="nazo49-crash-", dir="/dev/shm") as tmp:
        shim = Path(build) / "fault.so"
        subprocess.run(["cc", "-Wall", "-Wextra", "-Werror", "-O2", "-shared", "-fPIC",
                        source, "-o", shim], check=True)
        root = Path(tmp)
        fixture = root / "initial"
        execute(probe, fixture, "init-fault")
        expected, crossover, records = read_lanes(fixture)
        assert expected and crossover > 0
        cases_by_layout = {}
        protocols = {
            "three_replacements": (fixture, EXPECTED_TRACE),
            "two_trims": (root / "two_trim_store", [
                ("ftruncate", 1, "ok"), ("fdatasync", 1, "ok"),
                ("ftruncate", 2, "ok"), ("fdatasync", 2, "ok")]),
            "trim_and_replacement": (root / "mixed_store", [
                ("fdatasync", 1, "ok"), ("ftruncate", 1, "ok"), ("fdatasync", 2, "ok"),
                ("rename", 1, "ok"), ("fsync", 1, "ok")]),
        }
        for layout, (base, schedule) in protocols.items():
            if base != fixture:
                trim_fixture(base, expected, layout == "trim_and_replacement")
            trial = root / layout
            trial.mkdir()
            cases_by_layout[layout] = injected_cases(probe, base, trial, shim, expected, schedule)
        cases = [row for rows in cases_by_layout.values() for row in rows]
        controls = damage_cases(probe, fixture, root, expected)
        report = {"scope": "Linux tmpfs; real successful syscalls followed by SIGKILL or pre-call EIO; "
                  "same-kernel reopens, no device power loss",
                  "probe_sha256": hashlib.sha256(probe.read_bytes()).hexdigest(),
                  "fixture": {"live_keys": len(expected), "crossover_tombstones": crossover,
                              "member_records": records},
                  "faults_per_mode": dict(Counter(row[2] for row in cases)),
                  "case_columns": ["syscall", "ordinal", "fault", "stale_stages_before_reopen"],
                  "cases_by_layout": cases_by_layout, "controls": controls,
                  "post_failure_checks": "per case: verify twice; then fold and verify twice; "
                  "independent frame parser checks live bytes, all tombstones gone, no pending stages"}
    output = json.dumps(report, indent=2, sort_keys=True) + "\n"
    if args.output:
        args.output.write_text(output)
    else:
        print(output, end="")


if __name__ == "__main__":
    main()
