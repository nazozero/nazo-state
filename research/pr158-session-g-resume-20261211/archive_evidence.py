#!/usr/bin/env python3
"""Save only new experiment evidence; source is recovered with native Git.

This program streams original files directly into one tar.gz. It never serializes
binary data through JSON, command output, or an assistant conversation. Identical
ELF bodies are retained once with normal tar hardlinks for all logical aliases.
"""

import argparse
import datetime
import gzip
import hashlib
import io
import json
import os
from pathlib import Path, PurePosixPath
import tarfile


class HashedReader:
    def __init__(self, stream):
        self.stream = stream
        self.digest = hashlib.sha256()
        self.bytes = 0

    def read(self, size=-1):
        data = self.stream.read(size)
        self.digest.update(data)
        self.bytes += len(data)
        return data


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--plan", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    plan = json.loads(args.plan.read_text())
    if args.output.exists():
        raise RuntimeError("Refuse to overwrite a previously created evidence file")
    args.output.parent.mkdir(parents=True, exist_ok=True)
    selected = {}

    def select(path, archive_name):
        path = Path(path)
        logical = PurePosixPath(archive_name)
        if logical.is_absolute() or ".." in logical.parts or ".git" in logical.parts:
            raise RuntimeError("Unsafe archive path")
        if path.is_symlink() or not path.is_file():
            raise RuntimeError(f"Evidence must be an original regular file: {path}")
        old = selected.setdefault(str(logical), path)
        if old != path:
            raise RuntimeError(f"Duplicate logical path: {logical}")

    for root in plan["raw_roots"]:
        base = Path(root["path"])
        name = root["name"]
        for relative in root.get("include_directories", []):
            directory = base / relative
            if not directory.is_dir():
                raise RuntimeError(f"Missing declared raw directory: {directory}")
            for path in sorted(directory.rglob("*")):
                if path.is_file():
                    select(path, f"{name}/{path.relative_to(base).as_posix()}")
        for relative in root.get("include_files", []):
            select(base / relative, f"{name}/{relative}")
        for relative in root.get("include_non_elf_files_under", []):
            directory = base / relative
            if not directory.is_dir():
                raise RuntimeError(f"Missing declared build metadata: {directory}")
            for path in sorted(directory.rglob("*")):
                if not path.is_file():
                    continue
                with path.open("rb") as stream:
                    elf = stream.read(4) == b"\x7fELF"
                if not elf:
                    select(path, f"{name}/{path.relative_to(base).as_posix()}")
    review_files = plan["independent_review_files"] + plan["small_review_context_files"]
    for name in review_files:
        path = Path(name)
        select(path, f"reviews/{path.parent.name}/{path.name}")
    select(args.plan, "archive-plan.json")

    index = {
        "schema": "pr158.session-g.native-evidence.inventory.v1",
        "created_at_utc": datetime.datetime.now(datetime.timezone.utc).isoformat(),
        "raw_files_unmodified": True,
        "git_refs": plan["git_refs_to_reuse_without_archiving_sources"],
        "missing_material_not_to_fabricate": plan["missing_material_not_to_fabricate"],
        "files": [],
        "elf_aliases": [],
    }

    def append_file(tar, path, name, expected=None):
        info = tar.gettarinfo(str(path), arcname=name)
        info.uid = info.gid = 0
        info.uname = info.gname = ""
        with path.open("rb") as raw:
            stream = HashedReader(raw)
            tar.addfile(info, stream)
        digest = stream.digest.hexdigest()
        if stream.bytes != info.size:
            raise RuntimeError(f"Short evidence read: {name}")
        if expected and (digest != expected["sha256"] or info.size != expected["bytes"]):
            raise RuntimeError(f"Actual executable differs from verified manifest: {name}")
        index["files"].append({"path": name, "bytes": info.size, "sha256": digest})

    def append_bytes(tar, name, data):
        info = tarfile.TarInfo(name)
        info.size = len(data)
        info.mode = 0o644
        tar.addfile(info, io.BytesIO(data))

    with args.output.open("xb") as output:
        with gzip.GzipFile(filename="", mode="wb", fileobj=output, compresslevel=1, mtime=0) as compressed:
            with tarfile.open(fileobj=compressed, mode="w|") as tar:
                for name, path in sorted(selected.items()):
                    append_file(tar, path, name)
                for entry in plan["unique_elfs"]:
                    aliases = entry["aliases"]
                    name = f"protocol/{aliases[0]['logical_path']}"
                    append_file(tar, Path(entry["source_path"]), name, entry)
                    for alias in aliases[1:]:
                        target = f"protocol/{alias['logical_path']}"
                        info = tarfile.TarInfo(target)
                        info.type = tarfile.LNKTYPE
                        info.linkname = name
                        info.mode = 0o555
                        tar.addfile(info)
                        index["elf_aliases"].append({"path": target, "target": name, "sha256": entry["sha256"], "bytes": entry["bytes"]})
                readme = (
                    "# Session G: Native packed evidence\n\n"
                    "Original protocol, Native/Commands, and idle TCP records are stored in separate roots.\n"
                    "All original receipts retain their original absolute paths and bytes.\n"
                    "INDEX.json binds every ordinary member and each unique executable to SHA256.\n"
                    "Identical executables use tar hardlinks; aliases do not duplicate their body.\n\n"
                    "No repository, worktree, source archive, dependency cache, target tree, or earlier\n"
                    "CI experiment package is included. Fetch the exact Git refs listed in INDEX.json\n"
                    "to obtain the producer harness and independent verification programs.\n"
                    "source-evidence contains original Cargo and source-manifest receipts, not sources.\n\n"
                    "The original runner deleted temporary WAL bodies after 216 successful reopens.\n"
                    "Recorded checks and sizes are retained; missing WAL bytes are not reconstructed.\n"
                    "These data contain failed AA gates and observed regressions. Completed execution\n"
                    "and evidence integrity are not candidate acceptance. Read the retained reviews.\n"
                ).encode()
                append_bytes(tar, "README.md", readme)
                append_bytes(tar, "INDEX.json", (json.dumps(index, sort_keys=True, indent=2) + "\n").encode())
        output.flush()
        os.fsync(output.fileno())
    digest = hashlib.sha256()
    with args.output.open("rb") as stream:
        for block in iter(lambda: stream.read(4 * 1024 * 1024), b""):
            digest.update(block)
    receipt = {
        "file": str(args.output.resolve()),
        "bytes": args.output.stat().st_size,
        "sha256": digest.hexdigest(),
        "ordinary_and_unique_elf_files": len(index["files"]),
        "elf_hardlink_aliases": len(index["elf_aliases"]),
        "unique_elfs": len(plan["unique_elfs"]),
        "unique_elf_uncompressed_bytes": plan["unique_elf_total_bytes"],
    }
    args.output.with_suffix(args.output.suffix + ".receipt.json").write_text(json.dumps(receipt, indent=2) + "\n")
    print(json.dumps(receipt))


if __name__ == "__main__":
    main()
