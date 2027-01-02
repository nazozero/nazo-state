#!/usr/bin/env python3
"""Verify the directory-creation retry boundary using a real fsync EIO.

Linux, the pinned Rust release and a C compiler are required. Hold the project's cooperative
timing lock while running this correctness gate. No latency claim is produced.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile


def run(command, **kwargs):
    return subprocess.run(command, text=True, capture_output=True, timeout=180, **kwargs)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    root = Path(__file__).resolve().parents[2]
    if sys.platform != "linux":
        parser.error("this real-syscall regression gate requires Linux")
    sys.path.insert(0, str(root / "tools" / "capabilities"))
    from run_capability_ci import rust_channel
    channel = rust_channel(root)
    receipt = {
        "source_sha256": {
            name: hashlib.sha256((root / name).read_bytes()).hexdigest()
            for name in ("crates/nazo-state/src/journal.rs", "crates/nazo-state/tests/directory_sync_retry.rs",
                         "tools/acceptance/directory_sync_probe.c", "Cargo.lock", "rust-toolchain.toml")
        },
        "rustc": run(["rustc", "+" + channel, "--version", "--verbose"], cwd=root).stdout,
        "claim": "parent-directory resync after failed open; not physical power-loss certification",
    }
    try:
        if f"\nrelease: {channel}\n" not in "\n" + receipt["rustc"] + "\n":
            raise RuntimeError(f"exact Rust {channel} is required")
        with tempfile.TemporaryDirectory(prefix="nazo-directory-sync-") as temporary:
            work = Path(temporary)
            library = work / "fsync_probe.so"
            compile_command = ["cc", "-shared", "-fPIC", "-std=c11", "-Wall", "-Wextra",
                               "-Werror", str(root / "tools/acceptance/directory_sync_probe.c"),
                               "-ldl", "-o", str(library)]
            compiled = run(compile_command)
            receipt["compile"] = {"command": compile_command, "code": compiled.returncode,
                                  "stderr": compiled.stderr}
            if compiled.returncode:
                raise RuntimeError("fsync interposer compilation failed")
            build_command = ["cargo", "+" + channel, "test", "--locked", "--all-features", "--test",
                             "directory_sync_retry", "--no-run", "--message-format=json"]
            built = run(build_command, cwd=root)
            receipt["build"] = {"command": build_command, "code": built.returncode,
                                "stderr": built.stderr}
            if built.returncode:
                raise RuntimeError("Rust regression helper build failed")
            executable = None
            for line in built.stdout.splitlines():
                message = json.loads(line)
                if message.get("reason") == "compiler-artifact" and message.get("executable"):
                    executable = message["executable"]
            if executable is None:
                raise RuntimeError("no regression executable found")
            receipt["elf_sha256"] = hashlib.sha256(Path(executable).read_bytes()).hexdigest()
            log = work / "sync-events.txt"
            environment = os.environ.copy()
            environment.update(LD_PRELOAD=str(library),
                               NAZO_DIRECTORY_RETRY_PATH=str(work / "created" / "nested"),
                               NAZO_DIRECTORY_FAIL_PARENT=str(work),
                               NAZO_DIRECTORY_SYNC_LOG=str(log))
            command = [executable, "--ignored", "--exact", "retry_open_after_parent_sync_failure",
                       "--nocapture", "--test-threads=1"]
            result = run(command, env=environment)
            events = log.read_text().splitlines() if log.exists() else []
            receipt["execution"] = {"command": command, "code": result.returncode,
                                    "stdout": result.stdout, "stderr": result.stderr,
                                    "parent_sync_events": events}
            if result.returncode != 0:
                raise RuntimeError("public API retry/recovery assertion failed")
            if not events or events[0] != "injected-eio":
                raise RuntimeError("the required real fsync EIO was not injected")
            if "ack" not in events or "successful-resync" not in events[1:events.index("ack")]:
                raise RuntimeError("retry acknowledged without resyncing the failed parent directory")
            receipt["passed"] = True
    except Exception as error:
        receipt["passed"] = False
        receipt["error"] = str(error)
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(json.dumps(receipt, indent=2) + "\n")
    print(json.dumps({"passed": receipt["passed"], "receipt": str(args.output),
                      "error": receipt.get("error")}))
    return 0 if receipt["passed"] else 1


if __name__ == "__main__":
    sys.exit(main())
