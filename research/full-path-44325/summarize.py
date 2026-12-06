"""Recompute the principal local and hosted comparison tables from checked receipts."""
import hashlib
import io
import json
from pathlib import Path
from statistics import median
import tarfile


def load_receipts():
    source = Path(__file__).with_name("local-evidence.tar.gz")
    with tarfile.open(source, "r:gz") as archive:
        files = {member.name.removeprefix("./"): archive.extractfile(member).read()
                 for member in archive if member.isfile()}
    hashes = files["local/SHA256SUMS"].decode().splitlines()
    checked = set()
    for line in hashes:
        digest, name = line.split("  ", 1)
        path = "local/" + name
        if hashlib.sha256(files[path]).hexdigest() != digest:
            raise ValueError(f"receipt checksum mismatch for {path}")
        checked.add(path)
    if checked != files.keys() - {"local/SHA256SUMS"}:
        raise ValueError("archive member list differs from checksum list")
    return files


def rows(files, path):
    return [json.loads(line) for line in io.BytesIO(files["local/"+path]) if line.strip()]


def table(title, header, body):
    print(f"\n## {title}\n")
    print("| " + " | ".join(header) + " |")
    print("| " + " | ".join(["---"] * len(header)) + " |")
    for row in body:
        print("| " + " | ".join(map(str, row)) + " |")


def panel(files, path, hosted):
    data = rows(files, path)
    if any("error" in r for r in data):
        raise ValueError(f"an execution failed in {path}")
    arms = ["main", "candidate", "redis", "kevy"] if hosted else [
        "base", "final", "redis", "valkey", "kevy", "kivi",
    ]
    key = "command" if hosted else "cmd"
    cells = dict.fromkeys((row["profile"], row[key]) for row in data)
    bounds = 4 if hosted else 6
    body = []
    for profile, command in cells:
        values = []
        for arm in arms:
            selected = [row for row in data if (row["profile"], row[key], row["engine"]) == (profile, command, arm)]
            if {row["round"] for row in selected} != set(range(1, bounds+1)) or len(selected) != bounds:
                raise ValueError(f"incomplete cell {profile}/{command}/{arm}")
            rate = [r["ops"] * 1e9 / r["wall_ns"] if hosted else r["qps"] for r in selected]
            values.append(f"{median(rate):,.0f}")
        body.append([profile, command, *values])
    table("Hosted comparison (ops/s)" if hosted else "Local confirmation (ops/s)",
          ["Profile", "Command", *arms], body)


def lifecycle(files):
    data = rows(files, "raw/steady-large-reverse.jsonl") + rows(files, "raw/steady-large-fixed.jsonl")
    body = []
    for arm in ["base", "final", "redis", "valkey"]:
        arm_rows = [row for row in data if row["engine"] == arm]
        if len(arm_rows) != 2 or any(r["samples_per_command"] != 102400 for r in arm_rows):
            raise ValueError(f"incomplete cycle data for {arm}")
        body.append([arm, f"{median(r['cycle_qps'] for r in arm_rows):,.0f}",
                     f"{median(r['server_cpu_us_per_cycle'] for r in arm_rows):.1f}",
                     f"{median(r['del_p50_p95_p99_p999_ns'][-1] for r in arm_rows)/1e6:.2f}",
                     f"{median(r['after']['Pss'] for r in arm_rows)/1024:.2f}"])
    table("512 KiB fill and delete cycle", ["Arm", "Cycles/s", "CPU µs/cycle", "DEL P99.9 ms", "Final PSS MiB"], body)


if __name__ == "__main__":
    receipts = load_receipts()
    panel(receipts, "hosted/hosted-receive/hosted.jsonl", hosted=True)
    panel(receipts, "raw/confirmation.jsonl", hosted=False)
    lifecycle(receipts)
