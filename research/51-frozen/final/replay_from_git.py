#!/usr/bin/env python3
"""Replay U51 archived evidence from a local Git repository. Requires Python 3.11+, Git and zstd."""

import argparse
import csv
import gzip
import hashlib
import json
from pathlib import Path, PurePosixPath
import shutil
import subprocess
import sys
import tarfile

CANDIDATE = "ce9613752e4dcde5eaca050302e612e53300a7e2"
U_ARCHIVE = "9741ef6e76ea11ce9f7c009bc44e500a621c0aaf"
V_AUDIT = "a0800737975af809189f9620e4658f8a5fffaacc"
V_DIR = "research/77-independent-audit/performance/stock"
OUTPUTS = ("summary.json", "input-hashes.csv", "pairs.csv", "five-pair-metrics.csv",
           "role-qualification.csv", "open-window-qualification.csv")


def require(condition, message):
    if not condition:
        raise ValueError(message)


def digest(path):
    with path.open("rb") as handle:
        return hashlib.file_digest(handle, "sha256").hexdigest()


def unpack(archive, destination):
    count = 0
    with subprocess.Popen(["zstd", "-dc", archive], stdout=subprocess.PIPE) as decoder:
        with decoder.stdout as stream, tarfile.open(fileobj=stream, mode="r|") as members:
            for member in members:
                name = PurePosixPath(member.name)
                require(member.isfile() and name.parts and not name.is_absolute()
                        and ".." not in name.parts, f"Unexpected archive member {member.name!r}")
                target = destination.joinpath(*name.parts)
                target.parent.mkdir(parents=True, exist_ok=True)
                with members.extractfile(member) as raw, target.open("xb") as out:
                    shutil.copyfileobj(raw, out)
                require(target.stat().st_size == member.size, f"Short member {name}")
                count += 1
        require(decoder.wait() == 0, f"zstd failed for {archive}")
    return count


def replay(repository, root):
    # A new output directory also prevents extraction through preexisting symlinks.
    root.mkdir(parents=True, exist_ok=False)
    git = ["git", "--no-replace-objects", "-C", repository]

    def get(commit, source, target):
        target.parent.mkdir(parents=True, exist_ok=True)
        with target.open("xb") as output:
            subprocess.run([*git, "cat-file", "blob", f"{commit}:{source}"], stdout=output, check=True)
        return target

    v = root / "v"
    for name in ("verify.py", "archive_check.py", "u_crosscheck.py", "process_crosscheck.py",
                 "u-git-boundary.json", "partial-originals.json", "partial-originals.tar.zst",
                 "attempt-inventory.csv", *OUTPUTS):
        get(V_AUDIT, f"{V_DIR}/{name}", v / name)
    frozen = root / "frozen"
    for name in ("criteria.json", "verify.py"):
        get(CANDIDATE, f"acceptance/{name}", frozen / "acceptance" / name)
    boundary = json.loads((v / "u-git-boundary.json").read_bytes())
    require(boundary["commit"] == U_ARCHIVE, "U commit mismatch")
    for group, length in (("plans", 8), ("stock", 6)):
        require(len(boundary[group]) == length, f"{group} index length")
        for entry in boundary[group]:
            name = entry["name"]
            require(Path(name).name == name, "Invalid indexed filename")
            source = f"{boundary['prefix']}/{group}/{name}"
            target = get(U_ARCHIVE, source, root / group / name)
            oid = subprocess.check_output([*git, "rev-parse", f"{U_ARCHIVE}:{source}"], text=True).strip()
            require(oid == entry["git_blob"] and target.stat().st_size == entry["bytes"]
                    and digest(target) == entry["sha256"], f"Bad indexed file {name}")

    partial = json.loads((v / "partial-originals.json").read_bytes())
    archive = v / "partial-originals.tar.zst"
    require(digest(archive) == partial["archive_sha256"]
            and archive.stat().st_size == partial["archive_bytes"], "Partial archive identity")
    originals = root / "originals"
    require(unpack(archive, originals) == partial["original_archive_member_count"], "Partial member count")
    for repeat in range(4):
        require(unpack(root / "stock" / f"observer-r{repeat}.tar.zst", originals / "observer") == 4,
                f"Observer member count at repeat {repeat}")

    # Independently match every registered row to the presence and digest of its original files.
    inventory = v / "attempt-inventory.csv"
    require(digest(inventory) == partial["inventory_sha256"], "Inventory digest")
    with inventory.open() as source:
        rows = list(csv.DictReader(source))
    reproduced = {}
    for path in (root / "plans").glob("*.json.gz"):
        plan = path.name.removesuffix(".json.gz")
        if plan == "durable":
            continue  # The active durable-volume plan carries this campaign's 160 registered rows.
        for row in json.loads(gzip.decompress(path.read_bytes()))["rows"]:
            directory = originals / plan / "runs" / row["id"]
            attempt, receipt = directory / "attempt.json", directory / "receipt.json"
            status = (json.loads(receipt.read_bytes())["status"] if receipt.is_file() else
                      "started_without_receipt" if attempt.is_file() else "unstarted")
            key = (plan, row["id"])
            require(key not in reproduced, f"Duplicate plan row {key}")
            reproduced[key] = (status, digest(attempt) if attempt.is_file() else "",
                               digest(receipt) if receipt.is_file() else "")
    require(len(rows) == len(reproduced) == 1274, "Stock denominator")
    for row in rows:
        key = (row["plan"], row["id"])
        require(reproduced.pop(key) == (row["status"], row["attempt_sha256"], row["receipt_sha256"]),
                f"Inventory mismatch {key}")
    require(not reproduced, "Unlisted plan row")

    result = root / "derived"
    subprocess.run([sys.executable, "-I", "-B", v / "verify.py", "--frozen-root", frozen,
                    "--plan-dir", root / "plans", "--runs-root", originals,
                    "--output-dir", result], check=True)
    for name in OUTPUTS:
        require((result / name).read_bytes() == (v / name).read_bytes(), f"Derived mismatch {name}")
    with (root / "observer-checked.json").open("xb") as receipt:
        subprocess.run([sys.executable, "-I", "-B", v / "archive_check.py",
                        root / "stock" / "observer-archive.json", result / "input-hashes.csv",
                        "observer"], stdout=receipt, check=True)
    print("Verified all 1,274 archived inventory rows, six byte-identical derived files and the observer archive.")
    print(json.dumps(json.loads((result / "summary.json").read_bytes())["formal_counts"]))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("repository", type=Path, help="local repo containing the frozen candidate, U and V objects")
    parser.add_argument("output", type=Path, help="new output directory")
    args = parser.parse_args()
    replay(args.repository.resolve(), args.output.resolve())
