"""Receipts around the unchanged reviewed owned-group helper."""
import gzip
import hashlib
import os
from pathlib import Path
import shutil
import signal
import tarfile
import time

from contract import identity
from owned import require, run_owned, save


class Evidence:
    def __init__(self, output, role, scope, seconds):
        self.output = output
        output.mkdir(parents=True, exist_ok=False)
        self.private = output / "private"
        self.private.mkdir()
        self.deadline = time.monotonic() + seconds
        self.interrupted = False
        self.record = {"schema": "pr158-lua-worker-source-failure-r1/" + scope, "role": role,
                       "scope": scope, "complete": False, "performance_executions": 0,
                       "stages": [], "failures": [], "test_runs": [], "elf_bodies": {},
                       "started_unix": time.time(), "signals": [],
                       "free_bytes_initial": shutil.disk_usage(output).free}
        signal.signal(signal.SIGINT, self.interrupt)
        signal.signal(signal.SIGTERM, self.interrupt)
        self.checkpoint()

    def interrupt(self, number, _frame):
        self.record["signals"].append({"signal": number, "unix": time.time()})
        already = self.interrupted
        self.interrupted = True
        if not already:
            raise InterruptedError("gate interrupted by signal " + str(number))

    def checkpoint(self):
        save(self.output / "summary.json", self.record)

    def failure(self, label, error):
        self.record["failures"].append({"label": label, "type": type(error).__name__, "message": str(error)})
        self.checkpoint()

    def quiescent(self):
        return all((not row.get("spawn_attempted", False)) or
                   (row.get("owned_group") is not None and row.get("waited") is True
                    and row.get("quiescent") is True) for row in self.record["stages"])

    def stage(self, name, command, cwd, seconds):
        require(not self.interrupted and self.quiescent(), "no new process after interruption or uncertain cleanup")
        private = self.private / name
        private.mkdir(exist_ok=False)
        row = {"name": name, "free_bytes_before": shutil.disk_usage(private).free}
        self.record["stages"].append(row)
        execution = {}

        def checkpoint():
            row.update(execution.get("runner", {}))
            self.checkpoint()

        try:
            run_owned(command, cwd, private, checkpoint, execution,
                      min(self.deadline, time.monotonic() + seconds))
        finally:
            row.update(execution.get("runner", {}))
            row["free_bytes_after"] = shutil.disk_usage(private).free
            if row.get("quiescent"):
                row["logs"] = {name: identity(private / name)
                               for name in ("runner.stdout.log", "runner.stderr.log")}
            self.checkpoint()
        return private

    def keep_elf(self, label, original, target):
        require(self.quiescent(), "cannot retain an ELF before all owned writers stop")
        original = Path(original).resolve(strict=True)
        require(original.is_relative_to(target), "actual Cargo ELF outside owned target")
        with original.open("rb") as stream:
            require(stream.read(4) == b"\x7fELF", "actual compiler artifact is not an ELF")
        expected = identity(original)
        directory = self.private / "elf-bodies"
        directory.mkdir(exist_ok=True)
        compressed = directory / (label + ".elf.gz")
        with original.open("rb") as source, compressed.open("xb") as output:
            with gzip.GzipFile(filename="", mode="wb", fileobj=output, compresslevel=1, mtime=0) as archive:
                shutil.copyfileobj(source, archive, length=1024 * 1024)
        size, digest = 0, hashlib.sha256()
        with gzip.open(compressed, "rb") as source:
            while chunk := source.read(1024 * 1024):
                size += len(chunk)
                digest.update(chunk)
        require({"bytes": size, "sha256": digest.hexdigest()} == expected == identity(original),
                "ELF changed or lossless body verification failed")
        self.record["elf_bodies"][label] = {"actual_path": str(original), "body": expected,
            "compressed": {"path": str(compressed.relative_to(self.output)), **identity(compressed)},
            "roundtrip_verified": True}
        self.checkpoint()
        return original

    def finish(self):
        self.record["ended_unix"] = time.time()
        self.record["free_bytes_final"] = shutil.disk_usage(self.output).free
        self.record["all_owned_groups_quiescent"] = self.quiescent()
        self.record["complete"] = (not self.record["failures"] and not self.interrupted
                                   and self.quiescent() and self.record.get("contracts_validated") is True)
        self.checkpoint()
        # Never inspect/archive potentially mutable child logs or ELF bodies.
        files = ([path for path in self.output.rglob("*") if path.is_file()]
                 if self.quiescent() else [self.output / "summary.json"])
        require(not any(path.is_symlink() for path in files), "evidence contains an unexpected symlink")
        inventory = {path.relative_to(self.output).as_posix(): identity(path) for path in sorted(files)}
        archive = self.output.with_name(self.output.name + ".tar.gz")
        with tarfile.open(archive, "w:gz", compresslevel=1) as bundle:
            for path in sorted(files):
                bundle.add(path, arcname=self.record["role"] + "/" + path.relative_to(self.output).as_posix(),
                           recursive=False)
        save(self.output.with_name(self.output.name + ".archive.json"), {
            "schema": "pr158-lua-worker-source-failure-r1/archive", "role": self.record["role"],
            "scope": self.record["scope"], "complete": self.record["complete"],
            "all_owned_groups_quiescent": self.quiescent(), "files": inventory,
            "archive": {"path": str(archive), **identity(archive)}})
        if output := os.environ.get("GITHUB_OUTPUT"):
            with Path(output).open("a") as stream:
                stream.write("quiescent=" + ("true" if self.quiescent() else "false") + "\n")
        return 0 if self.record["complete"] else 1
