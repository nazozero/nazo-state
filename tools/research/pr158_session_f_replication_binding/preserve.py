#!/usr/bin/env python3
"""Preserve direct Actions downloads without transferring source or ELF bytes to Git."""
from __future__ import annotations

import argparse
from datetime import datetime, timezone
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import urllib.request


def require(condition, message):
    if not condition:
        raise RuntimeError(message)


def digest(path):
    with Path(path).open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def save(path, value):
    Path(path).write_text(json.dumps(value, ensure_ascii=False, indent=2, sort_keys=True) + "\n")


def metadata(path):
    repository = os.environ["GITHUB_REPOSITORY"]
    run_id, attempt = os.environ["GITHUB_RUN_ID"], os.environ["GITHUB_RUN_ATTEMPT"]
    require(re.fullmatch(r"[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+", repository) and run_id.isdigit() and attempt.isdigit(),
            "invalid original workflow identity")
    prefix = "pr158-f-replication-binding-" + run_id + "-" + attempt + "-"
    names = {prefix + suffix for suffix in ("all-debug", "all-optimized", "replication-optimized")}
    request = urllib.request.Request(
        f"https://api.github.com/repos/{repository}/actions/runs/{run_id}/artifacts?per_page=100",
        headers={"Authorization": "Bearer " + os.environ["GH_TOKEN"], "Accept": "application/vnd.github+json",
                 "X-GitHub-Api-Version": "2022-11-28", "User-Agent": "nazo-state-session-f-evidence"})
    with urllib.request.urlopen(request, timeout=60) as response:
        payload = json.load(response)
    selected = [row for row in payload["artifacts"] if row["name"] in names]
    require(selected and len(selected) == len({row["name"] for row in selected}), "missing or duplicate published artifacts")
    for row in selected:
        require(not row["expired"] and isinstance(row["id"], int) and row["id"] > 0
                and re.fullmatch(r"sha256:[0-9a-f]{64}", row.get("digest", "")), "artifact has no valid published ID/digest")
        require(row.get("workflow_run", {}).get("id") == int(run_id)
                and row["workflow_run"].get("head_sha") == os.environ["GITHUB_SHA"],
                "published artifact belongs to a different run or source head")
    result = {"repository": repository, "run_id": run_id, "attempt": attempt,
              "workflow_sha": os.environ["GITHUB_SHA"], "expected_names": sorted(names),
              "original_matrix_result": os.environ.get("F_ORIGINAL_MATRIX_RESULT"),
              "retrieved_utc": datetime.now(timezone.utc).isoformat(), "artifacts": selected}
    save(path, result)
    print(json.dumps({"published_artifacts": len(selected), "expected_artifacts": len(names)}))


