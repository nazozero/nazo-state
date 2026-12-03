#!/usr/bin/env python3
"""Build and run seven independent public-API storage controls on Linux."""
import json
import os
import resource
import signal
import subprocess
import tempfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
BOUNDARIES = (
    "file-size-limit",
    "data-file-sync",
    "root-file-sync",
    "directory-pre-rename-sync",
    "root-rename",
    "directory-post-rename-sync",
    "normal",
)


def limit_file_size():
    signal.signal(signal.SIGXFSZ, signal.SIG_IGN)
    resource.setrlimit(resource.RLIMIT_FSIZE, (2048, 2048))


def exercise(exe, injector, parent, boundary):
    with tempfile.TemporaryDirectory(dir=parent) as temp:
        directory = Path(temp).resolve()
        subprocess.run([exe, "seed", directory], check=True)
        root = directory / "epoch.root"
        before = root.read_bytes()
        env = os.environ.copy()
        options = {}
        if boundary == "file-size-limit":
            options["preexec_fn"] = limit_file_size
        elif boundary != "normal":
            env.update(LD_PRELOAD=str(injector), EPOCH_DIR=str(directory), EPOCH_FAULT=boundary)
        run = subprocess.run(
            [exe, "update", directory],
            env=env, check=True, capture_output=True, text=True, **options,
        )
        outcome = run.stdout.strip()
        check = subprocess.check_output([exe, "check", directory], text=True).strip()
        accepted = boundary == "normal"
        visible = 8192 if accepted or boundary == "directory-post-rename-sync" else 64
        assert (outcome == "save=ok") == accepted, outcome
        if not accepted:
            assert "retry_blocked=true exclusive_held=true" in outcome, outcome
            if boundary == "file-size-limit":
                assert "Some(27)" in outcome, outcome
            else:
                assert "Some(5)" in outcome, outcome
                assert run.stderr.strip() == "fault=" + boundary, run.stderr
        assert check == f"visible_bytes={visible}", check
        changed = root.read_bytes() != before
        assert changed == (visible == 8192), boundary
        max_slot = max(p.stat().st_size for p in directory.glob("epoch.[01].[01]"))
        if boundary == "file-size-limit":
            assert max_slot == 2048, max_slot
        return {
            "boundary": boundary, "write": outcome, "reopen_bytes": visible,
            "root_changed": changed, "max_slot_after": max_slot,
        }


def main():
    if not __debug__:
        raise RuntimeError("enable Python assertions")
    with tempfile.TemporaryDirectory() as temp:
        work = Path(temp).resolve()
        target = work / "target"
        subprocess.run([
            "cargo", "build", "--locked", "--manifest-path", HERE / "Cargo.toml",
            "--target-dir", target,
        ], check=True)
        injector = work / "inject.so"
        subprocess.run([
            os.environ.get("CC", "cc"), "-Wall", "-Wextra", "-Werror", "-fPIC", "-shared",
            HERE / "inject.c", "-ldl", "-o", injector,
        ], check=True)
        exe = target / "debug" / "epoch-fault-control"
        for boundary in BOUNDARIES:
            print(json.dumps(exercise(exe, injector, work, boundary)), flush=True)


if __name__ == "__main__":
    main()
