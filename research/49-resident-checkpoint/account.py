#!/usr/bin/env python3
"""Untimed file I/O, namespace publication and checkpoint-time memory accounting."""
import argparse
import csv
import gzip
import hashlib
import json
import os
from pathlib import Path
import subprocess
import tempfile

HERE = Path(__file__).resolve().parent
CASES = ("small", "boundary", "large", "ttl")
MEM = ("rss_kib", "pss_kib", "process_maxrss_kib", "glibc_inuse_arena_bytes", "glibc_mapped_bytes")
COUNTERS = ("read_calls", "read_bytes", "write_calls", "write_bytes",
            "fsync_wal", "fdatasync_wal", "fsync_stage", "fdatasync_stage", "fsync_directory")
ACCOUNT = (*COUNTERS, "coexisting_logical_bytes", "coexisting_alloc_bytes", *MEM)


def digest(path):
    with path.open("rb") as f:
        return hashlib.file_digest(f, "sha256").hexdigest()


def quantities(trace, phase_csv):
    phases = []
    for line in trace.splitlines():
        fields = line.split()
        if fields[0] == "phase":
            name, = fields[1:]
            row = {"phase": name, **dict.fromkeys(COUNTERS, 0),
                   "coexisting_logical_bytes": 0, "coexisting_alloc_bytes": 0, **dict.fromkeys(MEM, "")}
            phases.append(row)
        elif fields[0] == "io":
            _, op, target, amount, logical, allocated = fields
            if op in ("fsync", "fdatasync"):
                row[f"{op}_{target}"] += 1
            else:
                row[f"{op}_calls"] += 1
                row[f"{op}_bytes"] += int(amount)
            row["coexisting_logical_bytes"] = max(row["coexisting_logical_bytes"], int(logical))
            row["coexisting_alloc_bytes"] = max(row["coexisting_alloc_bytes"], int(allocated))
        elif fields[0] == "mem":
            if row["phase"] != "checkpoint" or row["rss_kib"] != "":
                raise ValueError("unexpected memory sample")
            row.update(dict(zip(MEM, map(int, fields[1:]), strict=True)))
        else:
            raise ValueError(f"unexpected output: {line}")
    with phase_csv.open(newline="") as f:
        for stage, stock in zip(phases, csv.DictReader(f), strict=True):
            if stage["phase"] != stock["phase"]:
                raise ValueError(f"phase trace mismatch: {stage['phase']} vs {stock['phase']}")
            stage.update({k: int(stock[k]) for k in ("index", "wal_bytes", "wal_alloc_bytes")})
            if stage["phase"] == "checkpoint":
                assert stage["read_bytes"] == 0 and stage["write_bytes"] == stage["wal_bytes"]
                assert stage["fsync_directory"] == stage["fsync_stage"] == 1
                assert stage["coexisting_logical_bytes"] > stage["wal_bytes"] and stage["rss_kib"] != ""
            if stage["phase"] == "reopen":
                assert stage["read_bytes"] == stage["wal_bytes"]
    assert sum(r["phase"] == "checkpoint" for r in phases) == 4
    return phases


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("baseline", "candidate", "work-dir", "output-dir"):
        parser.add_argument("--" + name, type=Path, required=True)
    args = parser.parse_args()
    out, work = args.output_dir.resolve(), args.work_dir.resolve()
    out.mkdir(parents=True, exist_ok=True)
    if any(out.iterdir()):
        raise SystemExit(f"nonempty audit result directory {out}")
    work.mkdir(parents=True, exist_ok=True)
    arms = {"baseline": args.baseline.resolve(strict=True), "candidate": args.candidate.resolve(strict=True)}
    meta = {
        "source": "452fce722bee35989c339fbfa8753c9589f42863:research/49-survivor-projection/production-control/count.c",
        "source_sha256": digest(HERE / "count.c"), "account_c_sha256": digest(HERE / "account.c"),
        "elf_sha256": {arm: digest(path) for arm, path in arms.items()},
        "filesystem": subprocess.check_output(["stat", "-f", "-c", "%T", work], text=True).strip(),
        "measurement": "One separate untimed process per arm/case. read/write successes count libc calls and returned bytes for state.wal and checkpoint.tmp. Directory fsync includes namespace ancestry at open. Coexisting sizes are sampled by stat on old+new WAL at replacement fsync; no media-write or filesystem upper bound. RSS/PSS are self smaps_rollup observations after this fsync, with getrusage(RUSAGE_SELF) HWM at that point. mallinfo2 arena in-use and mmap bytes are process-wide allocator diagnostics, including fragmentation. A memory value of -1 means inaccessible; a blank is no sample outside checkpoint. No concurrent load or timing inference.",
    }
    (out / "method.json").write_text(json.dumps(meta, indent=2) + "\n")
    records = []
    with tempfile.TemporaryDirectory() as private, gzip.open(out / "trace.log.gz", "wt") as archive:
        shim = Path(private) / "count.so"
        subprocess.run(["cc", "-O2", "-Wall", "-Werror", "-fPIC", "-shared", str(HERE / "account.c"),
                        "-o", str(shim)], check=True)
        env = {**os.environ, "TRACE49": "1", "LD_PRELOAD": str(shim)}
        for ci, case in enumerate(CASES):
            for arm in (list(arms) if ci % 2 == 0 else list(reversed(arms))):
                with tempfile.TemporaryDirectory(dir=work, prefix=f"audit-{case}-{arm}-") as tmp:
                    phase_file = Path(private) / f"{case}-{arm}.csv"
                    process = subprocess.run([arms[arm], Path(tmp) / "dataset", case, phase_file],
                                             capture_output=True, text=True, env=env)
                    archive.write(f"=== {case} {arm} exit={process.returncode} ===\n{process.stderr}")
                    archive.flush()
                    process.check_returncode()
                    rows = quantities(process.stderr, phase_file)
                    records.extend({"case": case, "arm": arm, **row} for row in rows)
    fields = ("case", "arm", "phase", "index", "wal_bytes", "wal_alloc_bytes", *ACCOUNT)
    with (out / "phases.csv").open("w", newline="") as f:
        writer = csv.DictWriter(f, fieldnames=fields)
        writer.writeheader()
        writer.writerows(records)


if __name__ == "__main__":
    main()