def retain(incoming, publication, destination):
    published = json.loads(Path(publication).read_text())
    expected = {row["name"]: row for row in published["artifacts"]}
    require({path.name for path in incoming.iterdir() if path.is_dir()} == set(expected),
            "downloaded artifact directories differ from the published identities")
    destination.mkdir(parents=True, exist_ok=False)
    (destination / ".gitattributes").write_text("raw/** -text\n")
    rows, inventories = {}, {}
    for name, artifact in sorted(expected.items()):
        root = incoming / name
        inventory_path = root / "out/file-hashes.json"
        inventory = json.loads(inventory_path.read_text()) if inventory_path.is_file() else None
        if inventory is not None:
            for relative, identity in inventory.items():
                item = Path(relative)
                require(not item.is_absolute() and ".." not in item.parts, "unsafe original inventory path")
                path = root / "out" / item
                require(path.is_file() and not path.is_symlink() and path.stat().st_size == identity["bytes"]
                        and digest(path) == identity["sha256"], "downloaded original inventory mismatch: " + relative)
        inventories[name] = {"original_inventory_present": inventory is not None,
                             "verified_original_inventory_entries": len(inventory) if inventory is not None else 0,
                             "missing_inventory_is_not_acceptance": inventory is None}
        for path in sorted(root.rglob("*")):
            require(not path.is_symlink(), "downloaded evidence contains a symlink")
            if not path.is_file():
                continue
            logical = path.relative_to(root)
            require(not (len(logical.parts) >= 2 and logical.parts[0] == "out" and logical.parts[1] in {"sources", "target"}),
                    "source/build working directory must never be uploaded")
            is_elf_path = len(logical.parts) >= 3 and logical.parts[:2] == ("out", "elf")
            with path.open("rb") as stream:
                is_elf = stream.read(4) == b"\x7fELF"
            require(is_elf == is_elf_path, "unexpected ELF or non-ELF in the explicit frozen ELF directory")
            relative = Path(name) / logical
            row = {"bytes": path.stat().st_size, "sha256": digest(path), "artifact_id": artifact["id"],
                   "published_archive_digest": artifact["digest"], "retained_in_git": not is_elf,
                   "reason": "actual ELF retained in the original Actions artifact" if is_elf else None}
            rows[relative.as_posix()] = row
            if not is_elf:
                target = destination / "raw" / relative
                target.parent.mkdir(parents=True, exist_ok=True)
                shutil.copy2(path, target)
                require(digest(target) == row["sha256"], "direct filesystem copy changed original bytes")
    require(rows, "no original files to retain")
    save(destination / "published-artifacts.json", published)
    receipt = {"schema": "pr158-f-replication-binding-native-retention-v1", "session": "F",
               "actual_utc": datetime.now(timezone.utc).isoformat(), "original_publication": published,
               "original_inventory_checks": inventories, "files": rows,
               "transport": "direct Actions download and native filesystem copy; no model content transfer",
               "scope": "all downloaded non-ELF bytes, with exact original artifact IDs/archive digests and all ELF identities; original failures unchanged"}
    save(destination / "retention-receipt.json", receipt)
    (destination / "README.md").write_text(
        "# Session F replication binding observations\n\n"
        "This record preserves original successes and failures without changing their result. All downloaded non-ELF files remain byte-identical in raw/. "
        "The original Actions artifacts retain the actual frozen ELF bytes for 90 days; this Git record retains their exact hashes and published artifact IDs/archive digests. "
        "The evidence is mechanical resource and correctness research, with no throughput claim. Nested meta/sources receipts are retained; source and Cargo target worktrees were never uploaded.\n")
    print(json.dumps({"downloaded_files": len(rows), "retained_non_elf": sum(row["retained_in_git"] for row in rows.values()),
                      "artifact_only_elf": sum(not row["retained_in_git"] for row in rows.values())}))


def verify(destination):
    require(not destination.is_absolute() and ".." not in destination.parts,
            "Git evidence destination must be repository-relative")
    receipt = json.loads((destination / "retention-receipt.json").read_text())
    count = 0
    for relative, row in receipt["files"].items():
        if not row["retained_in_git"]:
            continue
        path = (destination / "raw" / relative).as_posix()
        process = subprocess.Popen(["git", "cat-file", "blob", "HEAD:" + path], stdout=subprocess.PIPE)
        try:
            actual = hashlib.file_digest(process.stdout, "sha256").hexdigest()
        finally:
            process.stdout.close()
        require(process.wait() == 0 and actual == row["sha256"], "committed original evidence bytes differ: " + path)
        count += 1
    require(count, "no retained raw Git blob was verified")
    print(json.dumps({"committed_raw_files_verified": count, "original_sha256_identity": True}))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    get = commands.add_parser("metadata")
    get.add_argument("--output", type=Path, required=True)
    copy = commands.add_parser("retain")
    copy.add_argument("--incoming", type=Path, required=True)
    copy.add_argument("--metadata", type=Path, required=True)
    copy.add_argument("--destination", type=Path, required=True)
    check = commands.add_parser("verify")
    check.add_argument("--destination", type=Path, required=True)
    args = parser.parse_args()
    if args.command == "metadata":
        metadata(args.output)
    elif args.command == "retain":
        retain(args.incoming, args.metadata, args.destination)
    else:
        verify(args.destination)


if __name__ == "__main__":
    main()
