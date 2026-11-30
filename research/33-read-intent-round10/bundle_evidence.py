#!/usr/bin/env python3
"""Archive the completed, independently audited P10 panel without deleting originals."""
import fcntl
import gzip
import hashlib
import json
import os
from pathlib import Path, PurePosixPath
import stat
import tarfile

HERE = Path(__file__).resolve().parent
REPO = HERE.parent.parent
TARGETS = ("results/raw", "results/attempts", "results/compact",
           "results/controller.log", "results/runner-status.json")
LOCK = Path("/tmp/nazo-state-round5-timing.lock")


def require(condition, message):
    if not condition:
        raise RuntimeError(message)


def sha(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def read_json(name):
    return json.loads((HERE / name).read_text())


def safe_name(name):
    path = PurePosixPath(name)
    require(not path.is_absolute() and bool(path.parts)
            and all(part not in (".", "..") for part in path.parts)
            and path.as_posix() == name, "unsafe archive member: " + name)


def completed_panel():
    plan = read_json("plan.json")
    frozen = read_json("audit/FROZEN.json")
    author = read_json("results/processed/summary.json")
    review = read_json("audit/NUMERIC_REVIEW.json")
    require(len(plan) == len({row["id"] for row in plan}) == 192, "expected fixed 192-item plan")
    require(read_json("results/runner-status.json")
            == {"planned": 192, "attempts": 192, "failed_or_uncertain": []}, "panel incomplete")
    require(author["processes"] == 192 and review["passed"] is True
            and review["totals"]["processes"] == 192, "author/independent review incomplete")
    require(review["source_commit"] == frozen["source_commit"]
            and review["manifest_sha256"] == sha(HERE / "audit/FROZEN.json")
            and review["plan_sha256"] == sha(HERE / "plan.json"), "review identity mismatch")
    for key, name in (("summary_sha256", "summary.json"), ("paired_csv_sha256", "paired.csv")):
        require(review["author_outputs"][key] == sha(HERE / "results/processed" / name),
                "author output changed since independent review: " + name)
    for name, expected in frozen["inputs"].items():
        require(sha(REPO / name) == expected, "frozen input changed: " + name)
    # Bind the current raw/attempt/compact bytes to the completed independent
    # audit, not just to the existence of an old 'passed' review file.
    inventory = []
    for row in plan:
        ident = row["id"]
        require(PurePosixPath(ident).name == ident and ident not in (".", ".."), "unsafe plan id")
        receipt = read_json("results/attempts/" + ident + ".json")
        require(receipt["state"] == "succeeded" and receipt["exit_code"] == 0
                and receipt["error"] is None and receipt["plan"] == row, "unsuccessful attempt: " + ident)
        for kind in ("stdout", "stderr"):
            packed = HERE / "results/raw" / (ident + "." + kind + ".gz")
            with gzip.open(packed, "rb") as stream:
                decoded = hashlib.file_digest(stream, "sha256").hexdigest()
            require(decoded == receipt[kind + "_sha256"], "changed raw stream: " + ident)
            inventory.append([ident, kind, sha(packed), decoded])
        inventory.append([ident, "receipt/compact",
                          sha(HERE / "results/attempts" / (ident + ".json")),
                          sha(HERE / "results/compact" / (ident + ".json"))])
    digest = hashlib.sha256(json.dumps(inventory, separators=(",", ":")).encode()).hexdigest()
    require(digest == review["inventory_sha256"], "evidence changed since independent review")
    return {"source_commit": frozen["source_commit"], "planned_successes": 192,
            "manifest_sha256": sha(HERE / "audit/FROZEN.json"),
            "plan_sha256": sha(HERE / "plan.json"),
            "author_summary_sha256": sha(HERE / "results/processed/summary.json"),
            "independent_review_sha256": sha(HERE / "audit/NUMERIC_REVIEW.json"),
            "independent_inventory_sha256": digest}


def bundle(lock):
    archive = HERE / "results/observations.tar.gz"
    pending = HERE / "results/observations.tar.gz.pending"
    receipt_path = HERE / "audit/EVIDENCE_ARCHIVE.json"
    require(all(path.resolve().is_relative_to(HERE) for path in (archive, pending, receipt_path)),
            "escaping output path")
    require(not any(path.exists() for path in (archive, pending, receipt_path)),
            "archive/receipt already exists; inspect rather than overwrite")
    gate = completed_panel()
    paths = []
    for name in TARGETS:
        path = HERE / name
        require(path.exists() and not path.is_symlink(), "missing/linked evidence root: " + name)
        for item in ([path] if path.is_file() else sorted(path.rglob("*"))):
            mode = item.lstat().st_mode
            require(item.resolve().is_relative_to(HERE) and not stat.S_ISLNK(mode), "linked/escaping input")
            require(stat.S_ISREG(mode) or stat.S_ISDIR(mode), "nonregular evidence input")
            if stat.S_ISREG(mode):
                paths.append(item)
    paths.sort(key=lambda path: path.relative_to(HERE).as_posix())
    members = {}
    for path in paths:
        name = path.relative_to(HERE).as_posix()
        safe_name(name)
        require(name not in members, "duplicate input member")
        members[name] = {"size_bytes": path.stat().st_size, "sha256": sha(path)}
    with pending.open("xb") as raw:
        with gzip.GzipFile(filename="", mode="wb", fileobj=raw, compresslevel=6, mtime=0) as packed:
            with tarfile.open(fileobj=packed, mode="w") as tar:
                for path in paths:
                    name = path.relative_to(HERE).as_posix()
                    info = tar.gettarinfo(str(path), arcname=name)
                    require(info.isfile() and info.name == name, "unexpected tar member type/name")
                    with path.open("rb") as stream:
                        tar.addfile(info, stream)
        raw.flush()
        os.fsync(raw.fileno())
    seen = set()
    with tarfile.open(pending, "r|gz") as tar:
        for member in tar:
            safe_name(member.name)
            require(member.isfile() and member.name in members and member.name not in seen,
                    "unexpected/linked/duplicate archived member")
            with tar.extractfile(member) as stream:
                decoded = hashlib.file_digest(stream, "sha256").hexdigest()
            expected = members[member.name]
            require(member.size == expected["size_bytes"] and decoded == expected["sha256"],
                    "archive content mismatch: " + member.name)
            expected["decoded_stream_sha256"] = decoded
            seen.add(member.name)
    require(seen == set(members), "archive omitted members")
    for path in paths:
        expected = members[path.relative_to(HERE).as_posix()]
        require(path.stat().st_size == expected["size_bytes"] and sha(path) == expected["sha256"],
                "original changed during archive")
    os.replace(pending, archive)
    receipt = dict(gate, archive="results/observations.tar.gz", archive_sha256=sha(archive),
                   archive_size_bytes=archive.stat().st_size, member_count=len(members),
                   members=members, all_members_verified=True, originals_preserved=True,
                   excluded="results/processed remains separately readable", targets=list(TARGETS),
                   timing_lock=str(LOCK), timing_lock_inode=os.fstat(lock.fileno()).st_ino,
                   cpu_affinity=sorted(os.sched_getaffinity(0)))
    with receipt_path.open("x") as stream:
        stream.write(json.dumps(receipt, ensure_ascii=False, indent=2) + "\n")
        stream.flush()
        os.fsync(stream.fileno())
    print(json.dumps({key: value for key, value in receipt.items() if key != "members"}, indent=2))


if __name__ == "__main__":
    require(8 in os.sched_getaffinity(0), "CPU8 is required for this fixed local archival step")
    os.sched_setaffinity(0, {8})
    # Reuse the existing inode; do not create or replace the coordination lock.
    with LOCK.open("r+") as lock:
        fcntl.flock(lock.fileno(), fcntl.LOCK_EX)
        require(os.fstat(lock.fileno()).st_ino == LOCK.stat().st_ino, "timing lock inode changed")
        bundle(lock)
